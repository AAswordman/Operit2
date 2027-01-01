use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, Weak};
use std::sync::atomic::{AtomicUsize, Ordering};

use operit_host_api::{HostError, RuntimeSqliteConnection, RuntimeSqliteTransaction};
use arc_swap::ArcSwap;
use thiserror::Error;
use tokio::sync::{Mutex, MutexGuard};
use operit_host_api::anr::{Guard, LockWait};

use crate::ChatExecutionLease::{ChatExecutionLease, ChatExecutionLeases, DatabaseOperation};
use crate::RuntimeStorageHost::runtimeStoragePath;

pub use operit_host_api::{SqliteRow, SqliteValue};

#[derive(Debug, Error)]
/// Error type for the runtime SQLite storage adapter.
pub enum SqliteStoreError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("host error: {0}")]
    Host(#[from] HostError),
    #[error("transaction failed: {action}; explicit rollback failed: {rollback}")]
    TransactionRollback {
        action: Box<SqliteStoreError>,
        rollback: HostError,
    },
    #[error("file operation failed: {action}; reopening SQLite failed: {reopen}")]
    FileReplacementReopen {
        action: Box<SqliteStoreError>,
        reopen: HostError,
    },
    #[error("{0}")]
    Message(String),
}

type ObserverFuture = Pin<Box<dyn Future<Output = Result<(), SqliteStoreError>> + Send>>;
/// Query inputs affected by message saves. Database-wide invalidation covers every input.
#[derive(Clone, Copy)]
pub(crate) enum QueryScope { Any, Chats, MessageCounts, Other }

/// The message save paths never change the workspace binding or plugin storage.
#[derive(Clone, Copy)]
pub(crate) enum MessageChange { Content, ChatMetadata, Inserted }

type InvalidationObserver = Arc<dyn Fn(SqliteStore) -> ObserverFuture + Send + Sync>;

type ConnectionSlot = Option<Box<dyn RuntimeSqliteConnection>>;
type SharedConnection = Mutex<ConnectionSlot>;
type ConnectionGuard<'a> = Guard<MutexGuard<'a, ConnectionSlot>>;

/// Borrows the live handle without extending its lifetime or opening a second writer during backups.
#[derive(Clone)]
pub(crate) struct ChatMaintenance {
    connection: Weak<SharedConnection>,
    storage: Option<Weak<dyn operit_host_api::RuntimeStorageHost>>,
    leases: Weak<ChatExecutionLeases>,
}

impl ChatMaintenance {
    /// Waits for the connection and runs bounded slices while the database is idle.
    pub(crate) async fn reclaim(&self) -> Result<(), SqliteStoreError> {
        let (Some(leases), Some(connection)) = (self.leases.upgrade(), self.connection.upgrade()) else { return Ok(()); };
        let Some(storage) = self.storage.as_ref().and_then(Weak::upgrade) else { return Ok(()); };
        // Release the handle and idle reservation between slices. Foreground work takes priority.
        for pass in 0..8 {
            let wait = LockWait::new("sqlite.maintenance", connection.as_ref());
            let mut guard = wait.acquired(connection.clone().lock_owned().await);
            let leases = leases.clone();
            let more = crate::RuntimeStorageHost::storageOperation(storage.as_ref(), "sqlite.maintenance", move || {
                let Ok(_reservation) = leases.reserve(DatabaseOperation::Idle) else { return Ok(false); };
                let Some(db) = guard.as_deref_mut() else { return Ok(false); };
                let more = crate::SqliteMaintenance::reclaim_chat_batch(db)?;
                if !more && pass == 0 { crate::SqliteMaintenance::reclaim(db)?; }
                Ok::<_, SqliteStoreError>(more)
            }).await??;
            if !more { break; }
        }
        Ok(())
    }
}

#[derive(Clone)]
/// Shared SQLite connection wrapper backed by the registered runtime host.
pub struct SqliteStore {
    pub(crate) path: PathBuf,
    storagePath: String,
    pub(crate) storage: Option<Arc<dyn operit_host_api::RuntimeStorageHost>>,
    sqliteHost: Arc<dyn operit_host_api::RuntimeSqliteHost>,
    connection: Arc<SharedConnection>,
    reader: Option<Arc<SharedConnection>>,
    observers: Arc<ArcSwap<Vec<(QueryScope, InvalidationObserver)>>>,
    invalidation: Arc<AtomicUsize>,
    pub(crate) executionLeases: Arc<ChatExecutionLeases>,
}

/// Holds an open connection for the lifetime of a serialized database operation.
struct LockedConnection<'a>(ConnectionGuard<'a>);

impl<'a> LockedConnection<'a> {
    /// Validates an acquired slot before SQL is sent to the host.
    fn new(guard: ConnectionGuard<'a>) -> Result<Self, SqliteStoreError> {
        if guard.is_none() {
            return Err(SqliteStoreError::Message("SQLite database is closed".into()));
        }
        Ok(Self(guard))
    }
}

impl std::ops::Deref for LockedConnection<'_> {
    type Target = dyn RuntimeSqliteConnection;

    /// Borrows the connection whose presence was checked when acquiring the guard.
    fn deref(&self) -> &Self::Target {
        self.0.as_ref().expect("locked SQLite connection").as_ref()
    }
}

impl std::ops::DerefMut for LockedConnection<'_> {
    /// Mutably borrows the connection while all other store access is blocked.
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.0.as_mut().expect("locked SQLite connection").as_mut()
    }
}

impl SqliteStore {
    /// Registers the same connection used by chat writes, backup and restore.
    pub(crate) fn chat_maintenance(&self) -> ChatMaintenance {
        ChatMaintenance {
            connection: Arc::downgrade(&self.connection),
            storage: self.storage.as_ref().map(Arc::downgrade),
            leases: Arc::downgrade(&self.executionLeases),
        }
    }

    /// Validates and reserves one conversation against the same database used by restore.
    pub async fn beginChatExecution(&self, chatId: &str) -> Result<ChatExecutionLease, SqliteStoreError> {
        if chatId.trim().is_empty() {
            return Err(SqliteStoreError::Message("Execution requires a real chat id".into()));
        }
        let leases = self.executionLeases.clone();
        let chat = chatId.to_owned();
        self.runConnection("sqlite.beginChatExecution", move |connection| {
            let chatId = chat.as_str();
            leases.checkAdmission(chatId)?;
            if connection.query("SELECT id FROM chats WHERE id = ?1", crate::sqliteParams![chatId])?.is_empty() {
                return Err(SqliteStoreError::Message(format!("Execution chat does not exist: {chatId}")));
            }
            leases.admit(chatId)
        }).await
    }

