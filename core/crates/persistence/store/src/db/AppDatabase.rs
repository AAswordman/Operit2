use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use arc_swap::ArcSwapOption;

use crate::ChatExecutionLease::DatabaseOperation;
use crate::RuntimeStorePaths::RuntimeStorePaths;
use crate::SqliteStore::{SqliteRowGet, SqliteStore, SqliteStoreError};
use thiserror::Error;

use crate::dao::ChatDao::ChatDao;
use crate::dao::MessageDao::MessageDao;
use crate::dao::MessagePartDao::MessagePartDao;
use crate::dao::MessageVariantDao::MessageVariantDao;
use crate::sqliteParams;
use operit_model::MessagePart::MessagePart;
use operit_model::MessagePartCodec::MessagePartCodec;
use operit_model::MessagePartEntity::MessagePartEntity;

/// Current SQLite schema version expected by the runtime.
pub const DATABASE_VERSION: i32 = 35;

#[derive(Debug, Error)]
/// Error surface for opening and migrating the application database.
pub enum AppDatabaseError {
    #[error(transparent)]
    Store(#[from] SqliteStoreError),
    #[error("database version {actual} is newer than runtime version {expected}")]
    DatabaseVersionTooNew { actual: i32, expected: i32 },
    #[error("missing migration from version {from} to {to}")]
    MissingMigration { from: i32, to: i32 },
}

#[derive(Clone)]
/// Shared SQLite database wrapper exposing typed DAO factories.
pub struct AppDatabase {
    store: SqliteStore,
}

/// Identifies one shared database by its SQLite host and resolved database path, so
/// runtimes over distinct hosts (per-identity cores) never share one handle.
#[derive(Clone)]
struct AppDatabaseRegistryKey {
    sqliteHost: std::sync::Weak<dyn operit_host_api::RuntimeSqliteHost>,
    databasePath: String,
}

impl PartialEq for AppDatabaseRegistryKey {
    /// Compares registry keys by SQLite-host identity and database path.
    fn eq(&self, other: &Self) -> bool {
        std::sync::Weak::ptr_eq(&self.sqliteHost, &other.sqliteHost)
            && self.databasePath == other.databasePath
    }
}

impl Eq for AppDatabaseRegistryKey {}

impl std::hash::Hash for AppDatabaseRegistryKey {
    /// Hashes registry keys by SQLite-host identity and database path.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (std::sync::Weak::as_ptr(&self.sqliteHost) as *const () as usize).hash(state);
        self.databasePath.hash(state);
    }
}

/// A slot can be discovered before the schema is ready, but only ready handles escape.
struct DatabaseEntry {
    database: Arc<AppDatabase>,
    ready: AtomicBool,
}

static INSTANCES: ArcSwapOption<std::collections::HashMap<AppDatabaseRegistryKey, Arc<DatabaseEntry>>> =
    ArcSwapOption::const_empty();

impl AppDatabase {
    /// Creates a DAO for chat metadata rows.
    pub fn chatDao(&self) -> ChatDao {
        ChatDao::new(self.store.clone())
    }

    /// Creates a DAO for message rows.
    pub fn messageDao(&self) -> MessageDao {
        MessageDao::new(self.store.clone())
    }

    /// Creates a DAO for structured message-part rows.
    pub fn messagePartDao(&self) -> MessagePartDao {
        MessagePartDao::new(self.store.clone())
    }

    /// Creates a DAO for message variant rows.
    pub fn messageVariantDao(&self) -> MessageVariantDao {
        MessageVariantDao::new(self.store.clone())
    }

    /// Opens (or returns) the shared database for one explicit SQLite host.
    ///
    /// Instances are keyed by host identity plus the resolved database path, so hosts
    /// bound to different identity roots each own a separate handle.
    pub async fn getDatabaseWithStorage(
        sqliteHost: Arc<dyn operit_host_api::RuntimeSqliteHost>,
        paths: RuntimeStorePaths,
    ) -> Result<Arc<AppDatabase>, AppDatabaseError> {
        let databasePath = crate::RuntimeStorageHost::runtimeStoragePath(&paths.sqlite_database_path());
        let key = AppDatabaseRegistryKey {
            sqliteHost: Arc::downgrade(&sqliteHost),
            databasePath: databasePath.clone(),
        };
        let existing = INSTANCES.load().as_ref().and_then(|instances| instances.get(&key).cloned());
        let entry = match existing {
            Some(entry) => entry,
            None => {
                let mut store = SqliteStore::chatDatabase(sqliteHost, &databasePath);
                store.path = paths.sqlite_database_path();
                let candidate = Arc::new(DatabaseEntry {
                    database: Arc::new(Self { store }),
                    ready: AtomicBool::new(false),
                });
                let previous = INSTANCES.rcu(|current| {
                    if current.as_ref().is_some_and(|entries| entries.contains_key(&key)) {
                        return current.clone();
                    }
                    let mut entries = current.as_deref().cloned().unwrap_or_default();
                    entries.insert(key.clone(), candidate.clone());
                    Some(Arc::new(entries))
                });
                previous.as_ref().and_then(|entries| entries.get(&key)).cloned().unwrap_or(candidate)
            }
        };
        if !entry.ready.load(Ordering::Acquire) {
            entry.database.store.initializeConnection(Self::initializeSchema).await?;
            entry.ready.store(true, Ordering::Release);
        }
        Ok(entry.database.clone())
    }

    /// Migrate a private connection before publishing it to the registered store.
    async fn initializeSchema(store: SqliteStore) -> Result<(), AppDatabaseError> {
        let database = Self { store };
        database.store.executeBatch("PRAGMA page_size=32768;").await?;
        database.openWithMigrations().await?;
        database.store.executeBatch("PRAGMA temp_store=MEMORY; PRAGMA cache_size=-32768; PRAGMA mmap_size=536870912;").await?;
        Ok(())
    }

    /// Detach the registry without letting a late initialization republish an old handle.
    pub fn closeDatabase() {
        INSTANCES.store(None);
    }

    /// Returns the underlying SQLite store.
    pub fn store(&self) -> &SqliteStore {
        &self.store
    }

    /// Opens a private selection without registering it or initializing an empty database.
    pub async fn openBackup(
        host: Arc<dyn operit_host_api::RuntimeSqliteHost>,
        storagePath: &str,
    ) -> Result<Self, SqliteStoreError> {
        let store = SqliteStore::openWithHost(host, storagePath)?;
        if store.getUserVersion().await? == 0 {
            return Err(SqliteStoreError::Message("Select an Operit database backup (.sqlite)".into()));
        }
        Ok(Self { store })
    }

    /// Reads the same DAO totals before and after a restore.
    pub async fn chatCounts(&self) -> Result<(i32, i32), SqliteStoreError> {
        Ok((self.chatDao().getTotalChatCount().await?, self.messageDao().getTotalMessageCount().await?))
    }

    /// Checks and migrates the confirmed private copy before the live database is closed.
    pub async fn prepareRestore(&self) -> Result<(), AppDatabaseError> {
        let integrity: String = self.store.queryScalar("PRAGMA quick_check(1)", vec![]).await?;
        if integrity != "ok" {
            return Err(SqliteStoreError::Message(format!("Damaged database backup: {integrity}")).into());
        }
        self.openWithMigrations().await?;
        // Prepare the chat reader columns without loading message bodies, even for empty backups.
        self.store.queryRows(
            "SELECT c.id, c.title, c.pinned, c.displayOrder, m.chatId, m.timestamp, m.selectedVariantIndex,
                    v.chatId, v.variantIndex, p.chatId, p.content
             FROM chats c, messages m, message_variants v, message_parts p LIMIT 0", vec![],
        ).await?;
        Ok(())
    }

    /// Replaces the closed database file, then opens its schema and refreshes live readers.
    pub async fn restoreDatabaseFile(&self, copy: impl FnOnce() -> Result<(), SqliteStoreError>) -> Result<(), AppDatabaseError> {
        let reservation = self.store.executionLeases.reserve(DatabaseOperation::Idle)?;
        self.store.withDatabaseFile(copy).await?;
        self.openWithMigrations().await?;
        drop(reservation);
        self.store.notifyInvalidated().await?;
        Ok(())
    }

