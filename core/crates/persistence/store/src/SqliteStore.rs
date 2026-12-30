use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};

use operit_host_api::{HostError, RuntimeSqliteConnection, RuntimeSqliteTransaction};
use arc_swap::ArcSwap;
use thiserror::Error;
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
    #[error("sqlite connection mutex poisoned")]
    MutexPoisoned,
    #[error("sqlite invalidation observer mutex poisoned")]
    ObserverMutexPoisoned,
    #[error("transaction failed: {action}; explicit rollback failed: {rollback}")]
    TransactionRollback {
        action: Box<SqliteStoreError>,
        rollback: HostError,
    },
    #[error("{0}")]
    Message(String),
}

type InvalidationObserver = Arc<dyn Fn(&SqliteStore) -> Result<(), SqliteStoreError> + Send + Sync>;

// TEMPORARY WASM EXCEPTION (build_platform_api_guard.rs, store_mutex_budget).
// The build warning remains intentional. Contention can still block execution.
// Queries, chat admission, transactions, backup and restore share a mutable
// Host connection. Closing it for file replacement must exclude all live
// borrows. Opening a second writer would also bypass the chat lease checks.
// Long SQL calls and nested acquisition can stall the browser worker.
//
// Migration: move the handle into a single asynchronous connection owner.
// Pass a borrowed transaction through DAO calls and queue file replacement
// on the same owner. Preserve explicit rollback errors and the closed state
// when reopening fails. Remove this exception after concurrent cold opens,
// rollback, backup and restore with active chat leases have been exercised.
type SharedConnection = Mutex<Option<Box<dyn RuntimeSqliteConnection>>>;

/// Borrows the live handle without extending its lifetime or opening a second writer during backups.
#[derive(Clone)]
pub(crate) struct ChatMaintenance {
    connection: Weak<SharedConnection>,
    leases: Weak<ChatExecutionLeases>,
}