    /// Tracks the same resource for queries, transactions and file replacement.
    async fn acquire(&self, operation: &'static str) -> ConnectionGuard<'_> {
        let wait = LockWait::new(operation, self.connection.as_ref());
        wait.acquired(self.connection.lock().await)
    }

    /// Locks the currently open database connection.
    async fn lockedConnection(&self, operation: &'static str) -> Result<LockedConnection<'_>, SqliteStoreError> {
        LockedConnection::new(self.acquire(operation).await)
    }

    /// Keep the connection in its original FIFO slot until the Host finishes, even on cancellation.
    pub(crate) async fn runConnection<T: Send + 'static>(
        &self, name: &'static str,
        action: impl FnOnce(&mut dyn RuntimeSqliteConnection) -> Result<T, SqliteStoreError> + Send + 'static,
    ) -> Result<T, SqliteStoreError> {
        self.runOn(&self.connection, name, action).await
    }

    /// Live chat queries use a committed-image reader. Private migrations own one handle.
    async fn runRead<T: Send + 'static>(
        &self, name: &'static str,
        action: impl FnOnce(&mut dyn RuntimeSqliteConnection) -> Result<T, SqliteStoreError> + Send + 'static,
    ) -> Result<T, SqliteStoreError> {
        let slot = match &self.reader {
            Some(reader) => reader,
            None => &self.connection,
        };
        self.runOn(slot, name, action).await
    }