    /// Opens the canonical schema and applies each required physical migration before publishing the database.
    async fn openWithMigrations(&self) -> Result<(), AppDatabaseError> {
        loop {
            let currentVersion = self.store.getUserVersion().await?;
            if currentVersion == DATABASE_VERSION {
                // The UNIQUE constraint already indexes the same four columns in the same order.
                self.store.executeBatch("DROP INDEX IF EXISTS index_message_parts_chatId_messageTimestamp;
                    CREATE INDEX IF NOT EXISTS index_chats_branches ON chats(parentChatId, pinned DESC, displayOrder)
                    WHERE parentChatId IS NOT NULL;").await?;
                return Ok(());
            }
            if currentVersion > DATABASE_VERSION {
                return Err(AppDatabaseError::DatabaseVersionTooNew {
                    actual: currentVersion,
                    expected: DATABASE_VERSION,
                });
            }
            if currentVersion == 0 {
                self.store.executeBatch("PRAGMA auto_vacuum=INCREMENTAL;").await?;
                self.createAllTables().await?;
                self.store.setUserVersion(DATABASE_VERSION).await?;
                continue;
            }

            match currentVersion {
                1 => MIGRATION_1_2(self).await?,
                2 => MIGRATION_2_3(self).await?,
                3 => MIGRATION_3_4(self).await?,
                4 => MIGRATION_4_5(self).await?,
                5 => MIGRATION_5_6(self).await?,
                6 => MIGRATION_6_7(self).await?,
                7 => MIGRATION_7_8(self).await?,
                8 => MIGRATION_8_9(self).await?,
                9 => MIGRATION_9_10(self).await?,
                10 => MIGRATION_10_11(self).await?,
                11 => MIGRATION_11_12(self).await?,
                12 => MIGRATION_12_13(self).await?,
                13 => MIGRATION_13_14(self).await?,
                14 => MIGRATION_14_15(self).await?,
                15 => MIGRATION_15_16(self).await?,
                16 => MIGRATION_16_17(self).await?,
                17 => MIGRATION_17_18(self).await?,
                18 => MIGRATION_18_19(self).await?,
                19 => MIGRATION_19_20(self).await?,
                20 => MIGRATION_20_21(self).await?,
                21 => MIGRATION_21_22(self).await?,
                22 => Box::pin(MIGRATION_22_23(self)).await?,
                23 => MIGRATION_23_24(self).await?,
                24 => MIGRATION_24_25(self).await?,
                25 => MIGRATION_25_26(self).await?,
                26 => MIGRATION_26_27(self).await?,
                27 => MIGRATION_27_28(self).await?,
                28 => MIGRATION_28_29(self).await?,
                29 => MIGRATION_29_30(self).await?,
                30 => MIGRATION_30_31(self).await?,
                31 => MIGRATION_31_32(self).await?,
                32 => MIGRATION_32_33(self).await?,
                33 => Box::pin(MIGRATION_33_34(self)).await?,
                34 => self.store.transaction(|tx| {
                    createMessagePartSets(tx)?;
                    tx.execute("PRAGMA user_version = 35", vec![])?;
                    Ok(())
                }).await?,
                version => {
                    return Err(AppDatabaseError::MissingMigration {
                        from: version,
                        to: version + 1,
                    })
                }
            }
        }
    }

    /// Creates the current production tables through the registered cross-platform SQLite host.
    async fn createAllTables(&self) -> Result<(), SqliteStoreError> {
        createAllTables(&self.store).await
    }

    /// Drops all known application tables.
    pub async fn dropAllTables(&self) -> Result<(), SqliteStoreError> {
        self.store.executeBatch(
            r#"
            DROP TABLE IF EXISTS message_variants;
            DROP TABLE IF EXISTS message_parts;
            DROP TABLE IF EXISTS messages;
            DROP TABLE IF EXISTS chats;
            DROP TABLE IF EXISTS usage_request_records;
            DROP TABLE IF EXISTS usage_reset_watermark;
            DROP TABLE IF EXISTS token_usage_records;
            DROP TABLE IF EXISTS token_stats_models;
            DROP TABLE IF EXISTS sync_sql_versions;
            DROP TABLE IF EXISTS sync_sql_deletions;
            DROP VIEW IF EXISTS sync_sql_operation_parts;
            DROP TABLE IF EXISTS sync_sql_state_parts;
            DROP TABLE IF EXISTS sync_sql_part_sets;
            DROP TABLE IF EXISTS sync_sql_message_part_rows;
            DROP TABLE IF EXISTS sync_sql_message_variant_rows;
            DROP TABLE IF EXISTS sync_sql_message_rows;
            DROP TABLE IF EXISTS sync_sql_chat_rows;
            DROP TABLE IF EXISTS sync_sql_operations;
            DROP TABLE IF EXISTS sync_sql_clocks;
            "#,
        ).await
    }
}

#[allow(non_snake_case)]
/// Upgrades schema version 1 to 2.
async fn MIGRATION_1_2(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.executeBatch(
        r#"
        CREATE TABLE IF NOT EXISTS chats (
            id TEXT NOT NULL,
            title TEXT NOT NULL,
            createdAt INTEGER NOT NULL,
            updatedAt INTEGER NOT NULL,
            inputTokens INTEGER NOT NULL DEFAULT 0,
            outputTokens INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(id)
        );
        CREATE TABLE IF NOT EXISTS messages (
            messageId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
            chatId TEXT NOT NULL,
            sender TEXT NOT NULL,
            content TEXT NOT NULL,
            timestamp INTEGER NOT NULL,
            orderIndex INTEGER NOT NULL,
            FOREIGN KEY(chatId) REFERENCES chats(id) ON DELETE CASCADE
        );
        CREATE INDEX IF NOT EXISTS index_messages_chatId ON messages (chatId);
        PRAGMA user_version = 2;
        "#,
    ).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 2 to 3.
async fn MIGRATION_2_3(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database
        .store
        .executeBatch("ALTER TABLE chats ADD COLUMN \"group\" TEXT; PRAGMA user_version = 3;").await
}

#[allow(non_snake_case)]
/// Upgrades schema version 3 to 4.
async fn MIGRATION_3_4(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.executeBatch(
        r#"
        ALTER TABLE chats ADD COLUMN displayOrder INTEGER NOT NULL DEFAULT 0;
        UPDATE chats SET displayOrder = updatedAt;
        PRAGMA user_version = 4;
        "#,
    ).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 4 to 5.
async fn MIGRATION_4_5(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database
        .store
        .executeBatch("ALTER TABLE chats ADD COLUMN workspace TEXT; PRAGMA user_version = 5;").await
}

#[allow(non_snake_case)]
/// Upgrades schema version 5 to 6.
async fn MIGRATION_5_6(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.executeBatch(
        "ALTER TABLE chats ADD COLUMN currentWindowSize INTEGER NOT NULL DEFAULT 0; PRAGMA user_version = 6;",
    ).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 6 to 7.
async fn MIGRATION_6_7(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.executeBatch(
        "ALTER TABLE messages ADD COLUMN roleName TEXT NOT NULL DEFAULT ''; PRAGMA user_version = 7;",
    ).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 7 to 8.
async fn MIGRATION_7_8(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.executeBatch(
        r#"
        ALTER TABLE chats ADD COLUMN parentChatId TEXT;
        ALTER TABLE chats ADD COLUMN characterCardName TEXT;
        PRAGMA user_version = 8;
        "#,
    ).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 8 to 9.
async fn MIGRATION_8_9(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.executeBatch(
        r#"
        ALTER TABLE messages ADD COLUMN provider TEXT NOT NULL DEFAULT '';
        ALTER TABLE messages ADD COLUMN modelName TEXT NOT NULL DEFAULT '';
        PRAGMA user_version = 9;
        "#,
    ).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 9 to 10.
async fn MIGRATION_9_10(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.executeBatch(
        "ALTER TABLE chats ADD COLUMN locked INTEGER NOT NULL DEFAULT 0; PRAGMA user_version = 10;",
    ).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 10 to 11.
async fn MIGRATION_10_11(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database
        .store
        .executeBatch("ALTER TABLE chats ADD COLUMN workspaceEnv TEXT; PRAGMA user_version = 11;").await
}

#[allow(non_snake_case)]
/// Upgrades schema version 11 to 12.
async fn MIGRATION_11_12(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.executeBatch(
        "ALTER TABLE chats ADD COLUMN characterGroupId TEXT; PRAGMA user_version = 12;",
    ).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 12 to 13.
async fn MIGRATION_12_13(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.executeBatch(
        r#"
        ALTER TABLE messages ADD COLUMN inputTokens INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE messages ADD COLUMN outputTokens INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE messages ADD COLUMN cachedInputTokens INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE messages ADD COLUMN sentAt INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE messages ADD COLUMN outputDurationMs INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE messages ADD COLUMN waitDurationMs INTEGER NOT NULL DEFAULT 0;
        PRAGMA user_version = 13;
        "#,
    ).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 13 to 14.
async fn MIGRATION_13_14(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database
        .store
        .executeBatch("DROP TABLE IF EXISTS problem_records; PRAGMA user_version = 14;").await
}

#[allow(non_snake_case)]
/// Upgrades schema version 14 to 15.
async fn MIGRATION_14_15(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.executeBatch(
        r#"
        ALTER TABLE messages ADD COLUMN selectedVariantIndex INTEGER NOT NULL DEFAULT 0;
        CREATE TABLE IF NOT EXISTS message_variants (
            variantId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
            chatId TEXT NOT NULL,
            messageTimestamp INTEGER NOT NULL,
            variantIndex INTEGER NOT NULL,
            content TEXT NOT NULL,
            roleName TEXT NOT NULL DEFAULT '',
            provider TEXT NOT NULL DEFAULT '',
            modelName TEXT NOT NULL DEFAULT '',
            inputTokens INTEGER NOT NULL DEFAULT 0,
            outputTokens INTEGER NOT NULL DEFAULT 0,
            cachedInputTokens INTEGER NOT NULL DEFAULT 0,
            sentAt INTEGER NOT NULL DEFAULT 0,
            outputDurationMs INTEGER NOT NULL DEFAULT 0,
            waitDurationMs INTEGER NOT NULL DEFAULT 0,
            FOREIGN KEY(chatId) REFERENCES chats(id) ON DELETE CASCADE
        );
        CREATE INDEX IF NOT EXISTS index_message_variants_chatId_messageTimestamp
            ON message_variants (chatId, messageTimestamp);
        CREATE UNIQUE INDEX IF NOT EXISTS index_message_variants_chatId_messageTimestamp_variantIndex
            ON message_variants (chatId, messageTimestamp, variantIndex);
        PRAGMA user_version = 15;
        "#,
    ).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 15 to 16.
async fn MIGRATION_15_16(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.executeBatch(
        "ALTER TABLE messages ADD COLUMN displayMode TEXT NOT NULL DEFAULT 'NORMAL'; PRAGMA user_version = 16;",
    ).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 16 to 17.
async fn MIGRATION_16_17(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.executeBatch(
        r#"
        CREATE INDEX IF NOT EXISTS index_messages_chatId_timestamp
            ON messages (chatId, timestamp);
        PRAGMA user_version = 17;
        "#,
    ).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 17 to 18.
async fn MIGRATION_17_18(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.executeBatch(
        "ALTER TABLE messages ADD COLUMN isFavorite INTEGER NOT NULL DEFAULT 0; PRAGMA user_version = 18;",
    ).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 18 to 19.
async fn MIGRATION_18_19(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.executeBatch(
        r#"
        ALTER TABLE messages ADD COLUMN completedAt INTEGER NOT NULL DEFAULT 0;
        ALTER TABLE message_variants ADD COLUMN completedAt INTEGER NOT NULL DEFAULT 0;
        PRAGMA user_version = 19;
        "#,
    ).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 19 to 20.
async fn MIGRATION_19_20(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    createSyncTables(&database.store).await?;
    database.store.setUserVersion(20).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 20 to 21.
async fn MIGRATION_20_21(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    addColumnIfMissing(
        &database.store,
        "chats",
        "pinned",
        "ALTER TABLE chats ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
    ).await?;
    addColumnIfMissing(
        &database.store,
        "sync_sql_chat_rows",
        "pinned",
        "ALTER TABLE sync_sql_chat_rows ADD COLUMN pinned INTEGER NOT NULL DEFAULT 0",
    ).await?;
    database.store.setUserVersion(21).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 21 to 22.
async fn MIGRATION_21_22(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    createUsageRequestRecordsTable(&database.store).await?;
    database.store.setUserVersion(22).await
}

#[allow(non_snake_case)]
/// Replaces raw message content columns with canonical structured message-part rows.
async fn MIGRATION_22_23(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    let legacyParts = loadLegacyMessageParts(database).await?;
    let legacySyncParts = loadLegacySyncMessageParts(database).await?;
    database.store.transaction(|transaction| {
        transaction.execute(
            r#"
            CREATE TABLE messages_v23 (
                messageId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
                chatId TEXT NOT NULL,
                sender TEXT NOT NULL,
                timestamp INTEGER NOT NULL,
                orderIndex INTEGER NOT NULL,
                roleName TEXT NOT NULL DEFAULT '',
                selectedVariantIndex INTEGER NOT NULL DEFAULT 0,
                provider TEXT NOT NULL DEFAULT '',
                modelName TEXT NOT NULL DEFAULT '',
                inputTokens INTEGER NOT NULL DEFAULT 0,
                outputTokens INTEGER NOT NULL DEFAULT 0,
                cachedInputTokens INTEGER NOT NULL DEFAULT 0,
                sentAt INTEGER NOT NULL DEFAULT 0,
                outputDurationMs INTEGER NOT NULL DEFAULT 0,
                waitDurationMs INTEGER NOT NULL DEFAULT 0,
                completedAt INTEGER NOT NULL DEFAULT 0,
                displayMode TEXT NOT NULL DEFAULT 'NORMAL',
                isFavorite INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY(chatId) REFERENCES chats(id) ON DELETE CASCADE
            )
            "#,
            sqliteParams![],
        )?;
        transaction.execute(
            r#"
            INSERT INTO messages_v23 (
                messageId, chatId, sender, timestamp, orderIndex, roleName,
                selectedVariantIndex, provider, modelName, inputTokens, outputTokens,
                cachedInputTokens, sentAt, outputDurationMs, waitDurationMs, completedAt,
                displayMode, isFavorite
            )
            SELECT
                messageId, chatId, sender, timestamp, orderIndex, roleName,
                selectedVariantIndex, provider, modelName, inputTokens, outputTokens,
                cachedInputTokens, sentAt, outputDurationMs, waitDurationMs, completedAt,
                displayMode, isFavorite
            FROM messages
            "#,
            sqliteParams![],
        )?;
        transaction.execute("DROP TABLE messages", sqliteParams![])?;
        transaction.execute("ALTER TABLE messages_v23 RENAME TO messages", sqliteParams![])?;
        transaction.execute(
            "CREATE UNIQUE INDEX index_messages_chatId_timestamp ON messages(chatId, timestamp)",
            sqliteParams![],
        )?;
        transaction.execute(
            "CREATE INDEX index_messages_chatId_orderIndex ON messages(chatId, orderIndex)",
            sqliteParams![],
        )?;
        transaction.execute(
            r#"
            CREATE TABLE message_variants_v23 (
                variantId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
                chatId TEXT NOT NULL,
                messageTimestamp INTEGER NOT NULL,
                variantIndex INTEGER NOT NULL,
                roleName TEXT NOT NULL DEFAULT '',
                provider TEXT NOT NULL DEFAULT '',
                modelName TEXT NOT NULL DEFAULT '',
                inputTokens INTEGER NOT NULL DEFAULT 0,
                outputTokens INTEGER NOT NULL DEFAULT 0,
                cachedInputTokens INTEGER NOT NULL DEFAULT 0,
                sentAt INTEGER NOT NULL DEFAULT 0,
                outputDurationMs INTEGER NOT NULL DEFAULT 0,
                waitDurationMs INTEGER NOT NULL DEFAULT 0,
                completedAt INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY(chatId) REFERENCES chats(id) ON DELETE CASCADE
            )
            "#,
            sqliteParams![],
        )?;
        transaction.execute(
            r#"
            INSERT INTO message_variants_v23 (
                variantId, chatId, messageTimestamp, variantIndex, roleName, provider,
                modelName, inputTokens, outputTokens, cachedInputTokens, sentAt,
                outputDurationMs, waitDurationMs, completedAt
            )
            SELECT
                variantId, chatId, messageTimestamp, variantIndex, roleName, provider,
                modelName, inputTokens, outputTokens, cachedInputTokens, sentAt,
                outputDurationMs, waitDurationMs, completedAt
            FROM message_variants
            "#,
            sqliteParams![],
        )?;
        transaction.execute("DROP TABLE message_variants", sqliteParams![])?;
        transaction.execute(
            "ALTER TABLE message_variants_v23 RENAME TO message_variants",
            sqliteParams![],
        )?;
        transaction.execute(
            "CREATE INDEX index_message_variants_chatId_messageTimestamp ON message_variants(chatId, messageTimestamp)",
            sqliteParams![],
        )?;
        transaction.execute(
            "CREATE UNIQUE INDEX index_message_variants_chatId_messageTimestamp_variantIndex ON message_variants(chatId, messageTimestamp, variantIndex)",
            sqliteParams![],
        )?;
        transaction.execute(
            r#"
            CREATE TABLE message_parts (
                chatId TEXT NOT NULL,
                messageTimestamp INTEGER NOT NULL,
                variantIndex INTEGER NOT NULL,
                partId TEXT NOT NULL,
                sequence INTEGER NOT NULL,
                kind TEXT NOT NULL,
                content TEXT NOT NULL,
                toolCallId TEXT,
                toolName TEXT,
                attributesJson TEXT NOT NULL,
                PRIMARY KEY(chatId, messageTimestamp, variantIndex, partId),
                UNIQUE(chatId, messageTimestamp, variantIndex, sequence),
                FOREIGN KEY(chatId) REFERENCES chats(id) ON DELETE CASCADE
            )
            "#,
            sqliteParams![],
        )?;
        transaction.execute(
            "CREATE INDEX index_message_parts_chatId_messageTimestamp ON message_parts(chatId, messageTimestamp, variantIndex, sequence)",
            sqliteParams![],
        )?;
        for part in &legacyParts {
            transaction.execute(
                r#"
                INSERT INTO message_parts (
                    chatId, messageTimestamp, variantIndex, partId, sequence, kind, content,
                    toolCallId, toolName, attributesJson
                )
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
                "#,
                legacyPartParams(part)?,
            )?;
        }
        transaction.execute(
            r#"
            CREATE TABLE sync_sql_message_rows_v23 (
                opId TEXT NOT NULL,
                chatId TEXT NOT NULL,
                sender TEXT NOT NULL,
                timestamp INTEGER NOT NULL,
                orderIndex INTEGER NOT NULL,
                roleName TEXT NOT NULL,
                selectedVariantIndex INTEGER NOT NULL,
                provider TEXT NOT NULL,
                modelName TEXT NOT NULL,
                inputTokens INTEGER NOT NULL,
                outputTokens INTEGER NOT NULL,
                cachedInputTokens INTEGER NOT NULL,
                sentAt INTEGER NOT NULL,
                outputDurationMs INTEGER NOT NULL,
                waitDurationMs INTEGER NOT NULL,
                completedAt INTEGER NOT NULL,
                displayMode TEXT NOT NULL,
                isFavorite INTEGER NOT NULL,
                PRIMARY KEY(opId, chatId, timestamp),
                FOREIGN KEY(opId) REFERENCES sync_sql_operations(opId) ON DELETE CASCADE
            )
            "#,
            sqliteParams![],
        )?;
        transaction.execute(
            r#"
            INSERT INTO sync_sql_message_rows_v23 (
                opId, chatId, sender, timestamp, orderIndex, roleName,
                selectedVariantIndex, provider, modelName, inputTokens, outputTokens,
                cachedInputTokens, sentAt, outputDurationMs, waitDurationMs,
                completedAt, displayMode, isFavorite
            )
            SELECT
                opId, chatId, sender, timestamp, orderIndex, roleName,
                selectedVariantIndex, provider, modelName, inputTokens, outputTokens,
                cachedInputTokens, sentAt, outputDurationMs, waitDurationMs,
                completedAt, displayMode, isFavorite
            FROM sync_sql_message_rows
            "#,
            sqliteParams![],
        )?;
        transaction.execute("DROP TABLE sync_sql_message_rows", sqliteParams![])?;
        transaction.execute(
            "ALTER TABLE sync_sql_message_rows_v23 RENAME TO sync_sql_message_rows",
            sqliteParams![],
        )?;
        transaction.execute(
            r#"
            CREATE TABLE sync_sql_message_variant_rows_v23 (
                opId TEXT NOT NULL,
                chatId TEXT NOT NULL,
                messageTimestamp INTEGER NOT NULL,
                variantIndex INTEGER NOT NULL,
                roleName TEXT NOT NULL,
                provider TEXT NOT NULL,
                modelName TEXT NOT NULL,
                inputTokens INTEGER NOT NULL,
                outputTokens INTEGER NOT NULL,
                cachedInputTokens INTEGER NOT NULL,
                sentAt INTEGER NOT NULL,
                outputDurationMs INTEGER NOT NULL,
                waitDurationMs INTEGER NOT NULL,
                completedAt INTEGER NOT NULL,
                PRIMARY KEY(opId, chatId, messageTimestamp, variantIndex),
                FOREIGN KEY(opId) REFERENCES sync_sql_operations(opId) ON DELETE CASCADE
            )
            "#,
            sqliteParams![],
        )?;
        transaction.execute(
            r#"
            INSERT INTO sync_sql_message_variant_rows_v23 (
                opId, chatId, messageTimestamp, variantIndex, roleName, provider,
                modelName, inputTokens, outputTokens, cachedInputTokens, sentAt,
                outputDurationMs, waitDurationMs, completedAt
            )
            SELECT
                opId, chatId, messageTimestamp, variantIndex, roleName, provider,
                modelName, inputTokens, outputTokens, cachedInputTokens, sentAt,
                outputDurationMs, waitDurationMs, completedAt
            FROM sync_sql_message_variant_rows
            "#,
            sqliteParams![],
        )?;
        transaction.execute("DROP TABLE sync_sql_message_variant_rows", sqliteParams![])?;
        transaction.execute(
            "ALTER TABLE sync_sql_message_variant_rows_v23 RENAME TO sync_sql_message_variant_rows",
            sqliteParams![],
        )?;
        transaction.execute(
            r#"
            CREATE TABLE sync_sql_message_part_rows (
                opId TEXT NOT NULL,
                chatId TEXT NOT NULL,
                messageTimestamp INTEGER NOT NULL,
                variantIndex INTEGER NOT NULL,
                partId TEXT NOT NULL,
                sequence INTEGER NOT NULL,
                kind TEXT NOT NULL,
                content TEXT NOT NULL,
                toolCallId TEXT,
                toolName TEXT,
                attributesJson TEXT NOT NULL,
                PRIMARY KEY(opId, chatId, messageTimestamp, variantIndex, partId),
                UNIQUE(opId, chatId, messageTimestamp, variantIndex, sequence),
                FOREIGN KEY(opId) REFERENCES sync_sql_operations(opId) ON DELETE CASCADE
            )
            "#,
            sqliteParams![],
        )?;
        for legacyPart in &legacySyncParts {
            transaction.execute(
                r#"
                INSERT INTO sync_sql_message_part_rows (
                    opId, chatId, messageTimestamp, variantIndex, partId, sequence, kind,
                    content, toolCallId, toolName, attributesJson
                )
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                "#,
                legacySyncPartParams(legacyPart)?,
            )?;
        }
        transaction.execute(
            "UPDATE sync_sql_operations SET schemaVersion = 2 WHERE domain = 'chat'",
            sqliteParams![],
        )?;
        Ok(())
    }).await?;
    database.store.setUserVersion(23).await
}

#[allow(non_snake_case)]
/// Restores canonical visible message parts for structured revisions written before version 24.
async fn MIGRATION_23_24(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.transaction(|transaction| {
        transaction.execute(
            r#"
            WITH revisions AS (
                SELECT chatId, timestamp AS messageTimestamp, 0 AS variantIndex
                FROM messages
                UNION ALL
                SELECT chatId, messageTimestamp, variantIndex
                FROM message_variants
            )
            INSERT INTO message_parts (
                chatId, messageTimestamp, variantIndex, partId, sequence, kind, content,
                toolCallId, toolName, attributesJson
            )
            SELECT
                revisions.chatId, revisions.messageTimestamp, revisions.variantIndex,
                'part--1', -1, 'markdown', '', NULL, NULL, '{}'
            FROM revisions
            WHERE NOT EXISTS (
                SELECT 1
                FROM message_parts
                WHERE message_parts.chatId = revisions.chatId
                    AND message_parts.messageTimestamp = revisions.messageTimestamp
                    AND message_parts.variantIndex = revisions.variantIndex
                    AND message_parts.kind IN ('markdown', 'status')
            )
            "#,
            sqliteParams![],
        )?;
        Ok(())
    }).await?;
    database.store.setUserVersion(24).await
}

#[allow(non_snake_case)]
/// Adds continuation completion metadata and entity-state sync semantics.
async fn MIGRATION_24_25(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.transaction(|transaction| {
        transaction.execute(
            "ALTER TABLE messages ADD COLUMN completedRouteGeneration INTEGER NOT NULL DEFAULT 0",
            sqliteParams![],
        )?;
        transaction.execute(
            "ALTER TABLE sync_sql_message_rows ADD COLUMN completedRouteGeneration INTEGER NOT NULL DEFAULT 0",
            sqliteParams![],
        )?;
        transaction.execute(
            "ALTER TABLE sync_sql_operations ADD COLUMN semantics TEXT NOT NULL DEFAULT 'transaction'",
            sqliteParams![],
        )?;
        transaction.execute(
            "DROP INDEX index_messages_chatId_timestamp",
            sqliteParams![],
        )?;
        transaction.execute(
            "CREATE UNIQUE INDEX index_messages_chatId_timestamp ON messages(chatId, timestamp)",
            sqliteParams![],
        )?;
        transaction.execute(
            "UPDATE sync_sql_operations SET semantics = 'entity_state' WHERE operation = 'upsert'",
            sqliteParams![],
        )?;
        transaction.execute(
            "UPDATE sync_sql_operations SET schemaVersion = 5 WHERE domain = 'chat'",
            sqliteParams![],
        )?;
        Ok(())
    }).await?;
    database.store.setUserVersion(25).await
}

/// Renames response continuation metadata to remove route semantics from chat persistence.
#[allow(non_snake_case)]
async fn MIGRATION_25_26(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.transaction(|transaction| {
        transaction.execute(
            "ALTER TABLE messages RENAME COLUMN completedRouteGeneration TO completedExecutionGeneration",
            sqliteParams![],
        )?;
        transaction.execute(
            "ALTER TABLE sync_sql_message_rows RENAME COLUMN completedRouteGeneration TO completedExecutionGeneration",
            sqliteParams![],
        )?;
        Ok(())
    }).await?;
    database.store.setUserVersion(26).await
}

/// Stores a parsed legacy sync part together with the operation that owns it.
struct LegacySyncPart {
    opId: String,
    part: MessagePartEntity,
}

/// Reads and parses all raw sync snapshot content before version 23 removes it.
async fn loadLegacySyncMessageParts(
    database: &AppDatabase,
) -> Result<Vec<LegacySyncPart>, SqliteStoreError> {
    let mut parts = Vec::new();
    for row in database.store.queryRows(
        "SELECT opId, chatId, sender, timestamp, content FROM sync_sql_message_rows ORDER BY opId, chatId, timestamp",
        sqliteParams![],
    ).await? {
        let opId: String = row.get("opId")?;
        let chatId: String = row.get("chatId")?;
        let sender: String = row.get("sender")?;
        let timestamp: i64 = row.get("timestamp")?;
        let content: String = row.get("content")?;
        parts.extend(
            parseLegacyMessageParts(chatId, sender, timestamp, 0, content)?
                .into_iter()
                .map(|part| LegacySyncPart {
                    opId: opId.clone(),
                    part,
                }),
        );
    }
    for row in database.store.queryRows(
        r#"
        SELECT variants.opId, variants.chatId, messages.sender, variants.messageTimestamp,
            variants.variantIndex, variants.content
        FROM sync_sql_message_variant_rows AS variants
        INNER JOIN sync_sql_message_rows AS messages
            ON messages.opId = variants.opId
            AND messages.chatId = variants.chatId
            AND messages.timestamp = variants.messageTimestamp
        ORDER BY variants.opId, variants.chatId, variants.messageTimestamp, variants.variantIndex
        "#,
        sqliteParams![],
    ).await? {
        let opId: String = row.get("opId")?;
        let chatId: String = row.get("chatId")?;
        let sender: String = row.get("sender")?;
        let timestamp: i64 = row.get("messageTimestamp")?;
        let variantIndex: i32 = row.get("variantIndex")?;
        let content: String = row.get("content")?;
        parts.extend(
            parseLegacyMessageParts(chatId, sender, timestamp, variantIndex, content)?
                .into_iter()
                .map(|part| LegacySyncPart {
                    opId: opId.clone(),
                    part,
                }),
        );
    }
    Ok(parts)
}

/// Reads and parses every raw content column before schema version 23 removes it.
async fn loadLegacyMessageParts(
    database: &AppDatabase,
) -> Result<Vec<MessagePartEntity>, SqliteStoreError> {
    let mut rows = Vec::new();
    for row in database.store.queryRows(
        "SELECT chatId, sender, timestamp, content FROM messages ORDER BY chatId, timestamp",
        sqliteParams![],
    ).await? {
        let chatId: String = row.get("chatId")?;
        let sender: String = row.get("sender")?;
        let timestamp: i64 = row.get("timestamp")?;
        let content: String = row.get("content")?;
        rows.extend(parseLegacyMessageParts(
            chatId, sender, timestamp, 0, content,
        )?);
    }
    for row in database.store.queryRows(
        r#"
        SELECT variants.chatId, messages.sender, variants.messageTimestamp, variants.variantIndex,
            variants.content
        FROM message_variants AS variants
        INNER JOIN messages
            ON messages.chatId = variants.chatId
            AND messages.timestamp = variants.messageTimestamp
        ORDER BY variants.chatId, variants.messageTimestamp, variants.variantIndex
        "#,
        sqliteParams![],
    ).await? {
        let chatId: String = row.get("chatId")?;
        let sender: String = row.get("sender")?;
        let timestamp: i64 = row.get("messageTimestamp")?;
        let variantIndex: i32 = row.get("variantIndex")?;
        let content: String = row.get("content")?;
        rows.extend(parseLegacyMessageParts(
            chatId,
            sender,
            timestamp,
            variantIndex,
            content,
        )?);
    }
    Ok(rows)
}

/// Converts one legacy stored message string into canonical structured part rows.
fn parseLegacyMessageParts(
    chatId: String,
    sender: String,
    messageTimestamp: i64,
    variantIndex: i32,
    content: String,
) -> Result<Vec<MessagePartEntity>, SqliteStoreError> {
    let parts = match sender.as_str() {
        "ai" => MessagePartCodec::parseLegacyAssistantMarkupForImport(&content),
        "user" | "summary" => vec![MessagePart::markdown("part-0".to_string(), 0, content)],
        unsupported => {
            return Err(SqliteStoreError::Message(format!(
                "cannot migrate message parts for sender: {unsupported}"
            )))
        }
    };
    Ok(parts
        .into_iter()
        .map(|part| {
            MessagePartEntity::fromMessagePart(chatId.clone(), messageTimestamp, variantIndex, part)
        })
        .collect())
}

/// Converts a legacy migration part row into its SQLite insertion values.
fn legacyPartParams(
    part: &MessagePartEntity,
) -> Result<Vec<operit_host_api::SqliteValue>, SqliteStoreError> {
    let attributesJson = serde_json::to_string(&part.attributes).map_err(|error| {
        SqliteStoreError::Message(format!("message-part attributes cannot serialize: {error}"))
    })?;
    Ok(sqliteParams![
        part.chatId,
        part.messageTimestamp,
        part.variantIndex,
        part.partId,
        part.sequence,
        legacyPartKindLabel(&part.kind),
        part.content,
        part.toolCallId,
        part.toolName,
        attributesJson,
    ])
}

/// Converts a legacy sync part row into its SQLite insertion values.
fn legacySyncPartParams(
    legacyPart: &LegacySyncPart,
) -> Result<Vec<operit_host_api::SqliteValue>, SqliteStoreError> {
    let attributesJson = serde_json::to_string(&legacyPart.part.attributes).map_err(|error| {
        SqliteStoreError::Message(format!("message-part attributes cannot serialize: {error}"))
    })?;
    Ok(sqliteParams![
        legacyPart.opId,
        legacyPart.part.chatId,
        legacyPart.part.messageTimestamp,
        legacyPart.part.variantIndex,
        legacyPart.part.partId,
        legacyPart.part.sequence,
        legacyPartKindLabel(&legacyPart.part.kind),
        legacyPart.part.content,
        legacyPart.part.toolCallId,
        legacyPart.part.toolName,
        attributesJson,
    ])
}

/// Converts a canonical message-part kind into its SQLite schema label.
fn legacyPartKindLabel(kind: &operit_model::MessagePart::MessagePartKind) -> &'static str {
    match kind {
        operit_model::MessagePart::MessagePartKind::Markdown => "markdown",
        operit_model::MessagePart::MessagePartKind::Thinking => "thinking",
        operit_model::MessagePart::MessagePartKind::ToolCall => "tool_call",
        operit_model::MessagePart::MessagePartKind::ToolResult => "tool_result",
        operit_model::MessagePart::MessagePartKind::Status => "status",
    }
}

#[allow(non_snake_case)]
async fn addColumnIfMissing(
    store: &SqliteStore,
    tableName: &str,
    columnName: &str,
    alterSql: &str,
) -> Result<(), SqliteStoreError> {
    let pragma = format!("PRAGMA table_info(\"{}\")", tableName.replace('"', "\"\""));
    let hasColumn = store
        .queryRows(&pragma, Vec::new()).await?
        .into_iter()
        .any(|row| {
            let name: Result<String, SqliteStoreError> = row.get("name");
            name.map(|name| name == columnName).unwrap_or(false)
        });
    if !hasColumn {
        store.execute(alterSql, Vec::new()).await?;
    }
    Ok(())
}

/// Creates all application database tables for a fresh store.
pub async fn createAllTables(store: &SqliteStore) -> Result<(), SqliteStoreError> {
    createVersion34Tables(store).await?;
    store.transaction(createMessagePartSets).await
}

/// Build the staging schema used before converting version 33 structured parts.
async fn createVersion34Tables(store: &SqliteStore) -> Result<(), SqliteStoreError> {
    store.executeBatch(
        r#"
        CREATE TABLE chats (
            id TEXT PRIMARY KEY NOT NULL,
            title TEXT NOT NULL,
            createdAt INTEGER NOT NULL,
            updatedAt INTEGER NOT NULL,
            inputTokens INTEGER NOT NULL DEFAULT 0,
            outputTokens INTEGER NOT NULL DEFAULT 0,
            currentWindowSize INTEGER NOT NULL DEFAULT 0,
            "group" TEXT,
            displayOrder INTEGER NOT NULL DEFAULT 0,
            workspaceId TEXT,
            workspaceEnv TEXT,
            parentChatId TEXT,
            locked INTEGER NOT NULL DEFAULT 0,
            pinned INTEGER NOT NULL DEFAULT 0,
            pluginExtensions TEXT NOT NULL DEFAULT '{}'
        );

        CREATE TABLE messages (
            messageId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
            chatId TEXT NOT NULL,
            sender TEXT NOT NULL,
            timestamp INTEGER NOT NULL,
            orderIndex INTEGER NOT NULL,
            roleName TEXT NOT NULL DEFAULT '',
            selectedVariantIndex INTEGER NOT NULL DEFAULT 0,
            provider TEXT NOT NULL DEFAULT '',
            modelName TEXT NOT NULL DEFAULT '',
            inputTokens INTEGER NOT NULL DEFAULT 0,
            outputTokens INTEGER NOT NULL DEFAULT 0,
            cachedInputTokens INTEGER NOT NULL DEFAULT 0,
            sentAt INTEGER NOT NULL DEFAULT 0,
            outputDurationMs INTEGER NOT NULL DEFAULT 0,
            waitDurationMs INTEGER NOT NULL DEFAULT 0,
            completedAt INTEGER NOT NULL DEFAULT 0,
            completedExecutionGeneration INTEGER NOT NULL DEFAULT 0,
            displayMode TEXT NOT NULL DEFAULT 'NORMAL',
            isFavorite INTEGER NOT NULL DEFAULT 0,
            pluginExtensions TEXT NOT NULL DEFAULT '{}',
            FOREIGN KEY(chatId) REFERENCES chats(id) ON DELETE CASCADE
        );

        CREATE TABLE message_variants (
            variantId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
            chatId TEXT NOT NULL,
            messageTimestamp INTEGER NOT NULL,
            variantIndex INTEGER NOT NULL,
            roleName TEXT NOT NULL DEFAULT '',
            provider TEXT NOT NULL DEFAULT '',
            modelName TEXT NOT NULL DEFAULT '',
            inputTokens INTEGER NOT NULL DEFAULT 0,
            outputTokens INTEGER NOT NULL DEFAULT 0,
            cachedInputTokens INTEGER NOT NULL DEFAULT 0,
            sentAt INTEGER NOT NULL DEFAULT 0,
            outputDurationMs INTEGER NOT NULL DEFAULT 0,
            waitDurationMs INTEGER NOT NULL DEFAULT 0,
            completedAt INTEGER NOT NULL DEFAULT 0,
            pluginExtensions TEXT NOT NULL DEFAULT '{}',
            FOREIGN KEY(chatId) REFERENCES chats(id) ON DELETE CASCADE
        );

        CREATE UNIQUE INDEX IF NOT EXISTS index_messages_chatId_timestamp
            ON messages(chatId, timestamp);
        CREATE INDEX IF NOT EXISTS index_messages_chatId_orderIndex
            ON messages(chatId, orderIndex);
        CREATE INDEX IF NOT EXISTS index_message_variants_chatId_messageTimestamp
            ON message_variants(chatId, messageTimestamp);
        CREATE UNIQUE INDEX IF NOT EXISTS index_message_variants_chatId_messageTimestamp_variantIndex
            ON message_variants(chatId, messageTimestamp, variantIndex);

        CREATE TABLE message_parts (
            chatId TEXT NOT NULL,
            messageTimestamp INTEGER NOT NULL,
            variantIndex INTEGER NOT NULL,
            partId TEXT NOT NULL,
            sequence INTEGER NOT NULL,
            kind TEXT NOT NULL,
            content TEXT NOT NULL,
            toolCallId TEXT,
            toolName TEXT,
            attributesJson TEXT NOT NULL,
            argumentsJson TEXT,
            providerDataJson TEXT NOT NULL DEFAULT '{}',
            incomplete INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(chatId, messageTimestamp, variantIndex, partId),
            UNIQUE(chatId, messageTimestamp, variantIndex, sequence),
            FOREIGN KEY(chatId) REFERENCES chats(id) ON DELETE CASCADE
        );
        "#,
    ).await?;
    createUsageRequestRecordsTable(store).await?;
    createTokenStatisticsTables(store).await?;
    createUsageResetTable(store).await?;
    createSyncTables(store).await
}

#[allow(non_snake_case)]
async fn createUsageRequestRecordsTable(store: &SqliteStore) -> Result<(), SqliteStoreError> {
    store.executeBatch(
        r#"
        CREATE TABLE IF NOT EXISTS usage_request_records (
            id TEXT PRIMARY KEY NOT NULL,
            createdAtMs INTEGER NOT NULL,
            providerModel TEXT NOT NULL,
            provider TEXT NOT NULL,
            modelName TEXT NOT NULL,
            functionType TEXT NOT NULL,
            source TEXT NOT NULL,
            chatId TEXT,
            inputTokens INTEGER NOT NULL,
            outputTokens INTEGER NOT NULL,
            cachedInputTokens INTEGER NOT NULL,
            reportedUsage TEXT,
            cacheWriteTokens INTEGER NOT NULL DEFAULT 0,
            reasoningTokens INTEGER NOT NULL DEFAULT 0,
            waitDurationMs INTEGER NOT NULL DEFAULT 0,
            outputDurationMs INTEGER NOT NULL DEFAULT 0,
            totalDurationMs INTEGER NOT NULL DEFAULT 0,
            status TEXT NOT NULL DEFAULT 'COMPLETED',
            originNodeId TEXT NOT NULL DEFAULT '',
            providerId TEXT NOT NULL DEFAULT '',
            keyId TEXT NOT NULL DEFAULT '',
            keyFingerprint TEXT NOT NULL DEFAULT '',
            estimatedCost REAL NOT NULL DEFAULT 0.0,
            currency TEXT NOT NULL DEFAULT '',
            stream INTEGER NOT NULL DEFAULT 0
        );
        CREATE INDEX IF NOT EXISTS index_usage_request_records_createdAtMs
            ON usage_request_records(createdAtMs);
        CREATE INDEX IF NOT EXISTS index_usage_request_records_providerModel
            ON usage_request_records(providerModel);
        CREATE INDEX IF NOT EXISTS index_usage_request_records_provider
            ON usage_request_records(provider);
        CREATE INDEX IF NOT EXISTS index_usage_request_records_modelName
            ON usage_request_records(modelName);
        CREATE INDEX IF NOT EXISTS index_usage_request_records_functionType
            ON usage_request_records(functionType);
        CREATE INDEX IF NOT EXISTS index_usage_request_records_source
            ON usage_request_records(source);
        CREATE INDEX IF NOT EXISTS index_usage_request_records_chatId
            ON usage_request_records(chatId);
        CREATE INDEX IF NOT EXISTS index_usage_request_records_originNodeId ON usage_request_records(originNodeId);
        CREATE INDEX IF NOT EXISTS index_usage_request_records_providerId ON usage_request_records(providerId);
        "#,
    ).await
}

#[allow(non_snake_case)]
/// Creates the OP1-compatible token ledger and current pricing-settings tables.
async fn createTokenStatisticsTables(store: &SqliteStore) -> Result<(), SqliteStoreError> {
    store.executeBatch(
        r#"
        CREATE TABLE IF NOT EXISTS token_usage_records (
            id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
            importKey TEXT,
            occurredAtMs INTEGER,
            configId TEXT NOT NULL,
            provider TEXT NOT NULL,
            model TEXT NOT NULL,
            requestCount INTEGER NOT NULL DEFAULT 1,
            uncachedInputTokens INTEGER,
            cachedInputTokens INTEGER,
            cacheWriteTokens INTEGER,
            totalInputTokens INTEGER,
            outputTokens INTEGER
        );
        CREATE UNIQUE INDEX IF NOT EXISTS index_token_usage_records_importKey
            ON token_usage_records(importKey);
        CREATE INDEX IF NOT EXISTS index_token_usage_records_occurredAtMs
            ON token_usage_records(occurredAtMs);
        CREATE INDEX IF NOT EXISTS index_token_usage_records_provider_model_configId_occurredAtMs
            ON token_usage_records(provider, model, configId, occurredAtMs);
        CREATE TABLE IF NOT EXISTS token_stats_models (
            configId TEXT NOT NULL,
            provider TEXT NOT NULL,
            model TEXT NOT NULL,
            billingMode TEXT,
            currency TEXT,
            inputPricePerMillion REAL,
            cachedInputPricePerMillion REAL,
            cacheWritePricePerMillion REAL,
            outputPricePerMillion REAL,
            pricePerRequest REAL,
            PRIMARY KEY(configId, provider, model)
        );
        "#,
    ).await
}

#[allow(non_snake_case)]
/// Migrates legacy request rows into the OP1-compatible token ledger.
async fn MIGRATION_26_27(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    createTokenStatisticsTables(&database.store).await?;
    database.store.executeBatch(
        r#"
        INSERT INTO token_usage_records (
            importKey, occurredAtMs, configId, provider, model, requestCount,
            uncachedInputTokens, cachedInputTokens, totalInputTokens, outputTokens
        )
        SELECT
            'op2-request:' || id, createdAtMs, '', provider, modelName, 1,
            MAX(inputTokens - cachedInputTokens, 0), cachedInputTokens,
            inputTokens, outputTokens
        FROM usage_request_records
        WHERE TRIM(provider) <> '' AND TRIM(modelName) <> '';
        PRAGMA user_version = 27;
        "#,
    ).await
}

/// Creates tables used by SQL sync clocks, operations, rows, and deletions.
pub async fn createSyncTables(store: &SqliteStore) -> Result<(), SqliteStoreError> {
    store.executeBatch(
        r#"
        CREATE TABLE IF NOT EXISTS sync_sql_clocks (
            originDeviceId TEXT PRIMARY KEY NOT NULL,
            sequence INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS sync_sql_operations (
            opId TEXT PRIMARY KEY NOT NULL,
            originDeviceId TEXT NOT NULL,
            sequence INTEGER NOT NULL,
            domain TEXT NOT NULL,
            entityType TEXT NOT NULL,
            entityId TEXT NOT NULL,
            operation TEXT NOT NULL,
            semantics TEXT NOT NULL,
            createdAt INTEGER NOT NULL,
            schemaVersion INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS index_sync_sql_operations_origin_sequence
            ON sync_sql_operations(originDeviceId, sequence);
        CREATE INDEX IF NOT EXISTS index_sync_sql_operations_createdAt
            ON sync_sql_operations(createdAt);

        CREATE TABLE IF NOT EXISTS sync_sql_chat_rows (
            opId TEXT NOT NULL,
            id TEXT NOT NULL,
            title TEXT NOT NULL,
            createdAt INTEGER NOT NULL,
            updatedAt INTEGER NOT NULL,
            inputTokens INTEGER NOT NULL,
            outputTokens INTEGER NOT NULL,
            currentWindowSize INTEGER NOT NULL,
            "group" TEXT,
            displayOrder INTEGER NOT NULL,
            workspaceId TEXT,
            workspaceEnv TEXT,
            parentChatId TEXT,
            locked INTEGER NOT NULL,
            pinned INTEGER NOT NULL,
            pluginExtensions TEXT NOT NULL DEFAULT '{}',
            PRIMARY KEY(opId, id),
            FOREIGN KEY(opId) REFERENCES sync_sql_operations(opId) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS sync_sql_message_rows (
            opId TEXT NOT NULL,
            chatId TEXT NOT NULL,
            sender TEXT NOT NULL,
            timestamp INTEGER NOT NULL,
            orderIndex INTEGER NOT NULL,
            roleName TEXT NOT NULL,
            selectedVariantIndex INTEGER NOT NULL,
            provider TEXT NOT NULL,
            modelName TEXT NOT NULL,
            inputTokens INTEGER NOT NULL,
            outputTokens INTEGER NOT NULL,
            cachedInputTokens INTEGER NOT NULL,
            sentAt INTEGER NOT NULL,
            outputDurationMs INTEGER NOT NULL,
            waitDurationMs INTEGER NOT NULL,
            completedAt INTEGER NOT NULL,
            completedExecutionGeneration INTEGER NOT NULL,
            displayMode TEXT NOT NULL,
            isFavorite INTEGER NOT NULL,
            pluginExtensions TEXT NOT NULL DEFAULT '{}',
            PRIMARY KEY(opId, chatId, timestamp),
            FOREIGN KEY(opId) REFERENCES sync_sql_operations(opId) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS sync_sql_message_variant_rows (
            opId TEXT NOT NULL,
            chatId TEXT NOT NULL,
            messageTimestamp INTEGER NOT NULL,
            variantIndex INTEGER NOT NULL,
            roleName TEXT NOT NULL,
            provider TEXT NOT NULL,
            modelName TEXT NOT NULL,
            inputTokens INTEGER NOT NULL,
            outputTokens INTEGER NOT NULL,
            cachedInputTokens INTEGER NOT NULL,
            sentAt INTEGER NOT NULL,
            outputDurationMs INTEGER NOT NULL,
            waitDurationMs INTEGER NOT NULL,
            completedAt INTEGER NOT NULL,
            pluginExtensions TEXT NOT NULL DEFAULT '{}',
            PRIMARY KEY(opId, chatId, messageTimestamp, variantIndex),
            FOREIGN KEY(opId) REFERENCES sync_sql_operations(opId) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS sync_sql_message_part_rows (
            opId TEXT NOT NULL,
            chatId TEXT NOT NULL,
            messageTimestamp INTEGER NOT NULL,
            variantIndex INTEGER NOT NULL,
            partId TEXT NOT NULL,
            sequence INTEGER NOT NULL,
            kind TEXT NOT NULL,
            content TEXT NOT NULL,
            toolCallId TEXT,
            toolName TEXT,
            attributesJson TEXT NOT NULL,
            argumentsJson TEXT,
            providerDataJson TEXT NOT NULL DEFAULT '{}',
            incomplete INTEGER NOT NULL DEFAULT 0,
            PRIMARY KEY(opId, chatId, messageTimestamp, variantIndex, partId),
            UNIQUE(opId, chatId, messageTimestamp, variantIndex, sequence),
            FOREIGN KEY(opId) REFERENCES sync_sql_operations(opId) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS sync_sql_deletions (
            opId TEXT NOT NULL,
            ordinal INTEGER NOT NULL,
            tableName TEXT NOT NULL,
            chatId TEXT NOT NULL,
            messageTimestamp INTEGER,
            variantIndex INTEGER,
            PRIMARY KEY(opId, ordinal),
            FOREIGN KEY(opId) REFERENCES sync_sql_operations(opId) ON DELETE CASCADE
        );
        CREATE INDEX IF NOT EXISTS index_sync_sql_deletions_chat_lifecycle
            ON sync_sql_deletions(tableName, chatId);
        "#,
    ).await
}

/// Stages legacy role bindings before removing their columns for the centralized plugin migration.
/// Native "group" values in chats and historical sync rows survive 27 -> 28.
async fn MIGRATION_27_28(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.transaction(|transaction| {
        for statement in migration27To28Statements() {
            transaction.execute(statement, Vec::new())?;
        }
        Ok(())
    }).await
}

/// Returns the physical record-schema upgrade with the version update strictly last.
fn migration27To28Statements() -> &'static [&'static str] {
    &[
        "ALTER TABLE chats ADD COLUMN pluginExtensions TEXT NOT NULL DEFAULT '{}'",
        "ALTER TABLE sync_sql_chat_rows ADD COLUMN pluginExtensions TEXT NOT NULL DEFAULT '{}'",
        "UPDATE chats SET pluginExtensions=json_object('com.operit.character_cards.migration',json_object('characterCardName',characterCardName,'characterGroupId',characterGroupId))",
        "UPDATE sync_sql_chat_rows SET pluginExtensions=json_object('com.operit.character_cards.migration',json_object('characterCardName',characterCardName,'characterGroupId',characterGroupId))",
        "ALTER TABLE chats DROP COLUMN characterCardName",
        "ALTER TABLE chats DROP COLUMN characterGroupId",
        "ALTER TABLE sync_sql_chat_rows DROP COLUMN characterCardName",
        "ALTER TABLE sync_sql_chat_rows DROP COLUMN characterGroupId",
        "ALTER TABLE messages ADD COLUMN pluginExtensions TEXT NOT NULL DEFAULT '{}'",
        "ALTER TABLE message_variants ADD COLUMN pluginExtensions TEXT NOT NULL DEFAULT '{}'",
        "ALTER TABLE sync_sql_message_rows ADD COLUMN pluginExtensions TEXT NOT NULL DEFAULT '{}'",
        "ALTER TABLE sync_sql_message_variant_rows ADD COLUMN pluginExtensions TEXT NOT NULL DEFAULT '{}'",
        "UPDATE sync_sql_operations SET schemaVersion = 7 WHERE domain = 'chat' AND schemaVersion = 6",
        "PRAGMA user_version = 28",
    ]
}

/// Enforces terminal chat lifecycles from existing deletion facts without rewriting source operations.
async fn MIGRATION_28_29(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.transaction(|transaction| {
        transaction.execute("CREATE INDEX IF NOT EXISTS index_sync_sql_deletions_chat_lifecycle\n            ON sync_sql_deletions(tableName, chatId)", Vec::new())?;
        transaction.execute("DELETE FROM chats WHERE id IN (SELECT chatId FROM sync_sql_deletions WHERE tableName='chats')", Vec::new())?;
        transaction.execute("PRAGMA user_version = 29", Vec::new())?;
        Ok(())
    }).await
}

/// Some version-29 databases omitted the optional sidebar
/// group on both live and synchronized chat rows. Restore the nullable columns
/// without overwriting group values in databases that already have them.
async fn MIGRATION_29_30(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.transaction(|transaction| {
        for table in ["chats", "sync_sql_chat_rows"] {
            let rows = transaction.queryRows(&format!("PRAGMA table_info(\"{table}\")"), Vec::new())?;
            let mut has_group = false;
            for row in rows {
                if row.get::<_, String>("name")? == "group" { has_group = true; break; }
            }
            if !has_group {
                transaction.execute(&format!("ALTER TABLE \"{table}\" ADD COLUMN \"group\" TEXT"), Vec::new())?;
            }
        }
        transaction.execute("PRAGMA user_version = 30", Vec::new())?;
        Ok(())
    }).await
}

#[allow(non_snake_case)]
/// Upgrades schema version 30 to 31.
async fn MIGRATION_30_31(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.transaction(|transaction| {
        let rows = transaction.queryRows("PRAGMA table_info(\"usage_request_records\")", Vec::new())?;
        let existing: std::collections::HashSet<String> = rows
            .into_iter()
            .map(|row| row.get::<_, String>("name"))
            .collect::<Result<_, _>>()?;
        for (column, ddl) in [
            ("cacheWriteTokens", "ALTER TABLE usage_request_records ADD COLUMN cacheWriteTokens INTEGER NOT NULL DEFAULT 0"),
            ("reasoningTokens", "ALTER TABLE usage_request_records ADD COLUMN reasoningTokens INTEGER NOT NULL DEFAULT 0"),
            ("waitDurationMs", "ALTER TABLE usage_request_records ADD COLUMN waitDurationMs INTEGER NOT NULL DEFAULT 0"),
            ("outputDurationMs", "ALTER TABLE usage_request_records ADD COLUMN outputDurationMs INTEGER NOT NULL DEFAULT 0"),
            ("totalDurationMs", "ALTER TABLE usage_request_records ADD COLUMN totalDurationMs INTEGER NOT NULL DEFAULT 0"),
            ("status", "ALTER TABLE usage_request_records ADD COLUMN status TEXT NOT NULL DEFAULT 'COMPLETED'"),
            ("originNodeId", "ALTER TABLE usage_request_records ADD COLUMN originNodeId TEXT NOT NULL DEFAULT ''"),
            ("providerId", "ALTER TABLE usage_request_records ADD COLUMN providerId TEXT NOT NULL DEFAULT ''"),
            ("keyId", "ALTER TABLE usage_request_records ADD COLUMN keyId TEXT NOT NULL DEFAULT ''"),
            ("keyFingerprint", "ALTER TABLE usage_request_records ADD COLUMN keyFingerprint TEXT NOT NULL DEFAULT ''"),
            ("estimatedCost", "ALTER TABLE usage_request_records ADD COLUMN estimatedCost REAL NOT NULL DEFAULT 0.0"),
            ("currency", "ALTER TABLE usage_request_records ADD COLUMN currency TEXT NOT NULL DEFAULT ''"),
            ("stream", "ALTER TABLE usage_request_records ADD COLUMN stream INTEGER NOT NULL DEFAULT 0"),
        ] {
            if !existing.contains(column) {
                transaction.execute(ddl, Vec::new())?;
            }
        }
        transaction.execute(
            "CREATE INDEX IF NOT EXISTS index_usage_request_records_originNodeId ON usage_request_records(originNodeId)",
            Vec::new(),
        )?;
        transaction.execute(
            "CREATE INDEX IF NOT EXISTS index_usage_request_records_providerId ON usage_request_records(providerId)",
            Vec::new(),
        )?;
        transaction.execute("PRAGMA user_version = 31", Vec::new())?;
        Ok(())
    }).await
}

#[cfg(test)]
#[path = "AppDatabaseMigrationTests.rs"]
mod migration_tests;

/// Persists the Space-wide deletion boundary so late records cannot resurrect cleared usage.
async fn createUsageResetTable(store: &SqliteStore) -> Result<(), SqliteStoreError> {
    store.executeBatch("CREATE TABLE IF NOT EXISTS usage_reset_watermark (id INTEGER PRIMARY KEY CHECK(id = 1), beforeMs INTEGER NOT NULL)").await
}

/// Adds a durable reset boundary without rewriting existing telemetry.
async fn MIGRATION_31_32(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    database.store.transaction(|transaction| {
        transaction.execute("CREATE TABLE IF NOT EXISTS usage_reset_watermark (id INTEGER PRIMARY KEY CHECK(id = 1), beforeMs INTEGER NOT NULL)", sqliteParams![])?;
        transaction.execute("PRAGMA user_version = 32", sqliteParams![])?;
        Ok(())
    }).await
}

/// Preserves legacy telemetry without claiming its estimated counters were server reports.
async fn MIGRATION_32_33(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    addColumnIfMissing(database.store(), "usage_request_records", "reportedUsage",
        "ALTER TABLE usage_request_records ADD COLUMN reportedUsage TEXT").await?;
    database.store.transaction(|transaction| {
        transaction.execute("PRAGMA user_version = 33", sqliteParams![])?;
        Ok(())
    }).await
}

/// Compact before copying bodies so retired history never needs format conversion.
async fn rebuildChatDatabase(stage: SqliteStore) -> Result<bool, SqliteStoreError> {
    use crate::sync::SqlChatSyncStore::{compactHistoricalDeletions, prepareChatSchema};
    createVersion34Tables(&stage).await?;
    prepareChatSchema(&stage).await?;
    // Preserve unknown tables, columns, custom indexes and triggers via in-place migration.
    if stage.queryOne("SELECT type,name FROM previous.sqlite_master
        EXCEPT SELECT type,name FROM main.sqlite_master LIMIT 1", vec![]).await?.is_some() {
        return Ok(false);
    }
    // Start from empty v33 tables so both paths use exactly the same format step.
    for table in ["message_parts", "sync_sql_message_part_rows"] {
        for column in ["argumentsJson", "providerDataJson", "incomplete"] {
            stage.execute(&format!("ALTER TABLE {table} DROP COLUMN {column}"), vec![]).await?;
        }
    }
    stage.transaction(|tx| {
        let mut copies = Vec::new();
        let mut history = Vec::new();
        // Only interpolate names from the locally created schema. Older installs
        // may have the same columns in a different physical order.
        for row in tx.queryRows("SELECT name FROM main.sqlite_master WHERE type='table' ORDER BY rowid", vec![])? {
            let table: String = row.get(0)?;
            let columns = |rows: Vec<crate::SqliteStore::SqliteRow>| rows.iter()
                .map(|row| row.get::<_, String>("name")).collect::<Result<std::collections::BTreeSet<_>, _>>();
            let target = columns(tx.queryRows(&format!("PRAGMA main.table_info({table})"), vec![])?)?;
            if target != columns(tx.queryRows(&format!("PRAGMA previous.table_xinfo({table})"), vec![])?)? {
                return Ok(false);
            }
            if table == "sqlite_sequence" { continue; }
            let fields = target.iter().map(|name| format!("\"{name}\"")).collect::<Vec<_>>().join(",");
            let insert = format!("INSERT INTO main.{table} ({fields})");
            if matches!(table.as_str(), "sync_sql_message_part_rows" | "sync_sql_message_rows" | "sync_sql_message_variant_rows") {
                // Drive the indexed lookup from surviving headers, never scan discarded bodies.
                let values = target.iter().map(|name| format!("p.\"{name}\"")).collect::<Vec<_>>().join(",");
                history.push(format!("{insert} SELECT {values} FROM main.sync_sql_operations o
                    CROSS JOIN previous.{table} p ON p.opId=o.opId"));
            } else {
                copies.push(format!("{insert} SELECT {fields} FROM previous.{table}"));
            }
        }
        for sql in copies { tx.execute(&sql, vec![])?; }
        tx.execute("DELETE FROM main.sqlite_sequence", vec![])?;
        tx.execute("INSERT INTO main.sqlite_sequence SELECT * FROM previous.sqlite_sequence", vec![])?;
        compactHistoricalDeletions(tx)?;
        for sql in history { tx.execute(&sql, vec![])?; }
        upgradeStructuredParts(tx)?;
        Ok(true)
    }).await
}

/// Adds typed arguments, opaque protocol metadata and part lifecycle to local and sync rows.
#[allow(non_snake_case)]
async fn MIGRATION_33_34(database: &AppDatabase) -> Result<(), SqliteStoreError> {
    if database.store.rebuild(rebuildChatDatabase).await? { return Ok(()); }
    // Hosts without atomic replacement and databases with extra schema migrate in place.
    database.store.transaction(|tx| {
        crate::sync::SqlChatSyncStore::compactHistoricalDeletions(tx)?;
        upgradeStructuredParts(tx)
    }).await
}

fn upgradeStructuredParts(tx: &mut crate::SqliteStore::SqliteTransaction<'_>) -> Result<(), SqliteStoreError> {
    migrateMessagePartTables(tx, &[("message_parts", "''"), ("sync_sql_message_part_rows", "opId")])?;
    tx.execute("UPDATE sync_sql_operations SET schemaVersion=9 WHERE domain='chat' AND schemaVersion IN (7,8)", vec![])?;
    tx.execute("PRAGMA user_version = 34", vec![])?;
    Ok(())
}

/// Give local message snapshots a stable part set. Existing journal bodies stay in place.
fn createMessagePartSets(tx: &mut crate::SqliteStore::SqliteTransaction<'_>) -> Result<(), SqliteStoreError> {
    tx.execute("CREATE TABLE sync_sql_part_sets (
        setId INTEGER PRIMARY KEY,
        opId TEXT NOT NULL UNIQUE REFERENCES sync_sql_operations(opId) ON DELETE CASCADE,
        chatId TEXT NOT NULL, messageTimestamp INTEGER NOT NULL
    )", vec![])?;
    tx.execute("CREATE TABLE sync_sql_state_parts (
        setId INTEGER NOT NULL REFERENCES sync_sql_part_sets(setId) ON DELETE CASCADE,
        variantIndex INTEGER NOT NULL, sequence INTEGER NOT NULL, partId TEXT NOT NULL,
        kind TEXT NOT NULL, content TEXT NOT NULL, toolCallId TEXT, toolName TEXT,
        attributesJson TEXT NOT NULL, argumentsJson TEXT, providerDataJson TEXT NOT NULL, incomplete INTEGER NOT NULL,
        PRIMARY KEY(setId, variantIndex, sequence)
    )", vec![])?;
    tx.execute("CREATE VIEW sync_sql_operation_parts AS
        SELECT opId,chatId,messageTimestamp,variantIndex,partId,sequence,kind,content,
            toolCallId,toolName,attributesJson,argumentsJson,providerDataJson,incomplete FROM sync_sql_message_part_rows
        UNION ALL
        SELECT s.opId,s.chatId,s.messageTimestamp,p.variantIndex,p.partId,p.sequence,p.kind,p.content,
            p.toolCallId,p.toolName,p.attributesJson,p.argumentsJson,p.providerDataJson,p.incomplete
        FROM sync_sql_part_sets s JOIN sync_sql_state_parts p USING(setId)", vec![])?;
    Ok(())
}

/// Applies the same semantic conversion to stored rows and validated historical SQL initializers.
pub(crate) fn migrateMessagePartTables(transaction: &mut crate::SqliteStore::SqliteTransaction<'_>, tables: &[(&str, &str)]) -> Result<(), SqliteStoreError> {
    use operit_model::MessagePartData::{MessageProviderData, ToolArgumentValue, ToolCallArguments};
    use serde_json::Value;
    use std::collections::{BTreeMap, VecDeque};

    /// Tracks actual old identities without inventing results or pairing ambiguous records.
    struct LegacyCall {
        row: i64,
        oldId: Option<String>,
        name: Option<String>,
        id: String,
        incomplete: bool,
    }

    for (table, op) in tables {
        transaction.execute(&format!("ALTER TABLE {table} ADD COLUMN argumentsJson TEXT"), sqliteParams![])?;
        transaction.execute(&format!("ALTER TABLE {table} ADD COLUMN providerDataJson TEXT NOT NULL DEFAULT '{{}}'"), sqliteParams![])?;
        transaction.execute(&format!("ALTER TABLE {table} ADD COLUMN incomplete INTEGER NOT NULL DEFAULT 0"), sqliteParams![])?;
        let write = format!("UPDATE {table} SET kind=?2, content=?3, toolCallId=?4, attributesJson=?5, argumentsJson=?6, providerDataJson=?7, incomplete=?8 WHERE rowid=?1");
        // Historical initializers lack indexes. Sort row IDs once, never the full bodies.
        let order = if *op == "''" { "" } else { "opId," };
        transaction.execute("CREATE TEMP TABLE part_order (position INTEGER PRIMARY KEY, part_row INTEGER NOT NULL)", vec![])?;
        transaction.execute(&format!("INSERT INTO part_order(part_row) SELECT rowid FROM {table}
            ORDER BY {order} chatId, messageTimestamp, variantIndex, sequence, rowid"), vec![])?;
        let page = format!("SELECT o.position, p.rowid AS rowKey, p.*, {op} AS operationId
            FROM part_order o CROSS JOIN {table} p ON p.rowid=o.part_row
            WHERE o.position > ?1 ORDER BY o.position LIMIT 64");
        let mut position = 0_i64;
        let mut rows = Vec::new().into_iter();
        let mut pending = VecDeque::<LegacyCall>::new();
        let mut previous = None;
        let markIncomplete = format!("UPDATE {table} SET incomplete=1 WHERE rowid=?1");
        loop {
            let Some(row) = rows.next() else {
                rows = transaction.queryRows(&page, sqliteParams![position])?.into_iter();
                if rows.len() == 0 { break; }
                continue;
            };
            position = row.get("position")?;
            let rowKey = row.get::<_, i64>("rowKey")?;
            let group = (row.get::<_, String>("operationId")?, row.get::<_, String>("chatId")?,
                row.get::<_, i64>("messageTimestamp")?, row.get::<_, i32>("variantIndex")?);
            if previous.as_ref() != Some(&group) {
                for call in pending.drain(..) {
                    transaction.execute(&markIncomplete, sqliteParams![call.row])?;
                }
                previous = Some(group);
            }
            let mut kind: String = row.get("kind")?;
            let mut content: String = row.get("content")?;
            let name: Option<String> = row.get("toolName")?;
            let mut id: Option<String> = row.get("toolCallId")?;
            let rawAttributes: String = row.get("attributesJson")?;
            let parsedAttributes = serde_json::from_str::<BTreeMap<String, String>>(&rawAttributes);
            let invalidAttributes = parsedAttributes.is_err();
            let mut attributes = match parsedAttributes {
                Ok(attributes) => attributes,
                Err(_) => {
                    if !content.is_empty() && !rawAttributes.is_empty() { content.push('\n'); }
                    content.push_str(&rawAttributes);
                    BTreeMap::new()
                }
            };
            let mut arguments = None;
            let mut data = MessageProviderData::default();
            let mut incomplete = kind == "tool_call" && !content.is_empty();
            if kind == "tool_call" {
                incomplete |= invalidAttributes || name.as_ref().is_none_or(|name| name.trim().is_empty());
                let mut values = ToolCallArguments { values: attributes.iter().map(|(key, value)| (key.clone(), ToolArgumentValue::String { text: MessagePartCodec::decodeProtocolText(value) })).collect() };
                if !incomplete && name.as_deref() == Some("package_proxy") {
                    let parsed = values.string("params").ok_or("Missing historical package arguments".to_string())
                        .and_then(|raw| serde_json::from_str::<Value>(raw).map_err(|error| error.to_string()))
                        .and_then(ToolCallArguments::from_provider);
                    match parsed {
                        Ok(fields) => { values.values.insert("params".into(), ToolArgumentValue::Object { fields }); }
                        Err(_) => incomplete = true,
                    }
                }
                let executable = if name.as_deref() == Some("package_proxy") { values.string("tool_name").map(str::to_string) } else { name.clone() };
                if executable.as_ref().is_none_or(|name| name.trim().is_empty()) {
                    incomplete = true;
                }
                let identity = serde_json::to_string(&(row.get::<_, String>("chatId")?, row.get::<_, i64>("messageTimestamp")?, row.get::<_, i32>("variantIndex")?, row.get::<_, String>("partId")?))
                    .map_err(|error| SqliteStoreError::Message(error.to_string()))?;
                let next = format!("legacy:{identity}");
                pending.push_back(LegacyCall { row: rowKey, oldId: id.clone(), name: executable, id: next.clone(), incomplete });
                id = Some(next);
                arguments = Some(values);
                attributes.clear();
            } else if kind == "tool_result" {
                let candidates: Vec<_> = pending.iter().enumerate().filter(|(_, call)| match &id {
                    Some(id) => call.oldId.as_ref() == Some(id),
                    None => name.is_some() && call.name == name,
                }).map(|(index, _)| index).collect();
                if candidates.len() == 1 {
                    let call = pending.remove(candidates[0]).expect("matched legacy call exists");
                    id = Some(call.id);
                    incomplete = call.incomplete || invalidAttributes;
                    if incomplete { transaction.execute(&markIncomplete, sqliteParams![call.row])?; }
                } else {
                    incomplete = true;
                }
            } else if kind == "markdown" {
                data = MessagePartCodec::extractLegacyProviderData(&mut content);
            } else if !matches!(kind.as_str(), "thinking" | "status") {
                kind = "markdown".into();
            }
            transaction.execute(&write, sqliteParams![
                rowKey, kind, content, id,
                serde_json::to_string(&attributes).map_err(|error| SqliteStoreError::Message(error.to_string()))?,
                arguments.as_ref().map(serde_json::to_string).transpose().map_err(|error| SqliteStoreError::Message(error.to_string()))?, serde_json::to_string(&data).map_err(|error| SqliteStoreError::Message(error.to_string()))?, incomplete,
            ])?;
        }
        for call in pending {
            transaction.execute(&markIncomplete, sqliteParams![call.row])?;
        }
        transaction.execute("DROP TABLE temp.part_order", vec![])?;
    }
    Ok(())
}