impl ChatMaintenance {
    /// Skip a busy database, a restore, or a running conversation until the next scheduled pass.
    pub(crate) fn reclaim(&self) -> Result<(), HostError> {
        let (Some(leases), Some(connection)) = (self.leases.upgrade(), self.connection.upgrade()) else { return Ok(()); };
        // Release the handle and idle reservation between slices. Foreground work takes priority.
        for pass in 0..8 {
            let Ok(guard) = connection.try_lock() else { return Ok(()); };
            let mut guard = LockWait::new("sqlite.maintenance", connection.as_ref()).acquired(guard);
            let Ok(_reservation) = leases.reserve(DatabaseOperation::Idle) else { return Ok(()); };
            let Some(db) = guard.as_deref_mut() else { return Ok(()); };
            if !crate::SqliteMaintenance::reclaim_chat_batch(db)? {
                if pass == 0 { crate::SqliteMaintenance::reclaim(db)?; }
                break;
            }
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
    observers: Arc<ArcSwap<Vec<InvalidationObserver>>>,
    pub(crate) executionLeases: Arc<ChatExecutionLeases>,
}

/// Holds an open connection for the lifetime of a serialized database operation.
struct LockedConnection<'a>(Guard<std::sync::MutexGuard<'a, Option<Box<dyn RuntimeSqliteConnection>>>>);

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
        ChatMaintenance { connection: Arc::downgrade(&self.connection), leases: Arc::downgrade(&self.executionLeases) }
    }

    /// Validates and reserves one conversation against the same database used by restore.
    pub fn beginChatExecution(&self, chatId: &str) -> Result<ChatExecutionLease, SqliteStoreError> {
        if chatId.trim().is_empty() {
            return Err(SqliteStoreError::Message("Execution requires a real chat id".into()));
        }
        let mut connection = self.lockedConnection("sqlite.beginChatExecution")?;
        self.executionLeases.checkAdmission(chatId)?;
        if connection.query("SELECT id FROM chats WHERE id = ?1", crate::sqliteParams![chatId])?.is_empty() {
            return Err(SqliteStoreError::Message(format!("Execution chat does not exist: {chatId}")));
        }
        let result = self.executionLeases.admit(chatId);
        drop(connection);
        result
    }

    /// Tracks the same resource for queries, transactions, backups and file replacement.
    #[track_caller]
    fn acquire(&self, operation: &'static str) -> Result<Guard<std::sync::MutexGuard<'_, Option<Box<dyn RuntimeSqliteConnection>>>>, SqliteStoreError> {
        let wait = LockWait::new(operation, self.connection.as_ref());
        let guard = self.connection.lock().map_err(|_| SqliteStoreError::MutexPoisoned)?;
        Ok(wait.acquired(guard))
    }

    /// Locks the currently open database connection.
    #[track_caller]
    fn lockedConnection(&self, operation: &'static str) -> Result<LockedConnection<'_>, SqliteStoreError> {
        let guard = self.acquire(operation)?;
        if guard.is_none() {
            return Err(SqliteStoreError::Message("SQLite database is closed".into()));
        }
        Ok(LockedConnection(guard))
    }


    /// Opens an explicitly validated host path without platform-specific filesystem access.
    pub fn openWithHost(host: Arc<dyn operit_host_api::RuntimeSqliteHost>, storagePath: &str) -> Result<Self, SqliteStoreError> {
        let connection = host.openSqliteDatabase(storagePath)?;
        Self::fromConnection(host, storagePath, connection)
    }

    fn fromConnection(host: Arc<dyn operit_host_api::RuntimeSqliteHost>, storagePath: &str, mut connection: Box<dyn RuntimeSqliteConnection>) -> Result<Self, SqliteStoreError> {
        connection.execute("PRAGMA foreign_keys = ON", Vec::new())?;
        connection.execute("PRAGMA recursive_triggers = ON", Vec::new())?;
        Ok(Self::withConnection(host, storagePath, Some(connection)))
    }

    /// Reserve the shared connection slot before any database file is opened.
    pub(crate) fn withConnection(
        host: Arc<dyn operit_host_api::RuntimeSqliteHost>,
        storagePath: &str,
        connection: Option<Box<dyn RuntimeSqliteConnection>>,
    ) -> Self {
        Self {
            path: PathBuf::from(storagePath),
            storagePath: storagePath.to_string(),
            storage: host.runtimeStorage(),
            sqliteHost: host,
            connection: Arc::new(Mutex::new(connection)),
            observers: Arc::new(ArcSwap::from_pointee(Vec::new())),
            executionLeases: Arc::new(ChatExecutionLeases::default()),
        }
    }

    /// Only the owner of this database connection may install its migrated handle.
    /// Failed migrations drop the private connection and leave the slot available for retry.
    pub(crate) fn initializeConnection<E: From<SqliteStoreError>>(
        &self, migrate: impl FnOnce(Self) -> Result<(), E>,
    ) -> Result<(), E> {
        let mut slot = self.acquire("sqlite.initialize")?;
        if slot.is_some() { return Ok(()); }
        let mut private = Self::openWithHost(self.sqliteHost.clone(), &self.storagePath)?;
        private.path = self.path.clone();
        migrate(private.clone())?;
        let connection = Arc::try_unwrap(private.connection)
            .map_err(|_| SqliteStoreError::Message("Migration retained a private SQLite handle".into()))?
            .into_inner().map_err(|_| SqliteStoreError::MutexPoisoned)?;
        *slot = connection;
        Ok(())
    }

    /// Build a replacement beside the original, publishing only after both handles close.
    #[track_caller]
    pub(crate) fn rebuild(&self, build: impl FnOnce(&Self) -> Result<bool, SqliteStoreError>) -> Result<bool, SqliteStoreError> {
        let Some(storage) = &self.storage else { return Ok(false); };
        let Some(mut session) = storage.openWriteSession(&self.storagePath)? else { return Ok(false); };
        let Some(connection) = session.openStagedSqlite()? else { return Ok(false); };
        // Prepare the private staging database before taking ownership of the live connection.
        let stage = Self::fromConnection(self.sqliteHost.clone(), &self.storagePath, connection)?;
        stage.executeBatch("PRAGMA auto_vacuum=INCREMENTAL; PRAGMA main.cache_size=-32768;")?;
        let mut guard = self.lockedConnection("sqlite.rebuild")?;
        let Some(main) = guard.query("PRAGMA database_list", vec![])?.into_iter().next() else { return Ok(false); };
        let source: String = main.get("file")?;
        if source.is_empty() { return Ok(false); }
        stage.execute("ATTACH DATABASE ?1 AS previous", vec![SqliteValue::Text(source)])?;
        if !build(&stage)? { return Ok(false); }
        drop(stage);
        self.reopenAfter(&mut guard.0, || Ok(session.commit()?))?;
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
    #[track_caller]
    pub fn withDatabaseFile<T>(&self, copy: impl FnOnce() -> Result<T, SqliteStoreError>) -> Result<T, SqliteStoreError> {
        let mut guard = self.acquire("sqlite.withDatabaseFile")?;
        if guard.is_none() {
            return Err(SqliteStoreError::Message("SQLite database is closed".into()));
        }
        self.reopenAfter(&mut guard, copy)
    }

    /// Restores the saved file even if the rejected replacement could not be opened.
    #[track_caller]
    pub fn undoFileReplacement(&self, undo: impl FnOnce() -> Result<(), SqliteStoreError>) -> Result<(), SqliteStoreError> {
        let mut guard = self.acquire("sqlite.undoFileReplacement")?;
        self.reopenAfter(&mut guard, undo)
    }

    /// Keeps all file operations and connection initialization inside the same exclusive access.
    fn reopenAfter<T>(&self, guard: &mut Option<Box<dyn RuntimeSqliteConnection>>, copy: impl FnOnce() -> Result<T, SqliteStoreError>) -> Result<T, SqliteStoreError> {
        drop(guard.take());
        let result = copy();
        let connection = self.sqliteHost.openSqliteDatabase(&self.storagePath)?;
        *guard = Some(connection);
        guard.as_mut().expect("reopened SQLite connection").execute("PRAGMA foreign_keys = ON", Vec::new())?;
        guard.as_mut().expect("reopened SQLite connection").execute("PRAGMA recursive_triggers = ON", Vec::new())?;
        result
    }

    #[allow(non_snake_case)]
    /// Executes a SQL batch against the store connection.
    #[track_caller]
    pub fn executeBatch(&self, sql: &str) -> Result<(), SqliteStoreError> {
        Ok(self.lockedConnection("sqlite.executeBatch")?.executeBatch(sql)?)
    }

    /// Executes a single SQL statement and returns the affected row count.
    #[track_caller]
    pub fn execute(&self, sql: &str, params: Vec<SqliteValue>) -> Result<usize, SqliteStoreError> {
        Ok(self.lockedConnection("sqlite.execute")?.execute(sql, params)?)
    }

    #[track_caller]
    pub(crate) fn visitRows(&self, sql: &str, params: Vec<SqliteValue>, visitor: &mut dyn FnMut(SqliteRow) -> operit_host_api::HostResult<()>) -> Result<(), SqliteStoreError> {
        Ok(self.lockedConnection("sqlite.visitRows")?.visitRows(sql, params, visitor)?)
    }

    /// Runs a query and returns all rows.
    #[track_caller]
    pub fn queryRows(
        &self,
        sql: &str,
        params: Vec<SqliteValue>,
    ) -> Result<Vec<SqliteRow>, SqliteStoreError> {
        Ok(self.lockedConnection("sqlite.queryRows")?.query(sql, params)?)
    }

    /// Runs a query and returns the first row, if one exists.
    #[track_caller]
    pub fn queryOne(
        &self,
        sql: &str,
        params: Vec<SqliteValue>,
    ) -> Result<Option<SqliteRow>, SqliteStoreError> {
        Ok(self.queryRows(sql, params)?.into_iter().next())
    }

    /// Runs a query and converts the first column of the first row.
    #[track_caller]
    pub fn queryScalar<T: FromSqliteValue>(
        &self,
        sql: &str,
        params: Vec<SqliteValue>,
    ) -> Result<T, SqliteStoreError> {
        let row = self.queryOne(sql, params)?.ok_or_else(|| {
            SqliteStoreError::Message("sqlite query returned no rows".to_string())
        })?;
        row.get(0)
    }

    #[allow(non_snake_case)]
    /// Reads SQLite's `PRAGMA user_version` value.
    pub fn getUserVersion(&self) -> Result<i32, SqliteStoreError> {
        self.queryScalar("PRAGMA user_version", Vec::new())
    }

    #[allow(non_snake_case)]
    /// Writes SQLite's `PRAGMA user_version` value.
    pub fn setUserVersion(&self, version: i32) -> Result<(), SqliteStoreError> {
        self.execute(&format!("PRAGMA user_version = {version}"), Vec::new())?;
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Checks whether a table with the supplied name exists.
    pub fn tableExists(&self, tableName: &str) -> Result<bool, SqliteStoreError> {
        Ok(self.queryOne(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1 LIMIT 1",
            vec![toSqliteValue(tableName)],
        )?.is_some())
    }

    #[allow(non_snake_case)]
    /// Supplies the live store to callbacks so they need not retain their owning store.
    pub fn addInvalidationObserver<F>(&self, observer: F) -> Result<(), SqliteStoreError>
    where
        F: Fn(&SqliteStore) -> Result<(), SqliteStoreError> + Send + Sync + 'static,
    {
        self.registerObserver(Arc::new(observer));
        Ok(())
    }

    /// Keep query observers only while their result flow has readers.
    pub(crate) fn observeQuery<T>(
        &self,
        query: impl Fn(&Self) -> Result<T, SqliteStoreError> + Send + Sync + 'static,
    ) -> Result<crate::PreferencesDataStore::StateFlow<T>, SqliteStoreError>
    where T: Clone + PartialEq + Send + Sync + 'static {
        let flow = crate::PreferencesDataStore::StateFlow::new(query(self)?);
        let target = flow.weakTarget();
        let observer: InvalidationObserver = Arc::new(move |store| {
            if let Some(flow) = target() { flow.set_value(query(store)?); }
            Ok(())
        });
        let registry = Arc::downgrade(&self.observers);
        self.registerObserver(observer.clone());
        flow.onDetach(move || {
            if let Some(registry) = registry.upgrade() {
                registry.rcu(|current| {
                    current.iter().filter(|item| !Arc::ptr_eq(item, &observer)).cloned().collect::<Vec<_>>()
                });
            }
        });
        Ok(flow)
    }

    /// Publish one observer without running it inside the registry update.
    fn registerObserver(&self, observer: InvalidationObserver) {
        self.observers.rcu(|current| {
            let mut observers = (**current).clone();
            observers.push(observer.clone());
            observers
        });
    }

    #[allow(non_snake_case)]
    /// Notifies all registered invalidation observers.
    pub fn notifyInvalidated(&self) -> Result<(), SqliteStoreError> {
        let observers = self.observers.load_full();
        for observer in observers.iter() {
            observer(self)?;
        }
        Ok(())
    }

    /// Commits successful actions and explicitly rolls back failed actions on every runtime host.
    #[track_caller]
    pub fn transaction<T, F>(&self, action: F) -> Result<T, SqliteStoreError>
    where
        F: FnOnce(&mut SqliteTransaction<'_>) -> Result<T, SqliteStoreError>,
    {
        let mut connection = self.lockedConnection("sqlite.transaction")?;
        let transaction = connection.beginTransaction()?;
        let mut transaction = SqliteTransaction { inner: transaction };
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
}

/// Active SQLite transaction wrapper exposed to store migrations and writes.
pub struct SqliteTransaction<'a> {
    inner: Box<dyn RuntimeSqliteTransaction + 'a>,
}

impl SqliteTransaction<'_> {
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

    /// Records host lifecycle calls without implementing destructor rollback.
    #[derive(Default)]
    struct LifecycleState {
        commits: usize,
        rollbacks: usize,
        failRollback: bool,
    }

    /// Supplies a transaction whose only cleanup path is the explicit host method.
    struct LifecycleConnection {
        state: Arc<Mutex<LifecycleState>>,
    }

    /// Supplies isolated connections without using global runtime registration.
    struct LifecycleHost {
        state: Arc<Mutex<LifecycleState>>,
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

        /// Rejects nontransactional statements in this lifecycle test.
        fn execute(&mut self, _: &str, _: Vec<SqliteValue>) -> HostResult<usize> {
            Err(HostError::new("Unexpected lifecycle execute"))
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
        state: Arc<Mutex<LifecycleState>>,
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
            self.state.lock().unwrap().commits += 1;
            Ok(())
        }

        /// Records explicit rollback and optionally reports the independent injected cleanup failure.
        fn rollback(self: Box<Self>) -> HostResult<()> {
            let mut state = self.state.lock().unwrap();
            state.rollbacks += 1;
            if state.failRollback {
                return Err(HostError::new("Injected host rollback failure"));
            }
            Ok(())
        }
    }

    /// Builds a store around the lifecycle-only host so destructor cleanup cannot make the test pass.
    fn lifecycleStore(failRollback: bool) -> (SqliteStore, Arc<Mutex<LifecycleState>>) {
        let state = Arc::new(Mutex::new(LifecycleState {
            failRollback,
            ..LifecycleState::default()
        }));
        let store = SqliteStore {
            storage: None,
            path: PathBuf::from("transaction-lifecycle-test"),
            storagePath: "transaction-lifecycle-test".into(),
            sqliteHost: Arc::new(LifecycleHost { state: state.clone() }),
            connection: Arc::new(Mutex::new(Some(Box::new(LifecycleConnection {
                state: state.clone(),
            })))),
            observers: Arc::new(ArcSwap::from_pointee(Vec::new())),
            executionLeases: Arc::new(ChatExecutionLeases::default()),
        };
        (store, state)
    }

    /// Chat observers must not keep their own SQLite connection alive after runtime teardown.
    #[test]
    fn chat_observers_release_database_connection() {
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
            .unwrap();
        let connection = Arc::downgrade(&store.connection);
        let flow = crate::dao::ChatDao::ChatDao::new(store.clone())
            .getAllChats()
            .unwrap();
        store.notifyInvalidated().unwrap();
        assert!(flow.value().is_empty());
        let transient = crate::dao::ChatDao::ChatDao::new(store.clone()).getAllChats().unwrap();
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

    /// Requires exactly one explicit rollback and preserves the original failed statement error.
    #[test]
    fn failed_action_rolls_back_explicitly_without_destructor_cleanup() {
        let (store, state) = lifecycleStore(false);
        let error = store
            .transaction::<(), _>(|transaction| {
                transaction.execute("injected failure", Vec::new())?;
                Ok(())
            })
            .unwrap_err();
        assert_eq!(error.to_string(), "host error: Injected action SQL failure");
        let state = state.lock().unwrap();
        assert_eq!((state.commits, state.rollbacks), (0, 1));
    }

    /// Reports both the action failure and explicit rollback failure instead of losing either error.
    #[test]
    fn rollback_failure_preserves_both_action_and_host_errors() {
        let (store, state) = lifecycleStore(true);
        let error = store
            .transaction::<(), _>(|transaction| {
                transaction.execute("injected failure", Vec::new())?;
                Ok(())
            })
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
        let state = state.lock().unwrap();
        assert_eq!((state.commits, state.rollbacks), (0, 1));
    }

    /// Requires a successful action to commit exactly once without calling rollback.
    #[test]
    fn successful_action_commits_once() {
        let (store, state) = lifecycleStore(false);
        assert_eq!(store.transaction(|_| Ok(7)).unwrap(), 7);
        let state = state.lock().unwrap();
        assert_eq!((state.commits, state.rollbacks), (1, 0));
    }
}