    /// Keep only the selected handle reserved until its Host operation returns.
    async fn runOn<T: Send + 'static>(
        &self, slot: &Arc<SharedConnection>, name: &'static str,
        action: impl FnOnce(&mut dyn RuntimeSqliteConnection) -> Result<T, SqliteStoreError> + Send + 'static,
    ) -> Result<T, SqliteStoreError> {
        let storage = self.storage.as_deref().ok_or_else(|| SqliteStoreError::Message("SQLite storage host is unavailable".into()))?;
        let wait = LockWait::new(name, slot.as_ref());
        let mut guard = wait.acquired(slot.clone().lock_owned().await);
        crate::RuntimeStorageHost::storageOperation(storage, name, move || {
            let connection = guard.as_deref_mut().ok_or_else(|| SqliteStoreError::Message("SQLite database is closed".into()))?;
            action(connection)
        }).await?
    }

    /// Pin a single committed revision for multi-query reads without reserving the writer.
    pub(crate) async fn readTransaction<T: Send + 'static>(
        &self, action: impl FnOnce(&mut SqliteTransaction<'_>) -> Result<T, SqliteStoreError> + Send + 'static,
    ) -> Result<T, SqliteStoreError> {
        self.runRead("sqlite.readTransaction", move |connection| {
            let mut tx = SqliteTransaction { inner: connection.beginReadTransaction()? };
            let value = action(&mut tx)?;
            tx.inner.commit()?;
            Ok(value)
        }).await
    }

    /// Submit a complete transaction, including rollback, as a single connection operation.
    pub(crate) async fn runTransaction<T: Send + 'static>(
        &self, action: impl FnOnce(&mut SqliteTransaction<'_>) -> Result<T, SqliteStoreError> + Send + 'static,
    ) -> Result<T, SqliteStoreError> {
        self.runConnection("sqlite.transaction", move |connection| SqliteTransaction::run(connection, action)).await
    }

    /// Runs the selected commit callback once, after dropping the Host connection guard.
    /// A cancelled caller leaves the already admitted transaction and callback with the Host.
    pub(crate) async fn runTransactionWithCommit<T, F>(
        &self,
        action: impl FnOnce(&mut SqliteTransaction<'_>) -> Result<(T, bool), SqliteStoreError> + Send + 'static,
        onCommit: impl FnOnce(Self) -> F + Send + 'static,
    ) -> Result<T, SqliteStoreError>
    where
        T: Send + 'static,
        F: Future<Output = Result<(), SqliteStoreError>> + Send + 'static,
    {
        let storage = self.storage.as_deref().ok_or_else(|| SqliteStoreError::Message("SQLite storage host is unavailable".into()))?;
        let name = "sqlite.transaction";
        let wait = LockWait::new(name, self.connection.as_ref());
        let mut guard = wait.acquired(self.connection.clone().lock_owned().await);
        let store = self.clone();
        crate::RuntimeStorageHost::storageFuture(storage, name, async move {
            let connection = guard.as_deref_mut().ok_or_else(|| SqliteStoreError::Message("SQLite database is closed".into()))?;
            let (result, notify) = SqliteTransaction::run(connection, action)?;
            drop(guard);
            if notify { onCommit(store).await?; }
            Ok(result)
        }).await?
    }

    /// Opens an explicitly validated host path without platform-specific filesystem access.
    pub fn openWithHost(host: Arc<dyn operit_host_api::RuntimeSqliteHost>, storagePath: &str) -> Result<Self, SqliteStoreError> {
        let connection = host.openSqliteDatabase(storagePath)?;
        Self::fromConnection(host, storagePath, connection)
    }

    /// Configures a private host connection before sharing it.
    fn fromConnection(host: Arc<dyn operit_host_api::RuntimeSqliteHost>, storagePath: &str, mut connection: Box<dyn RuntimeSqliteConnection>) -> Result<Self, SqliteStoreError> {
        Self::configureConnection(connection.as_mut())?;
        Ok(Self::withConnection(host, storagePath, Some(connection)))
    }

    /// Restores the connection settings required by chat writes and migrations.
    fn configureConnection(connection: &mut dyn RuntimeSqliteConnection) -> Result<(), HostError> {
        connection.execute("PRAGMA foreign_keys = ON", Vec::new())?;
        connection.execute("PRAGMA recursive_triggers = ON", Vec::new())?;
        Ok(())
    }

    /// Reserve the live writer and its independent reader before registering the chat database.
    pub(crate) fn chatDatabase(host: Arc<dyn operit_host_api::RuntimeSqliteHost>, path: &str) -> Self {
        let mut store = Self::withConnection(host, path, None);
        store.reader = Some(Arc::new(Mutex::new(None)));
        store
    }

    /// Allow a writer to commit while a chat reader holds a snapshot, including after restore.
    fn openChatReader(
        storage: &dyn operit_host_api::RuntimeStorageHost, path: &str, writer: &mut dyn RuntimeSqliteConnection,
    ) -> Result<Box<dyn RuntimeSqliteConnection>, HostError> {
        writer.executeBatch("PRAGMA journal_mode=WAL; PRAGMA synchronous=FULL;")?;
        let mut reader = storage.openTransactionReader(path)?;
        reader.query("PRAGMA foreign_keys=ON", vec![])?;
        reader.query("PRAGMA query_only=ON", vec![])?;
        Ok(reader)
    }

    /// Private handles stay on one connection for migrations and connection-local SQL.
    fn withConnection(
        host: Arc<dyn operit_host_api::RuntimeSqliteHost>,
        storagePath: &str,
        connection: Option<Box<dyn RuntimeSqliteConnection>>,
    ) -> Self {
        Self {
            path: PathBuf::from(storagePath),
            storagePath: storagePath.to_string(),
            storage: host.runtimeStorage(),
            sqliteHost: host,
            connection: Arc::new(SharedConnection::new(connection)),
            reader: None,
            observers: Arc::new(ArcSwap::from_pointee(Vec::new())),
            invalidation: Arc::new(AtomicUsize::new(0)),
            executionLeases: Arc::new(ChatExecutionLeases::default()),
        }
    }

    /// Only the owner of this database connection may install its migrated handle.
    /// Failed migrations drop the private connection and leave the slot available for retry.
    pub(crate) async fn initializeConnection<E: From<SqliteStoreError>, F: Future<Output = Result<(), E>>>(
        &self, migrate: impl FnOnce(Self) -> F,
    ) -> Result<(), E> {
        let mut slot = self.acquire("sqlite.initialize").await;
        if slot.is_some() { return Ok(()); }
        let host = self.sqliteHost.clone();
        let path = self.storagePath.clone();
        let storage = self.databaseStorage()?;
        let files = storage.clone();
        let mut private = crate::RuntimeStorageHost::storageOperation(storage.as_ref(), "sqlite.open", move || {
            let saved = format!("{path}.restore-pending");
            if files.exists(&saved)? {
                Self::restoreOriginal(files.as_ref(), &path, &saved)?;
            }
            Self::openWithHost(host, &path)
        }).await.map_err(SqliteStoreError::from)??;
        private.path = self.path.clone();
        migrate(private.clone()).await?;
        let mut writer = private.intoPrivateConnection()?.ok_or_else(|| SqliteStoreError::Message("Migration closed SQLite".into()))?;
        if let Some(reader) = &self.reader {
            let files = storage.clone();
            let path = self.storagePath.clone();
            let (primary, snapshot) = crate::RuntimeStorageHost::storageOperation(storage.as_ref(), "sqlite.openReader", move || {
                let snapshot = Self::openChatReader(files.as_ref(), &path, writer.as_mut())?;
                Ok::<_, HostError>((writer, snapshot))
            }).await.map_err(SqliteStoreError::from)?.map_err(SqliteStoreError::from)?;
            writer = primary;
            *reader.lock().await = Some(snapshot);
        }
        *slot = Some(writer);
        Ok(())
    }

    /// Recovers an unpublished connection after every temporary clone has gone away.
    fn intoPrivateConnection(self) -> Result<ConnectionSlot, SqliteStoreError> {
        Ok(Arc::try_unwrap(self.connection)
            .map_err(|_| SqliteStoreError::Message("Migration retained a private SQLite handle".into()))?
            .into_inner())
    }

    /// Build a replacement beside the original, publishing only after both handles close.
    pub(crate) async fn rebuild<F: Future<Output = Result<bool, SqliteStoreError>>>(
        &self, build: impl FnOnce(Self) -> F,
    ) -> Result<bool, SqliteStoreError> {
        let Some(storage) = &self.storage else { return Ok(false); };
        let Some(mut session) = storage.openWriteSession(&self.storagePath)? else { return Ok(false); };
        let Some(connection) = session.openStagedSqlite()? else { return Ok(false); };
        // Prepare the private staging database before taking ownership of the live connection.
        let stage = Self::fromConnection(self.sqliteHost.clone(), &self.storagePath, connection)?;
        stage.executeBatch("PRAGMA auto_vacuum=INCREMENTAL; PRAGMA main.cache_size=-32768;").await?;
        let mut guard = self.lockedConnection("sqlite.rebuild").await?;
        let Some(main) = guard.query("PRAGMA database_list", vec![])?.into_iter().next() else { return Ok(false); };
        let source: String = main.get("file")?;
        if source.is_empty() { return Ok(false); }
        stage.execute("ATTACH DATABASE ?1 AS previous", vec![SqliteValue::Text(source)]).await?;
        let built = build(stage.clone()).await?;
        drop(stage.intoPrivateConnection()?);
        if !built { return Ok(false); }
        self.reopenAfter(&mut guard.0, || Ok(session.commit()?)).await?;
        Ok(true)
    }

    /// Returns the logical database path used to open this store.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Keeps the database file in place without taking the shared connection during a backup.
    pub fn backupTo(&self, destination: &str) -> Result<(), SqliteStoreError> {
        let _reservation = self.executionLeases.reserve(DatabaseOperation::Backup)?;
        Ok(self.sqliteHost.backupSqliteDatabase(&self.storagePath, destination)?)
    }

    /// Closes SQLite while copying its file and reopens the same shared connection afterward.
    /// The synchronous file operation leaves no cancellation point while the slot is closed.
    pub async fn withDatabaseFile<T>(&self, copy: impl FnOnce() -> Result<T, SqliteStoreError>) -> Result<T, SqliteStoreError> {
        let mut guard = self.acquire("sqlite.withDatabaseFile").await;
        if guard.is_none() {
            return Err(SqliteStoreError::Message("SQLite database is closed".into()));
        }
        self.reopenAfter(&mut guard, copy).await
    }

    /// Storage operations must use the same host that owns the SQLite connection.
    fn databaseStorage(&self) -> Result<&Arc<dyn operit_host_api::RuntimeStorageHost>, SqliteStoreError> {
        self.storage.as_ref().ok_or_else(|| SqliteStoreError::Message("SQLite storage host is unavailable".into()))
    }

    /// Keep the original as the rollback record until verification and sync both succeed.
    pub async fn replaceDatabaseFile(
        &self, source: &str, verify: impl Future<Output = Result<(), SqliteStoreError>>,
    ) -> Result<(), SqliteStoreError> {
        let files = self.databaseStorage()?.as_ref();
        let live = &self.storagePath;
        let saved = format!("{live}.restore-pending");
        self.withIdleConversations(|| async {
            let mut moved = false;
            let result = async {
                self.withDatabaseFile(|| {
                    if files.exists(&saved)? {
                        return Err(SqliteStoreError::Message("Database recovery is pending".into()));
                    }
                    for suffix in ["-wal", "-shm", "-journal"] {
                        if files.exists(&format!("{live}{suffix}"))? {
                            return Err(SqliteStoreError::Message("Database still has active sidecars".into()));
                        }
                    }
                    files.publishFile(live, &saved)?;
                    moved = true;
                    Ok(files.publishFile(source, live)?)
                }).await?;
                verify.await?;
                files.delete(&saved, false).map_err(SqliteStoreError::from)
            }.await;
            if let Err(error) = result {
                if moved {
                    self.undoFileReplacement(|| Self::restoreOriginal(files, live, &saved)).await
                        .map_err(|undo| SqliteStoreError::Message(format!("{error}; cannot restore original database from {saved}: {undo}")))?;
                }
                return Err(error);
            }
            Ok(())
        }).await
    }

    /// Discard only the replacement's journals before atomically reinstating the original.
    fn restoreOriginal(files: &dyn operit_host_api::RuntimeStorageHost, live: &str, saved: &str) -> Result<(), SqliteStoreError> {
        for suffix in ["-wal", "-shm", "-journal"] {
            let path = format!("{live}{suffix}");
            if files.exists(&path)? { files.delete(&path, false)?; }
        }
        Ok(files.publishFile(saved, live)?)
    }

    /// Restores the saved file even if the rejected replacement could not be opened.
    pub async fn undoFileReplacement(&self, undo: impl FnOnce() -> Result<(), SqliteStoreError>) -> Result<(), SqliteStoreError> {
        let mut guard = self.acquire("sqlite.undoFileReplacement").await;
        self.reopenAfter(&mut guard, undo).await
    }

    /// Lock writer then reader before closing either. Never suspend with a closed database.
    async fn reopenAfter<T>(&self, guard: &mut ConnectionSlot, copy: impl FnOnce() -> Result<T, SqliteStoreError>) -> Result<T, SqliteStoreError> {
        let mut reader = match &self.reader {
            Some(slot) => Some(slot.lock().await),
            None => None,
        };
        if let Some(slot) = &mut reader { drop(slot.take()); }
        drop(guard.take());
        let result = copy();
        let reopened = self.sqliteHost.openSqliteDatabase(&self.storagePath).and_then(|mut connection| {
            Self::configureConnection(connection.as_mut())?;
            if let Some(slot) = &mut reader {
                let storage = self.storage.as_deref().ok_or_else(|| HostError::new("SQLite storage host is unavailable"))?;
                **slot = Some(Self::openChatReader(storage, &self.storagePath, connection.as_mut())?);
            }
            Ok(connection)
        });
        match reopened {
            Ok(connection) => {
                *guard = Some(connection);
                result
            }
            Err(reopen) => match result {
                Ok(_) => Err(reopen.into()),
                Err(action) => Err(SqliteStoreError::FileReplacementReopen { action: Box::new(action), reopen }),
            },
        }
    }

    #[allow(non_snake_case)]
    /// Executes a SQL batch against the store connection.
    pub async fn executeBatch(&self, sql: &str) -> Result<(), SqliteStoreError> {
        let sql = sql.to_owned();
        self.runConnection("sqlite.executeBatch", move |db| Ok(db.executeBatch(&sql)?)).await
    }

    /// Executes a single SQL statement and returns the affected row count.
    pub async fn execute(&self, sql: &str, params: Vec<SqliteValue>) -> Result<usize, SqliteStoreError> {
        let sql = sql.to_owned();
        self.runConnection("sqlite.execute", move |db| Ok(db.execute(&sql, params)?)).await
    }

    /// Runs a query and returns all rows.
    pub async fn queryRows(
        &self,
        sql: &str,
        params: Vec<SqliteValue>,
    ) -> Result<Vec<SqliteRow>, SqliteStoreError> {
        let sql = sql.to_owned();
        self.runRead("sqlite.queryRows", move |db| Ok(db.query(&sql, params)?)).await
    }

    /// Runs a query and returns the first row, if one exists.
    pub async fn queryOne(
        &self,
        sql: &str,
        params: Vec<SqliteValue>,
    ) -> Result<Option<SqliteRow>, SqliteStoreError> {
        Ok(self.queryRows(sql, params).await?.into_iter().next())
    }

    /// Runs a query and converts the first column of the first row.
    pub async fn queryScalar<T: FromSqliteValue>(
        &self,
        sql: &str,
        params: Vec<SqliteValue>,
    ) -> Result<T, SqliteStoreError> {
        let row = self.queryOne(sql, params).await?.ok_or_else(|| {
            SqliteStoreError::Message("sqlite query returned no rows".to_string())
        })?;
        row.get(0)
    }

    #[allow(non_snake_case)]
    /// Reads SQLite's `PRAGMA user_version` value.
    pub async fn getUserVersion(&self) -> Result<i32, SqliteStoreError> {
        self.queryScalar("PRAGMA user_version", Vec::new()).await
    }

    #[allow(non_snake_case)]
    /// Writes SQLite's `PRAGMA user_version` value.
    pub async fn setUserVersion(&self, version: i32) -> Result<(), SqliteStoreError> {
        self.execute(&format!("PRAGMA user_version = {version}"), Vec::new()).await?;
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Checks whether a table with the supplied name exists.
    pub async fn tableExists(&self, tableName: &str) -> Result<bool, SqliteStoreError> {
        Ok(self.queryOne(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1 LIMIT 1",
            vec![toSqliteValue(tableName)],
        ).await?.is_some())
    }

    /// Supplies the live store to callbacks so they need not retain their owning store.
    pub fn addInvalidationObserver<F, Fut>(&self, observer: F) -> Result<(), SqliteStoreError>
    where
        F: FnOnce(SqliteStore) -> Fut + Clone + Send + Sync + 'static,
        Fut: Future<Output = Result<(), SqliteStoreError>> + Send + 'static,
    {
        self.registerObserver(QueryScope::Any, Arc::new(move |store| Box::pin(observer.clone()(store))));
        Ok(())
    }

    /// Keeps query observers only while their result flow has readers.
    /// Each execution owns a clone of the callback and can produce a Send future.
    pub(crate) async fn observeQuery<T, F, Fut>(
        &self, scope: QueryScope, query: F,
    ) -> Result<crate::PreferencesDataStore::StateFlow<T>, SqliteStoreError>
    where
        T: Clone + PartialEq + Send + Sync + 'static,
        F: FnOnce(SqliteStore) -> Fut + Clone + Send + Sync + 'static,
        Fut: Future<Output = Result<T, SqliteStoreError>> + Send + 'static,
    {
        let before = self.invalidation.load(Ordering::SeqCst);
        let flow = crate::PreferencesDataStore::StateFlow::new(query.clone()(self.clone()).await?);
        let target = flow.weakTarget();
        // Serialize successive publications to this flow only, never across unrelated queries.
        let refresh = Arc::new(Mutex::new(()));
        let initial = refresh.lock().await;
        let updates = refresh.clone();
        let refreshQuery = query.clone();
        let observer: InvalidationObserver = Arc::new(move |store| {
            let flow = target();
            let query = refreshQuery.clone();
            let updates = updates.clone();
            Box::pin(async move {
                if let Some(flow) = flow {
                    let _refresh = operit_host_api::tracked_lock!("sqlite.refresh", updates);
                    flow.set_value(query(store).await?);
                }
                Ok(())
            })
        });
        let registry = Arc::downgrade(&self.observers);
        self.registerObserver(scope, observer.clone());
        flow.onDetach(move || {
            if let Some(registry) = registry.upgrade() {
                registry.rcu(|current| {
                    current.iter().filter(|(_, item)| !Arc::ptr_eq(item, &observer)).cloned().collect::<Vec<_>>()
                });
            }
        });
        // A commit between the initial query and registration may have missed this observer.
        if self.invalidation.load(Ordering::SeqCst) != before {
            flow.set_value(query(self.clone()).await?);
        }
        drop(initial);
        Ok(flow)
    }

    /// Publish one observer without running it inside the registry update.
    fn registerObserver(&self, scope: QueryScope, observer: InvalidationObserver) {
        self.observers.rcu(|current| {
            let mut observers = (**current).clone();
            observers.push((scope, observer.clone()));
            observers
        });
    }

    #[allow(non_snake_case)]
    /// Notifies all registered invalidation observers.
    pub async fn notifyInvalidated(&self) -> Result<(), SqliteStoreError> {
        self.notifyChanges(None).await
    }

    /// Deliver general callbacks on every commit and refresh only affected query inputs.
    pub(crate) async fn notifyChanges(&self, message: Option<MessageChange>) -> Result<(), SqliteStoreError> {
        self.invalidation.fetch_add(1, Ordering::SeqCst);
        let observers = self.observers.load_full();
        for (scope, observer) in observers.iter() {
            let affected = match scope {
                QueryScope::Any => true,
                QueryScope::Chats => !matches!(message, Some(MessageChange::Content)),
                QueryScope::MessageCounts => matches!(message, None | Some(MessageChange::Inserted)),
                QueryScope::Other => message.is_none(),
            };
            if affected { observer(self.clone()).await?; }
        }
        Ok(())
    }

    /// Commits successful actions and explicitly rolls back failed actions on every runtime host.
    pub async fn transaction<T, F>(&self, action: F) -> Result<T, SqliteStoreError>
    where
        F: FnOnce(&mut SqliteTransaction<'_>) -> Result<T, SqliteStoreError>,
    {
        let mut connection = self.lockedConnection("sqlite.transaction").await?;
        SqliteTransaction::run(&mut *connection, action)
    }
}

/// Active SQLite transaction wrapper exposed to store migrations and writes.
pub struct SqliteTransaction<'a> {
    inner: Box<dyn RuntimeSqliteTransaction + 'a>,
}

impl<'a> SqliteTransaction<'a> {
    /// Runs a transaction on an exclusively borrowed connection with explicit failure rollback.
    pub(crate) fn run<T>(
        connection: &'a mut dyn RuntimeSqliteConnection,
        action: impl FnOnce(&mut SqliteTransaction<'_>) -> Result<T, SqliteStoreError>,
    ) -> Result<T, SqliteStoreError> {
        let mut transaction = Self { inner: connection.beginTransaction()? };
        match action(&mut transaction) {
            Ok(result) => {
                transaction.inner.commit()?;
                Ok(result)
            }
            Err(action) => match transaction.inner.rollback() {
                Ok(()) => Err(action),
                Err(rollback) => Err(SqliteStoreError::TransactionRollback {
                    action: Box::new(action),
                    rollback,
                }),
            },
        }
    }

    /// Borrows the host transaction for operations shared with the journal.
    pub(crate) fn raw(&mut self) -> &mut dyn RuntimeSqliteTransaction { self.inner.as_mut() }

    /// Executes a statement within this transaction.
    pub fn execute(
        &mut self,
        sql: &str,
        params: Vec<SqliteValue>,
    ) -> Result<usize, SqliteStoreError> {
        Ok(self.inner.execute(sql, params)?)
    }

    pub(crate) fn visitRows(&mut self, sql: &str, params: Vec<SqliteValue>, visitor: &mut dyn FnMut(SqliteRow) -> operit_host_api::HostResult<()>) -> Result<(), SqliteStoreError> {
        self.inner.visitRows(sql, params, visitor)?;
        Ok(())
    }

    /// Runs a query within this transaction and returns all rows.
    pub fn queryRows(
        &mut self,
        sql: &str,
        params: Vec<SqliteValue>,
    ) -> Result<Vec<SqliteRow>, SqliteStoreError> {
        Ok(self.inner.query(sql, params)?)
    }

    /// Runs a query within this transaction and returns the first row, if present.
    pub fn queryOne(
        &mut self,
        sql: &str,
        params: Vec<SqliteValue>,
    ) -> Result<Option<SqliteRow>, SqliteStoreError> {
        Ok(self.queryRows(sql, params)?.into_iter().next())
    }

    #[allow(non_snake_case)]
    /// Returns the last inserted row id for this transaction.
    pub fn lastInsertRowId(&self) -> Result<i64, SqliteStoreError> {
        Ok(self.inner.lastInsertRowId()?)
    }
}

/// Typed row accessor for host-provided SQLite rows.
pub trait SqliteRowGet {
    /// Reads and converts a column by index or name.
    fn get<K, T>(&self, key: K) -> Result<T, SqliteStoreError>
    where
        K: SqliteColumnKey,
        T: FromSqliteValue;
}

impl SqliteRowGet for SqliteRow {
    fn get<K, T>(&self, key: K) -> Result<T, SqliteStoreError>
    where
        K: SqliteColumnKey,
        T: FromSqliteValue,
    {
        T::fromSqliteValue(key.value(self)?)
    }
}

/// Key that can resolve a value from a SQLite row.
pub trait SqliteColumnKey {
    /// Returns the SQLite value addressed by this key.
    fn value<'a>(&self, row: &'a SqliteRow) -> Result<&'a SqliteValue, SqliteStoreError>;
}

impl SqliteColumnKey for usize {
    fn value<'a>(&self, row: &'a SqliteRow) -> Result<&'a SqliteValue, SqliteStoreError> {
        Ok(row.valueAt(*self)?)
    }
}

impl SqliteColumnKey for &str {
    fn value<'a>(&self, row: &'a SqliteRow) -> Result<&'a SqliteValue, SqliteStoreError> {
        Ok(row.valueNamed(self)?)
    }
}

impl SqliteColumnKey for String {
    fn value<'a>(&self, row: &'a SqliteRow) -> Result<&'a SqliteValue, SqliteStoreError> {
        Ok(row.valueNamed(self)?)
    }
}

/// Converts host SQLite values into strongly typed Rust values.
pub trait FromSqliteValue: Sized {
    #[allow(non_snake_case)]
    /// Converts one SQLite value into this Rust type.
    fn fromSqliteValue(value: &SqliteValue) -> Result<Self, SqliteStoreError>;
}

impl FromSqliteValue for String {
    fn fromSqliteValue(value: &SqliteValue) -> Result<Self, SqliteStoreError> {
        Ok(value.asString()?)
    }
}

impl FromSqliteValue for i64 {
    fn fromSqliteValue(value: &SqliteValue) -> Result<Self, SqliteStoreError> {
        Ok(value.asI64()?)
    }
}

impl FromSqliteValue for f64 {
    fn fromSqliteValue(value: &SqliteValue) -> Result<Self, SqliteStoreError> {
        Ok(value.asF64()?)
    }
}

impl FromSqliteValue for i32 {
    fn fromSqliteValue(value: &SqliteValue) -> Result<Self, SqliteStoreError> {
        Ok(value.asI64()? as i32)
    }
}

impl FromSqliteValue for usize {
    fn fromSqliteValue(value: &SqliteValue) -> Result<Self, SqliteStoreError> {
        Ok(value.asI64()? as usize)
    }
}

impl FromSqliteValue for bool {
    fn fromSqliteValue(value: &SqliteValue) -> Result<Self, SqliteStoreError> {
        Ok(value.asI64()? != 0)
    }
}

impl<T: FromSqliteValue> FromSqliteValue for Option<T> {
    fn fromSqliteValue(value: &SqliteValue) -> Result<Self, SqliteStoreError> {
        if value.isNull() {
            Ok(None)
        } else {
            Ok(Some(T::fromSqliteValue(value)?))
        }
    }
}

/// Converts Rust values into host SQLite values.
pub trait ToSqliteValue {
    #[allow(non_snake_case)]
    /// Converts this Rust value into a SQLite value.
    fn toSqliteValue(&self) -> SqliteValue;
}

impl<T: ToSqliteValue + ?Sized> ToSqliteValue for &T {
    fn toSqliteValue(&self) -> SqliteValue {
        (*self).toSqliteValue()
    }
}

impl<T: ToSqliteValue> ToSqliteValue for Option<T> {
    fn toSqliteValue(&self) -> SqliteValue {
        match self {
            Some(value) => value.toSqliteValue(),
            None => SqliteValue::Null,
        }
    }
}

impl ToSqliteValue for str {
    fn toSqliteValue(&self) -> SqliteValue {
        SqliteValue::Text(self.to_string())
    }
}

impl ToSqliteValue for String {
    fn toSqliteValue(&self) -> SqliteValue {
        SqliteValue::Text(self.clone())
    }
}

impl ToSqliteValue for i64 {
    fn toSqliteValue(&self) -> SqliteValue {
        SqliteValue::Integer(*self)
    }
}

impl ToSqliteValue for f64 {
    fn toSqliteValue(&self) -> SqliteValue {
        SqliteValue::Real(*self)
    }
}

impl ToSqliteValue for i32 {
    fn toSqliteValue(&self) -> SqliteValue {
        SqliteValue::Integer(*self as i64)
    }
}

impl ToSqliteValue for usize {
    fn toSqliteValue(&self) -> SqliteValue {
        SqliteValue::Integer(*self as i64)
    }
}

impl ToSqliteValue for bool {
    fn toSqliteValue(&self) -> SqliteValue {
        SqliteValue::Integer(if *self { 1 } else { 0 })
    }
}

#[allow(non_snake_case)]
/// Converts a supported Rust value into a host SQLite value.
pub fn toSqliteValue<T: ToSqliteValue + ?Sized>(value: &T) -> SqliteValue {
    value.toSqliteValue()
}

#[macro_export]
macro_rules! sqliteParams {
    () => {
        Vec::<operit_host_api::SqliteValue>::new()
    };
    ($($value:expr),+ $(,)?) => {
        vec![$($crate::SqliteStore::toSqliteValue(&$value)),+]
    };
}

#[cfg(test)]
mod transaction_lifecycle_tests {
    use super::*;
    use operit_host_api::HostResult;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// Records host lifecycle calls without implementing destructor rollback.
    #[derive(Default)]
    struct LifecycleState {
        commits: AtomicUsize,
        rollbacks: AtomicUsize,
        failRollback: bool,
        failSetup: AtomicBool,
    }

    /// Supplies a transaction whose only cleanup path is the explicit host method.
    struct LifecycleConnection {
        state: Arc<LifecycleState>,
    }

    /// Supplies isolated connections without using global runtime registration.
    struct LifecycleHost {
        state: Arc<LifecycleState>,
    }

    impl operit_host_api::RuntimeSqliteHost for LifecycleHost {
        /// Opens another connection that records the same lifecycle calls.
        fn openSqliteDatabase(&self, _: &str) -> HostResult<Box<dyn RuntimeSqliteConnection>> {
            Ok(Box::new(LifecycleConnection { state: self.state.clone() }))
        }
    }

    impl RuntimeSqliteConnection for LifecycleConnection {
        /// Rejects batch statements outside the lifecycle under test.
        fn executeBatch(&mut self, _: &str) -> HostResult<()> {
            Err(HostError::new("Unexpected lifecycle batch"))
        }

        /// Accepts connection setup and can inject a failure before a replacement is published.
        fn execute(&mut self, sql: &str, _: Vec<SqliteValue>) -> HostResult<usize> {
            match sql {
                "PRAGMA foreign_keys = ON" | "PRAGMA recursive_triggers = ON" => {
                    if self.state.failSetup.load(Ordering::Relaxed) {
                        return Err(HostError::new("Injected connection setup failure"));
                    }
                    Ok(0)
                }
                _ => Err(HostError::new("Unexpected lifecycle execute")),
            }
        }

        /// Rejects connection queries that are unrelated to transaction cleanup.
        fn query(&mut self, _: &str, _: Vec<SqliteValue>) -> HostResult<Vec<SqliteRow>> {
            Err(HostError::new("Unexpected lifecycle query"))
        }

        /// Rejects row-id lookups that are unrelated to transaction cleanup.
        fn lastInsertRowId(&self) -> HostResult<i64> {
            Err(HostError::new("Unexpected lifecycle row id"))
        }

        /// Returns a host transaction with recorded explicit terminal calls.
        fn beginTransaction(&mut self) -> HostResult<Box<dyn RuntimeSqliteTransaction + '_>> {
            Ok(Box::new(LifecycleTransaction {
                state: self.state.clone(),
            }))
        }
    }

    /// Uses explicit lifecycle counters rather than RAII to detect missing rollback calls.
    struct LifecycleTransaction {
        state: Arc<LifecycleState>,
    }

    impl RuntimeSqliteTransaction for LifecycleTransaction {
        /// Reports a deterministic statement error without rolling anything back implicitly.
        fn execute(&mut self, _: &str, _: Vec<SqliteValue>) -> HostResult<usize> {
            Err(HostError::new("Injected action SQL failure"))
        }

        /// Rejects queries that are not needed by the lifecycle test.
        fn query(&mut self, _: &str, _: Vec<SqliteValue>) -> HostResult<Vec<SqliteRow>> {
            Err(HostError::new("Unexpected lifecycle transaction query"))
        }

        /// Rejects row-id lookups that are not needed by the lifecycle test.
        fn lastInsertRowId(&self) -> HostResult<i64> {
            Err(HostError::new("Unexpected lifecycle transaction row id"))
        }

        /// Records the sole successful commit terminal operation.
        fn commit(self: Box<Self>) -> HostResult<()> {
            self.state.commits.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }

        /// Records explicit rollback and optionally reports the independent injected cleanup failure.
        fn rollback(self: Box<Self>) -> HostResult<()> {
            self.state.rollbacks.fetch_add(1, Ordering::Relaxed);
            if self.state.failRollback {
                return Err(HostError::new("Injected host rollback failure"));
            }
            Ok(())
        }
    }

    /// Builds a store around the lifecycle-only host so destructor cleanup cannot make the test pass.
    fn lifecycleStore(failRollback: bool) -> (SqliteStore, Arc<LifecycleState>) {
        let state = Arc::new(LifecycleState {
            failRollback,
            ..LifecycleState::default()
        });
        let store = SqliteStore {
            storage: None,
            path: PathBuf::from("transaction-lifecycle-test"),
            storagePath: "transaction-lifecycle-test".into(),
            sqliteHost: Arc::new(LifecycleHost { state: state.clone() }),
            connection: Arc::new(SharedConnection::new(Some(Box::new(LifecycleConnection {
                state: state.clone(),
            })))),
            reader: None,
            observers: Arc::new(ArcSwap::from_pointee(Vec::new())),
            invalidation: Arc::new(AtomicUsize::new(0)),
            executionLeases: Arc::new(ChatExecutionLeases::default()),
        };
        (store, state)
    }

    /// A queued writer must not delay committed reads, and a pinned read must not prevent commit.
    #[tokio::test]
    async fn chat_reads_and_writes_hold_independent_slots() {
        let root = std::env::temp_dir().join(format!("operit-locks-{}", uuid::Uuid::new_v4()));
        let host = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
            root.join("runtime"), root.join("workspaces"),
        ));
        let store = SqliteStore::chatDatabase(host, "runtime/chat.sqlite");
        store.initializeConnection(|db| async move {
            db.executeBatch("CREATE TABLE t(v INTEGER); INSERT INTO t VALUES(1)").await
        }).await.unwrap();
        let mut writer = store.lockedConnection("test.writer").await.unwrap();
        writer.executeBatch("BEGIN IMMEDIATE; UPDATE t SET v=2").unwrap();
        let mut next = Box::pin(store.execute("UPDATE t SET v=3", vec![]));
        assert!(futures_util::poll!(&mut next).is_pending());
        let read = store.queryScalar::<i64>("SELECT v FROM t", vec![]);
        assert_eq!(tokio::time::timeout(std::time::Duration::from_secs(3), read).await.unwrap().unwrap(), 1);
        {
            let mut reader = store.reader.as_ref().unwrap().lock().await;
            let mut snapshot = reader.as_mut().unwrap().beginReadTransaction().unwrap();
            assert_eq!(snapshot.query("SELECT v FROM t", vec![]).unwrap()[0].get::<_, i64>(0).unwrap(), 1);
            writer.executeBatch("COMMIT").unwrap();
            assert_eq!(snapshot.query("SELECT v FROM t", vec![]).unwrap()[0].get::<_, i64>(0).unwrap(), 1);
            snapshot.commit().unwrap();
        }
        drop(writer);
        assert_eq!(next.await.unwrap(), 1);
        assert_eq!(store.readTransaction(|tx| tx.queryOne("SELECT v FROM t", vec![])?.unwrap().get::<_, i64>(0)).await.unwrap(), 3);
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A slow first query must not block another subscription or miss a concurrent invalidation.
    #[tokio::test]
    async fn chat_subscription_initialization_is_independent_and_catches_changes() {
        let (store, _) = lifecycleStore(false);
        let calls = Arc::new(AtomicUsize::new(0));
        let release = Arc::new(tokio::sync::Notify::new());
        let gate = release.clone();
        let mut slow = Box::pin(store.observeQuery(QueryScope::Any, async move |_| {
            let version = calls.fetch_add(1, Ordering::SeqCst);
            if version == 0 { gate.notified().await; }
            Ok(version)
        }));
        assert!(futures_util::poll!(&mut slow).is_pending());
        let other = tokio::time::timeout(std::time::Duration::from_secs(3), async {
            let other = store.observeQuery(QueryScope::Any, async |_| Ok(7)).await.unwrap();
            store.notifyInvalidated().await.unwrap();
            other
        }).await.unwrap();
        release.notify_one();
        assert_eq!(slow.await.unwrap().value(), 1);
        assert_eq!(other.value(), 7);
    }

    /// Chat observers must not keep their own SQLite connection alive after runtime teardown.
    #[tokio::test]
    async fn chat_observers_release_database_connection() {
        let root = std::env::temp_dir().join(format!(
            "operit-observer-lifecycle-{}",
            uuid::Uuid::new_v4()
        ));
        let host = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
            root.join("runtime"),
            root.join("workspaces"),
        ));
        let store = SqliteStore::openWithHost(host, "runtime/observers.sqlite").unwrap();
        store
            .executeBatch("CREATE TABLE chats (pinned INTEGER, displayOrder INTEGER)")
            .await
            .unwrap();
        let connection = Arc::downgrade(&store.connection);
        let flow = crate::dao::ChatDao::ChatDao::new(store.clone())
            .getAllChats()
            .await
            .unwrap();
        store.notifyInvalidated().await.unwrap();
        assert!(flow.value().is_empty());
        let transient = crate::dao::ChatDao::ChatDao::new(store.clone()).getAllChats().await.unwrap();
        assert_eq!(store.observers.load().len(), 2);
        drop(transient);
        assert_eq!(store.observers.load().len(), 1);
        drop(store);
        assert!(
            connection.upgrade().is_none(),
            "chat observer retains its own database connection"
        );
        drop(flow);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A foreground query parks during a row visit and resumes after the connection is released.
    #[tokio::test]
    async fn async_query_waits_for_visit_rows_without_blocking() {
        use std::future::Future;
        use std::task::{Context, Wake, Waker};

        #[derive(Default)]
        struct QueryWake(AtomicBool);

        impl Wake for QueryWake {
            /// Records that the released connection woke the parked query.
            fn wake(self: Arc<Self>) {
                self.0.store(true, Ordering::Relaxed);
            }
        }

        /// The download future can be scheduled by the runtime's Send executor.
        fn require_send(_: &impl Send) {}

        let root = std::env::temp_dir().join(format!("operit-sqlite-wakeup-{}", uuid::Uuid::new_v4()));
        let host = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
            root.join("runtime"), root.join("workspaces"),
        ));
        let store = SqliteStore::openWithHost(host, "runtime/wakeup.sqlite").unwrap();
        let foreground = store.clone();
        let mut query = Box::pin(async move { foreground.queryOne("SELECT 42", vec![]).await });
        require_send(&query);
        let wake = Arc::new(QueryWake::default());
        let waker = Waker::from(wake.clone());

        let observed = wake.clone();
        let mut query = store.runConnection("sqlite.visitRows", move |connection| {
            connection.visitRows("SELECT 1", vec![], &mut |_| {
                let mut context = Context::from_waker(&waker);
                assert!(query.as_mut().poll(&mut context).is_pending());
                assert!(!observed.0.load(Ordering::Relaxed));
                Ok(())
            })?;
            Ok(query)
        }).await.unwrap();

        assert!(wake.0.load(Ordering::Relaxed));
        let row = query.as_mut().await.unwrap().expect("query resumed after visitRows released the connection");
        assert_eq!(row.get::<_, i64>(0).unwrap(), 42);
        drop(query);
        drop(store);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// A real SQLite writer conflict must park this caller and keep the connection owned after cancellation.
    #[tokio::test]
    async fn blocked_native_statement_allows_foreground_progress_and_keeps_its_slot() {
        use operit_host_api::RuntimeSqliteHost;
        let root = std::env::temp_dir().join(format!("operit-io-{}", uuid::Uuid::new_v4()));
        let host = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
            root.join("runtime"), root.join("workspaces"),
        ));
        let path = "runtime/sync.sqlite";
        let store = SqliteStore::openWithHost(host.clone(), path).unwrap();
        let foreground = SqliteStore::openWithHost(host.clone(), "runtime/other.sqlite").unwrap();
        store.executeBatch("CREATE TABLE log(id INTEGER PRIMARY KEY)").await.unwrap();
        let mut owner = host.openSqliteDatabase(path).unwrap();
        owner.executeBatch("BEGIN IMMEDIATE").unwrap();
        let (started, entered) = tokio::sync::oneshot::channel();
        let mut write = Box::pin(store.runConnection("sqlite.write", move |db| {
            started.send(()).unwrap();
            db.execute("INSERT INTO log VALUES(1)", vec![])?;
            Ok(())
        }));
        tokio::select! {
            result = &mut write => panic!("write returned before the other writer released SQLite: {result:?}"),
            result = entered => result.unwrap(),
        }
        drop(write);
        let mut next = Box::pin(store.queryScalar::<i64>("SELECT count(*) FROM log", vec![]));
        assert!(futures_util::poll!(&mut next).is_pending());
        assert_eq!(foreground.queryScalar::<i64>("SELECT 42", vec![]).await.unwrap(), 42);
        assert!(futures_util::poll!(&mut next).is_pending());
        owner.executeBatch("ROLLBACK").unwrap();
        assert_eq!(next.await.unwrap(), 1);
        drop((owner, store, foreground));
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Exercise both native synchronization workers and a foreground write on the same Host.
    #[tokio::test]
    async fn saturated_sync_storage_still_admits_foreground_and_commits_after_cancel() {
        use operit_host_api::{HostRuntimeTaskSchedulerHost, RuntimeSqliteHost};
        let root = std::env::temp_dir().join(format!("operit-lanes-{}", uuid::Uuid::new_v4()));
        let host = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
            root.join("runtime"), root.join("workspaces"),
        ));
        let scheduler = operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new();
        let foreground = SqliteStore::openWithHost(host.clone(), "runtime/foreground.sqlite").unwrap();
        let mut writes = Vec::new();
        for path in ["runtime/a.sqlite", "runtime/b.sqlite"] {
            let store = SqliteStore::openWithHost(host.clone(), path).unwrap();
            store.executeBatch("CREATE TABLE log(id INTEGER PRIMARY KEY)").await.unwrap();
            let mut owner = host.openSqliteDatabase(path).unwrap();
            owner.executeBatch("BEGIN IMMEDIATE").unwrap();
            let (started, entered) = tokio::sync::oneshot::channel();
            let (done, result) = tokio::sync::oneshot::channel();
            scheduler.scheduleSynchronizationTask("sync.test", Box::new(move || Box::pin(async move {
                let outcome = store.runConnection("sync.test.write", move |db| {
                    started.send(()).unwrap();
                    db.execute("INSERT INTO log VALUES(1)", vec![])?;
                    Ok(())
                }).await;
                drop(store);
                done.send(outcome).unwrap();
            }))).unwrap();
            writes.push((owner, entered, result));
        }
        for (_, entered, _) in &mut writes { entered.await.unwrap(); }
        let (ready, started) = tokio::sync::oneshot::channel();
        let (resume, wait) = tokio::sync::oneshot::channel();
        let (notified, complete) = tokio::sync::oneshot::channel();
        let mut write = Box::pin(foreground.runTransactionWithCommit(|tx| {
            tx.execute("CREATE TABLE committed(value INTEGER)", vec![])?;
            Ok(((), true))
        }, move |database| async move {
            ready.send(()).unwrap();
            wait.await.unwrap();
            let value = database.queryScalar::<i64>("SELECT count(*) FROM committed", vec![]).await?;
            drop(database);
            notified.send(value).unwrap();
            Ok(())
        }));
        tokio::select! {
            result = &mut write => panic!("commit callback was not suspended: {result:?}"),
            event = started => event.unwrap(),
        }
        drop(write);
        resume.send(()).unwrap();
        assert_eq!(complete.await.unwrap(), 0);
        // Each parent can be affine to the worker running the other statement. Check both
        // reservations before releasing either, then unlock both before joining the parents.
        for (_, _, result) in &mut writes {
            let status = result.try_recv();
            assert!(matches!(status, Err(tokio::sync::oneshot::error::TryRecvError::Empty)),
                "background write returned during the foreground call: {status:?}");
        }
        for (owner, _, _) in &mut writes { owner.executeBatch("ROLLBACK").unwrap(); }
        for (_, _, result) in writes { result.await.unwrap().unwrap(); }
        drop(foreground);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Keeps a failed replacement closed until undo installs a fully configured handle.
    #[tokio::test]
    async fn failed_file_reopen_keeps_both_errors_and_admits_undo() {
        let (store, state) = lifecycleStore(false);
        state.failSetup.store(true, Ordering::Relaxed);
        let error = store.withDatabaseFile(|| {
            Err::<(), _>(SqliteStoreError::Message("Injected copy failure".into()))
        }).await.unwrap_err();
        let SqliteStoreError::FileReplacementReopen { action, reopen } = error else {
            panic!("Expected both replacement errors, got {error}");
        };
        assert_eq!(action.to_string(), "Injected copy failure");
        assert_eq!(reopen.to_string(), "Injected connection setup failure");
        assert!(store.connection.lock().await.is_none());

        store.undoFileReplacement(|| {
            state.failSetup.store(false, Ordering::Relaxed);
            Ok(())
        }).await.unwrap();
        assert!(store.connection.lock().await.is_some());
    }

    /// Requires exactly one explicit rollback and preserves the original failed statement error.
    #[tokio::test]
    async fn failed_action_rolls_back_explicitly_without_destructor_cleanup() {
        let (store, state) = lifecycleStore(false);
        let error = store
            .transaction::<(), _>(|transaction| {
                transaction.execute("injected failure", Vec::new())?;
                Ok(())
            })
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), "host error: Injected action SQL failure");
        assert_eq!((state.commits.load(Ordering::Relaxed), state.rollbacks.load(Ordering::Relaxed)), (0, 1));
    }

    /// Reports both the action failure and explicit rollback failure instead of losing either error.
    #[tokio::test]
    async fn rollback_failure_preserves_both_action_and_host_errors() {
        let (store, state) = lifecycleStore(true);
        let error = store
            .transaction::<(), _>(|transaction| {
                transaction.execute("injected failure", Vec::new())?;
                Ok(())
            })
            .await
            .unwrap_err();
        match error {
            SqliteStoreError::TransactionRollback { action, rollback } => {
                assert_eq!(
                    action.to_string(),
                    "host error: Injected action SQL failure"
                );
                assert_eq!(rollback.to_string(), "Injected host rollback failure");
            }
            other => panic!("Expected both transaction errors, got {other}"),
        }
        assert_eq!((state.commits.load(Ordering::Relaxed), state.rollbacks.load(Ordering::Relaxed)), (0, 1));
    }

    /// Requires a successful action to commit exactly once without calling rollback.
    #[tokio::test]
    async fn successful_action_commits_once() {
        let (store, state) = lifecycleStore(false);
        assert_eq!(store.transaction(|_| Ok(7)).await.unwrap(), 7);
        assert_eq!((state.commits.load(Ordering::Relaxed), state.rollbacks.load(Ordering::Relaxed)), (1, 0));
    }
}
