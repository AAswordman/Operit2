use super::*;
use crate::sync::SqlChatSyncStore::tests::{openTestStore, DATABASE_MUTEX};
use crate::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore};
use crate::SqliteStore::{SqliteRow, SqliteRowGet, SqliteValue};
use std::collections::BTreeMap;

const REMOVE_PART_SETS: &str = "DROP VIEW sync_sql_operation_parts; DROP TABLE sync_sql_state_parts; DROP TABLE sync_sql_part_sets";
const VERSION_27_FIXTURE: &str = include_str!("fixtures/version27-chat-records.sql");

/// Sealed version-eight histories survive both physical upgrades and already-upgraded databases.
#[tokio::test]
async fn historical_initializers_migrate_without_rewriting_identity_or_coverage() {
    use crate::{Transaction::{Snapshot, compaction::{Initialization, save_initialization}},
        RuntimeFileSyncStore::RuntimeFileSyncStore, SyncOperationStore::SyncClock};
    use crate::sync::SqlChatSyncStore::SqlChatSyncStore;
    let _guard = DATABASE_MUTEX.lock().await;
    for physical in [33, DATABASE_VERSION] {
        for bytes in [16, 40_000] {
            let (paths, database, source) = openTestStore("historical-initializer").await;
            database.chatDao().insertChat(operit_model::ChatEntity::ChatEntity::new("chat".into(), "title".into(), 1)).await.unwrap();
            source.recordChatSnapshot("chat").await.unwrap();
            let mut old = serde_json::to_value(source.syncSnapshot().await.unwrap()).unwrap();
            old["data"]["owner"]["format"] = serde_json::json!(8);
            let parts = &mut old["data"]["values"]["message_parts"];
            parts["columns"].as_array_mut().unwrap().truncate(10);
            parts["rows"] = serde_json::json!([
                [{"Text":"chat"},{"Integer":1},{"Integer":0},{"Text":"call"},{"Integer":0},
                    {"Text":"tool_call"},{"Text":""},{"Text":"old-call"},{"Text":"read_file"},{"Text":"{\"path\":\"a\"}"}],
                [{"Text":"chat"},{"Integer":1},{"Integer":0},{"Text":"result"},{"Integer":1},
                    {"Text":"tool_result"},{"Text":"x".repeat(bytes)},{"Text":"old-call"},{"Text":"read_file"},{"Text":"{}"}]
            ]);
            let mut historical: Snapshot = serde_json::from_value(old).unwrap();
            historical.data.restoration = Some(crate::Transaction::Revision { createdAt: 1, originDeviceId: "restore".into(), sequence: 1 });
            historical.data.sql = Some(crate::Transaction::sql_snapshot::SqlSnapshot::from_values(
                database.store.storage.clone().unwrap(), &historical.data.values).unwrap());
            historical.data.values.clear();
            let original = Initialization::from_snapshot(&historical).operation("chat", false).await.unwrap();
            let original_bytes = serde_json::to_string(&original).unwrap();
            database.store.transaction(|tx| save_initialization(tx, &original, &historical.covered, &historical.data)).await.unwrap();
            database.store.execute("DELETE FROM sync_sql_operations", vec![]).await.unwrap();
            if physical == 33 {
                database.store.executeBatch(REMOVE_PART_SETS).await.unwrap();
                for table in ["message_parts", "sync_sql_message_part_rows"] {
                    for column in ["argumentsJson", "providerDataJson", "incomplete"] {
                        database.store.execute(&format!("ALTER TABLE {table} DROP COLUMN {column}"), vec![]).await.unwrap();
                    }
                }
                database.store.setUserVersion(33).await.unwrap();
                database.openWithMigrations().await.unwrap();
            }
            assert!(!source.syncManifest().await.unwrap().damaged);
            assert_eq!(source.syncSnapshot().await.unwrap().data.revision, historical.data.revision);
            assert_eq!(source.syncSnapshot().await.unwrap().data.restoration, historical.data.restoration);
            assert!(historical.covered.is_subset(&source.syncCoverage().await.unwrap()));
            assert_eq!(source.operationsSince(&SyncClock::empty(), &[], 100).await.unwrap(), vec![original.clone()]);
            let files = RuntimeFileSyncStore::new(database.store.storage.clone().unwrap(), "runtime/sync");
            let (_, target_db, target) = openTestStore("historical-initializer-target").await;
            if let Some(reference) = RuntimeFileSyncStore::requiredBlob(&original).unwrap() {
                RuntimeFileSyncStore::new(target_db.store.storage.clone().unwrap(), "runtime/sync")
                    .writeBlob(&reference, files.readBlob(&reference).await.unwrap()).await.unwrap();
            }
            target.applyOperation(&original).await.unwrap();
            let migrated = target_db.messagePartDao().getPartsForMessage("chat", 1, 0).await.unwrap();
            assert_eq!(migrated[0].arguments.as_ref().unwrap().string("path"), Some("a"));
            assert_eq!(migrated[0].toolCallId, migrated[1].toolCallId);
            assert!(!migrated[0].incomplete);
            assert_eq!(migrated[1].content, "x".repeat(bytes));
            assert!(!target.syncManifest().await.unwrap().damaged);
            target.applyOperation(&original).await.unwrap();
            assert_eq!(target_db.messagePartDao().getPartsForMessage("chat", 1, 0).await.unwrap(), migrated);
            assert_eq!(target.operationsSince(&SyncClock::empty(), &[], 100).await.unwrap(), vec![original.clone()]);
            for db in [&database, &target_db] {
                assert_eq!(db.store.queryOne("SELECT original FROM _operit_transaction_initialization WHERE id=1", vec![]).await
                    .unwrap().unwrap().get::<_, String>(0).unwrap(), original_bytes);
            }
            database.store.execute("UPDATE _operit_transaction_initialization SET original=original || ' '", vec![]).await.unwrap();
            assert!(source.syncManifest().await.unwrap().damaged);
            // Reopening an already-upgraded physical database uses exactly the same interpretation.
            let reopened = SqlChatSyncStore::newWithStorage(database.store.storage.clone().unwrap(), paths, &database).await.unwrap();
            assert!(reopened.syncManifest().await.unwrap().damaged);
        }
    }
}

/// Adds measurement provenance to existing databases while leaving historical counts unclassified.
#[tokio::test]
async fn version32_usage_reports_migrate_as_unknown_and_preserve_legacy_counts() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (_, database) = version27Database("database-v32-reported-usage").await;
    MIGRATION_27_28(&database).await.unwrap();
    MIGRATION_28_29(&database).await.unwrap();
    MIGRATION_29_30(&database).await.unwrap();
    MIGRATION_30_31(&database).await.unwrap();
    MIGRATION_31_32(&database).await.unwrap();
    let before = database.store.queryRows("SELECT id, inputTokens, outputTokens, cachedInputTokens FROM usage_request_records ORDER BY id", Vec::new()).await.unwrap();
    MIGRATION_32_33(&database).await.unwrap();
    assert_eq!(database.store.getUserVersion().await.unwrap(), 33);
    assert_eq!(database.store.queryRows("SELECT id, inputTokens, outputTokens, cachedInputTokens FROM usage_request_records ORDER BY id", Vec::new()).await.unwrap(), before);
    assert_eq!(database.store.queryScalar::<i64>("SELECT COUNT(*) FROM usage_request_records WHERE reportedUsage IS NOT NULL", Vec::new()).await.unwrap(), 0);
}
const EXTENSION_TABLES: [&str; 6] = [
    "chats",
    "messages",
    "message_variants",
    "sync_sql_chat_rows",
    "sync_sql_message_rows",
    "sync_sql_message_variant_rows",
];
const RETIRED_CHAT_COLUMNS: [&str; 2] = ["characterCardName", "characterGroupId"];

/// Creates the genuine production version-27 schema with populated records, legacy columns and sync logs.
async fn version27Database(name: &str) -> (RuntimeStorePaths, Arc<AppDatabase>) {
    let (paths, database, _) = openTestStore(name).await;
    database.dropAllTables().await.unwrap();
    database.store.executeBatch(VERSION_27_FIXTURE).await.unwrap();
    assert_eq!(database.store.getUserVersion().await.unwrap(), 27);
    (paths, database)
}

/// Returns every table name in a stable order, including SQLite's preserved autoincrement state.
async fn tableNames(store: &SqliteStore) -> Vec<String> {
    store
        .queryRows(
            "SELECT name FROM sqlite_master WHERE type='table' ORDER BY name",
            Vec::new(),
        ).await
        .unwrap()
        .iter()
        .map(|row| row.get("name").unwrap())
        .collect()
}

/// Captures every persisted field of every record instead of checking selected counts or sample fields.
async fn tableRows(store: &SqliteStore) -> BTreeMap<String, Vec<SqliteRow>> {
    let mut tables = BTreeMap::new();
    for table in tableNames(store).await {
        // Coverage tables use WITHOUT ROWID. Compare their full composite keys.
        let order = match table.as_str() {
            "_operit_initialization_coverage" => "id",
            "_operit_initialization_coverage_ranges" | "_operit_receipt_ranges" => "origin,first",
            _ => "rowid",
        };
        let rows = store
            .queryRows(
                &format!("SELECT * FROM \"{table}\" ORDER BY {order}"),
                Vec::new(),
            )
            .await
            .unwrap();
        tables.insert(table, rows);
    }
    tables
}

/// Computes the only permitted migration changes: retired columns removed, empty extensions added and chat logs advanced.
fn expectedVersion28Rows(
    before: &BTreeMap<String, Vec<SqliteRow>>,
) -> BTreeMap<String, Vec<SqliteRow>> {
    before
        .iter()
        .map(|(table, rows)| {
            let rows = rows
                .iter()
                .map(|row| {
                    let mut result = SqliteRow {
                        columns: Vec::new(),
                        values: Vec::new(),
                    };
                    for (column, value) in row.columns.iter().zip(&row.values) {
                        if (table == "chats" || table == "sync_sql_chat_rows")
                            && RETIRED_CHAT_COLUMNS.iter().any(|retired| column == retired)
                        {
                            continue;
                        }
                        result.columns.push(column.clone());
                        result.values.push(value.clone());
                    }
                    if EXTENSION_TABLES.iter().any(|candidate| table == candidate) {
                        result.columns.push("pluginExtensions".to_string());
                        let extensions = if table == "chats" || table == "sync_sql_chat_rows" {
                            serde_json::json!({"com.operit.character_cards.migration": {
                                "characterCardName": row.get::<_, Option<String>>("characterCardName").unwrap(),
                                "characterGroupId": row.get::<_, Option<String>>("characterGroupId").unwrap(),
                            }}).to_string()
                        } else { "{}".to_string() };
                        result.values.push(SqliteValue::Text(extensions));
                    }
                    if table == "sync_sql_operations"
                        && row.get::<_, String>("domain").unwrap() == "chat"
                        && row.get::<_, i32>("schemaVersion").unwrap() == 6
                    {
                        let index = result
                            .columns
                            .iter()
                            .position(|column| column == "schemaVersion")
                            .unwrap();
                        result.values[index] = SqliteValue::Integer(7);
                    }
                    result
                })
                .collect();
            (table.clone(), rows)
        })
        .collect()
}

/// Captures canonical column definitions, foreign keys and indexes for fresh-versus-upgraded schema parity.
async fn schemaDefinitions(store: &SqliteStore) -> BTreeMap<String, Vec<SqliteRow>> {
    let mut definitions = BTreeMap::new();
    for table in tableNames(store).await {
        definitions.insert(format!("columns:{table}"), store.queryRows(
            "SELECT name,type,\"notnull\",dflt_value,pk FROM pragma_table_info(?1) ORDER BY name",
            crate::sqliteParams![table.as_str()],
        ).await.unwrap());
        definitions.insert(format!("foreign-keys:{table}"), store
            .queryRows(&format!("PRAGMA foreign_key_list(\"{table}\")"), Vec::new()).await.unwrap());
    }
    let mut indexes = store.queryRows("SELECT name,tbl_name,sql FROM sqlite_master WHERE type='index' ORDER BY name", Vec::new()).await.unwrap();
    for row in &mut indexes {
        for value in &mut row.values {
            if let SqliteValue::Text(sql) = value { *sql = sql.replace("\r\n", "\n"); }
        }
    }
    definitions.insert("indexes".to_string(), indexes);
    definitions
}

/// Removes legacy resurrected rows atomically while retaining deletion history and unrelated chats.
#[tokio::test]
async fn version28_terminal_chat_migration_rolls_back_and_preserves_source_history() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (_, database) = version27Database("database-v28-terminal-chat").await;
    MIGRATION_27_28(&database).await.unwrap();
    database.store.executeBatch("INSERT INTO sync_sql_deletions(opId,ordinal,tableName,chatId) VALUES('v27:1',1,'chats','v27-chat'); INSERT INTO chats(id,title,createdAt,updatedAt) VALUES('live-chat','Keep this',1,1); CREATE TRIGGER reject_lifecycle_migration BEFORE DELETE ON chats BEGIN SELECT RAISE(ABORT,'injected lifecycle failure'); END;").await.unwrap();
    let before = tableRows(&database.store).await;
    assert!(MIGRATION_28_29(&database).await.is_err());
    assert_eq!(database.store.getUserVersion().await.unwrap(), 28);
    assert_eq!(tableRows(&database.store).await, before);
    assert!(database.store.queryOne("SELECT 1 FROM sqlite_master WHERE name='index_sync_sql_deletions_chat_lifecycle'", Vec::new()).await.unwrap().is_none());
    database.store.executeBatch("DROP TRIGGER reject_lifecycle_migration").await.unwrap();
    MIGRATION_28_29(&database).await.unwrap();
    assert_eq!(database.store.getUserVersion().await.unwrap(), 29);
    assert!(database.chatDao().getChatById("v27-chat").await.unwrap().is_none());
    assert!(database.messageDao().getMessagesForChatAsc("v27-chat", 80).await.unwrap().is_empty());
    assert!(database.chatDao().getChatById("live-chat").await.unwrap().is_some());
    assert_eq!(database.store.queryScalar::<i64>("SELECT COUNT(*) FROM sync_sql_deletions WHERE opId='v27:1'", Vec::new()).await.unwrap(), 2);
    assert!(database.store.queryRows("PRAGMA foreign_key_check", Vec::new()).await.unwrap().is_empty());
}

/// Proves that opening the actual AppDatabase upgrades all complete records and preserves preferences and file reopen behavior.
#[tokio::test]
async fn opening_version27_atomically_upgrades_records_and_reopens_current_version() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (paths, old) = version27Database("database-v27-v28").await;
    let before = tableRows(&old.store).await;
    let mut expected = expectedVersion28Rows(&before);
    for table in ["message_parts", "sync_sql_message_part_rows"] {
        for row in expected.get_mut(table).unwrap() {
            row.columns.extend(["argumentsJson".into(), "providerDataJson".into(), "incomplete".into()]);
            row.values.extend([SqliteValue::Null, SqliteValue::Text(serde_json::to_string(
                &operit_model::MessagePartData::MessageProviderData::default()).unwrap()), SqliteValue::Integer(0)]);
        }
    }
    for row in expected.get_mut("sync_sql_operations").unwrap() {
        if row.get::<_, String>("domain").unwrap() == "chat" {
            let index = row.columns.iter().position(|name| name == "schemaVersion").unwrap();
            row.values[index] = SqliteValue::Integer(9);
        }
    }
    if let Some(usageRows) = expected.get_mut("usage_request_records") {
        for row in usageRows {
            row.columns.extend([
                "cacheWriteTokens".to_string(),
                "reasoningTokens".to_string(),
                "waitDurationMs".to_string(),
                "outputDurationMs".to_string(),
                "totalDurationMs".to_string(),
                "status".to_string(),
                "originNodeId".to_string(),
                "providerId".to_string(),
                "keyId".to_string(),
                "keyFingerprint".to_string(),
                "estimatedCost".to_string(),
                "currency".to_string(),
                "stream".to_string(),
                "reportedUsage".to_string(),
            ]);
            row.values.extend([
                SqliteValue::Integer(0),
                SqliteValue::Integer(0),
                SqliteValue::Integer(0),
                SqliteValue::Integer(0),
                SqliteValue::Integer(0),
                SqliteValue::Text("COMPLETED".to_string()),
                SqliteValue::Text(String::new()),
                SqliteValue::Text(String::new()),
                SqliteValue::Text(String::new()),
                SqliteValue::Text(String::new()),
                SqliteValue::Real(0.0),
                SqliteValue::Text(String::new()),
                SqliteValue::Integer(0),
                SqliteValue::Null,
            ]);
        }
    }
    // The current schema removes the redundant index covered by the UNIQUE constraint.
    let indexes = old
        .store
        .queryRows(
            "SELECT name,tbl_name,sql FROM sqlite_master WHERE type='index' AND name <> 'index_message_parts_chatId_messageTimestamp' ORDER BY name",
            Vec::new(),
        ).await
        .unwrap();
    let preferences = PreferencesDataStore::newWithStoragePath(crate::RuntimeStorageHost::defaultRuntimeStorageHost(), paths.current_chat_id_preferences_path());
    let key = stringPreferencesKey("migration-test-pref");
    preferences
        .edit(|values| {
            values.set(&key, "kept-preference".to_string());
        }).await
        .unwrap();
    AppDatabase::closeDatabase();
    drop(old);
    let database = AppDatabase::getDatabaseWithStorage(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths.clone()).await.unwrap();
    assert_eq!(database.store.getUserVersion().await.unwrap(), DATABASE_VERSION);
    expected.insert("usage_reset_watermark".into(), Vec::new());
    expected.insert("sync_sql_part_sets".into(), Vec::new());
    expected.insert("sync_sql_state_parts".into(), Vec::new());
    assert_eq!(tableRows(&database.store).await, expected);
    assert_eq!(
        database
            .store
            .queryRows(
                "SELECT name,tbl_name,sql FROM sqlite_master WHERE type='index' AND tbl_name NOT IN ('sync_sql_part_sets','sync_sql_state_parts') AND name NOT IN ('index_sync_sql_deletions_chat_lifecycle','index_usage_request_records_originNodeId','index_usage_request_records_providerId') ORDER BY name",
                Vec::new()
            ).await
            .unwrap(),
        indexes
    );
    assert!(database
        .store
        .queryRows("PRAGMA foreign_key_check", Vec::new()).await
        .unwrap()
        .is_empty());
    assert_eq!(
        database
            .store
            .queryScalar::<i32>(
                "SELECT schemaVersion FROM sync_sql_operations WHERE opId='v27:1'",
                Vec::new()
            ).await
            .unwrap(),
        9
    );
    assert_eq!(
        database
            .store
            .queryScalar::<i32>(
                "SELECT schemaVersion FROM sync_sql_operations WHERE opId='v27:2'",
                Vec::new()
            ).await
            .unwrap(),
        6
    );
    let chat = database.chatDao().getChatById("v27-chat").await.unwrap().unwrap();
    assert_eq!(chat.title, "Kept title");
    assert_eq!(chat.group.as_deref(), Some("legacy-sidebar"));
    assert_eq!(
        (
            chat.createdAt,
            chat.updatedAt,
            chat.inputTokens,
            chat.outputTokens,
            chat.currentWindowSize,
            chat.displayOrder
        ),
        (100, 200, 3, 5, 8, 12)
    );
    assert_eq!(chat.workspaceId.as_deref(), Some("workspace-kept"));
    assert_eq!(chat.parentChatId.as_deref(), Some("parent-kept"));
    assert!(chat.locked && chat.pinned);
    assert_eq!(chat.pluginExtensions["com.operit.character_cards.migration"], serde_json::json!({"characterCardName":"legacy-card","characterGroupId":"legacy-role-group"}));
    let message = database
        .messageDao()
        .getMessageByTimestamp("v27-chat", 42).await
        .unwrap()
        .unwrap();
    assert_eq!(message.provider, "provider-kept");
    assert_eq!(message.modelName, "model-kept");
    assert_eq!(message.roleName, "Legacy speaker");
    assert_eq!(
        (
            message.orderIndex,
            message.selectedVariantIndex,
            message.inputTokens,
            message.outputTokens,
            message.cachedInputTokens
        ),
        (7, 2, 11, 13, 17)
    );
    assert_eq!(
        (
            message.sentAt,
            message.outputDurationMs,
            message.waitDurationMs,
            message.completedAt,
            message.completedExecutionGeneration
        ),
        (50, 19, 23, 90, 29)
    );
    assert_eq!(message.displayMode, "NORMAL");
    assert!(message.isFavorite && message.pluginExtensions.is_empty());
    let variants = database
        .messageVariantDao()
        .getVariantsForMessage("v27-chat", 42).await
        .unwrap();
    assert_eq!(variants.len(), 2);
    assert!(variants
        .iter()
        .all(|variant| variant.pluginExtensions.is_empty()));
    assert_eq!(variants[0].roleName, "Variant one");
    assert_eq!(variants[1].roleName, "Variant two");
    assert_eq!(
        database
            .messagePartDao()
            .getPartsForChat("v27-chat").await
            .unwrap()
            .len(),
        3
    );
    for table in EXTENSION_TABLES {
        let columns = database
            .store
            .queryRows(&format!("PRAGMA table_info({table})"), Vec::new()).await
            .unwrap();
        let extension = columns
            .iter()
            .find(|row| row.get::<_, String>("name").unwrap() == "pluginExtensions")
            .unwrap();
        assert_eq!(extension.get::<_, String>("type").unwrap(), "TEXT");
        assert_eq!(extension.get::<_, i32>("notnull").unwrap(), 1);
        assert_eq!(extension.get::<_, String>("dflt_value").unwrap(), "'{}'");
        assert!(columns.iter().all(|row| !RETIRED_CHAT_COLUMNS
            .iter()
            .any(|retired| row.get::<_, String>("name").unwrap() == *retired)));
    }
    assert_eq!(
        preferences
            .dataFlow()
            .first()
            .unwrap()
            .get(&key)
            .and_then(serde_json::Value::as_str),
        Some("kept-preference")
    );
    let schema = schemaDefinitions(&database.store).await;
    AppDatabase::closeDatabase();
    drop(database);
    let reopened = AppDatabase::getDatabaseWithStorage(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths).await.unwrap();
    assert_eq!(reopened.store.getUserVersion().await.unwrap(), DATABASE_VERSION);
    assert_eq!(tableRows(&reopened.store).await, expected);
    assert_eq!(schemaDefinitions(&reopened.store).await, schema);
}

/// Fails at every boundary, including after the version statement, and verifies explicit rollback preserves schema and every row.
#[tokio::test]
async fn migration_failure_at_every_boundary_preserves_version27_schema_and_all_records() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (_, database) = version27Database("database-v27-rollback").await;
    let beforeSchema = database
        .store
        .queryRows(
            "SELECT name,sql FROM sqlite_master ORDER BY name",
            Vec::new(),
        ).await
        .unwrap();
    let beforeRows = tableRows(&database.store).await;
    for boundary in 0..=migration27To28Statements().len() {
        let result = database.store.transaction(|transaction| {
            for statement in migration27To28Statements().iter().take(boundary) {
                transaction.execute(statement, Vec::new())?;
            }
            transaction.execute(
                "ALTER TABLE missing_failure_fixture ADD COLUMN injected TEXT",
                Vec::new(),
            )?;
            Ok(())
        }).await;
        assert!(
            result.is_err(),
            "Failure boundary {boundary} must not commit"
        );
        assert_eq!(
            database.store.getUserVersion().await.unwrap(),
            27,
            "boundary {boundary}"
        );
        assert_eq!(
            database
                .store
                .queryRows(
                    "SELECT name,sql FROM sqlite_master ORDER BY name",
                    Vec::new()
                ).await
                .unwrap(),
            beforeSchema,
            "boundary {boundary}"
        );
        assert_eq!(
            tableRows(&database.store).await,
            beforeRows,
            "boundary {boundary}"
        );
        assert!(database
            .store
            .queryRows("PRAGMA foreign_key_check", Vec::new()).await
            .unwrap()
            .is_empty());
    }
}

/// Requires identical columns, defaults, foreign keys and indexes for fresh and migrated current databases.
#[tokio::test]
async fn fresh_and_migrated_current_version_have_identical_schema() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (_, database) = version27Database("database-v28-schema-parity").await;
    database.openWithMigrations().await.unwrap();
    let upgraded = schemaDefinitions(&database.store).await;
    database.dropAllTables().await.unwrap();
    database.createAllTables().await.unwrap();
    database.store.setUserVersion(DATABASE_VERSION).await.unwrap();
    let fresh = schemaDefinitions(&database.store).await;
    assert_eq!(fresh.keys().collect::<Vec<_>>(), upgraded.keys().collect::<Vec<_>>());
    for (key, expected) in upgraded { assert_eq!(fresh[&key], expected, "schema entry: {key}"); }
}

/// Upgrade both observed version-29 layouts and preserve existing chat values.
#[tokio::test]
async fn version29_missing_sidebar_groups_are_restored_without_changing_records() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (_, database) = version27Database("database-v29-missing-group").await;
    MIGRATION_27_28(&database).await.unwrap();
    MIGRATION_28_29(&database).await.unwrap();
    database.store.executeBatch("ALTER TABLE chats DROP COLUMN \"group\"; ALTER TABLE sync_sql_chat_rows DROP COLUMN \"group\"").await.unwrap();
    let before = tableRows(&database.store).await;
    MIGRATION_29_30(&database).await.unwrap();
    assert_eq!(database.store.getUserVersion().await.unwrap(), 30);
    let mut after = tableRows(&database.store).await;
    for table in ["chats", "sync_sql_chat_rows"] {
        for row in after.get_mut(table).unwrap() {
            let position = row.columns.iter().position(|name| name == "group").unwrap();
            assert_eq!(row.values.remove(position), SqliteValue::Null);
            row.columns.remove(position);
        }
    }
    assert_eq!(after, before);
    assert!(database.store.queryRows("PRAGMA foreign_key_check", Vec::new()).await.unwrap().is_empty());
}

#[tokio::test]
async fn version29_existing_sidebar_groups_survive_upgrade() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (_, database) = version27Database("database-v29-existing-group").await;
    MIGRATION_27_28(&database).await.unwrap();
    MIGRATION_28_29(&database).await.unwrap();
    let before = tableRows(&database.store).await;
    MIGRATION_29_30(&database).await.unwrap();
    assert_eq!(database.store.getUserVersion().await.unwrap(), 30);
    assert_eq!(tableRows(&database.store).await, before);
    assert_eq!(database.chatDao().getChatById("v27-chat").await.unwrap().unwrap().group.as_deref(), Some("legacy-sidebar"));
}

#[tokio::test]
async fn version29_group_migration_rolls_back_when_second_table_is_missing() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (_, database) = version27Database("database-v29-group-rollback").await;
    MIGRATION_27_28(&database).await.unwrap();
    MIGRATION_28_29(&database).await.unwrap();
    database.store.executeBatch("ALTER TABLE chats DROP COLUMN \"group\"; DROP TABLE sync_sql_chat_rows").await.unwrap();
    let before = tableRows(&database.store).await;
    assert!(MIGRATION_29_30(&database).await.is_err());
    assert_eq!(database.store.getUserVersion().await.unwrap(), 29);
    assert_eq!(tableRows(&database.store).await, before);
}

#[tokio::test]
async fn version30_usage_metrics_migration_preserves_rows_and_adds_columns() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (_, database) = version27Database("database-v30-usage-upgrade").await;
    MIGRATION_27_28(&database).await.unwrap();
    MIGRATION_28_29(&database).await.unwrap();
    MIGRATION_29_30(&database).await.unwrap();
    MIGRATION_30_31(&database).await.unwrap();
    assert_eq!(database.store.getUserVersion().await.unwrap(), 31);
    let columns = database
        .store
        .queryRows("PRAGMA table_info(\"usage_request_records\")", Vec::new()).await
        .unwrap()
        .into_iter()
        .map(|row| row.get::<_, String>("name").unwrap())
        .collect::<Vec<_>>();
    for expected in [
        "cacheWriteTokens",
        "reasoningTokens",
        "waitDurationMs",
        "outputDurationMs",
        "totalDurationMs",
        "status",
        "originNodeId",
        "providerId",
        "keyId",
        "keyFingerprint",
        "estimatedCost",
        "currency",
        "stream",
    ] {
        assert!(columns.iter().any(|column| column == expected), "missing {expected}");
    }
    assert!(database.store.queryRows("PRAGMA foreign_key_check", Vec::new()).await.unwrap().is_empty());
}

/// Preserves telemetry while adding the persistent reset boundary to a version-31 database.
#[tokio::test]
async fn version31_usage_reset_migration_preserves_existing_rows() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (_, database) = version27Database("database-v31-reset-upgrade").await;
    MIGRATION_27_28(&database).await.unwrap();
    MIGRATION_28_29(&database).await.unwrap();
    MIGRATION_29_30(&database).await.unwrap();
    MIGRATION_30_31(&database).await.unwrap();
    let before = tableRows(&database.store).await;
    MIGRATION_31_32(&database).await.unwrap();
    assert_eq!(database.store.getUserVersion().await.unwrap(), 32);
    let mut after = tableRows(&database.store).await;
    assert!(after.remove("usage_reset_watermark").unwrap().is_empty());
    assert_eq!(after, before);
    assert!(database.store.queryRows("SELECT beforeMs FROM usage_reset_watermark", Vec::new()).await.unwrap().is_empty());
}

/// Legacy database conversion unwraps the old envelope without truncating embedded source tags.
#[test]
fn legacy_message_parts_preserve_content_tag_literals_and_revision_identity() {
    let source = "before</content>after<content>literal</content>";
    for variant in [0, 2] {
        let rows = parseLegacyMessageParts("old-chat".into(), "ai".into(), 123, variant,
            format!("<tool_result_Old1 name=\"read_file\" status=\"success\"><content>{source}</content></tool_result_Old1>")).unwrap();
        let part = rows.iter().find(|part| part.toolName.as_deref() == Some("read_file")).unwrap();
        assert_eq!(part.content, source);
        assert_eq!(part.chatId, "old-chat");
        assert_eq!(part.messageTimestamp, 123);
        assert_eq!(part.variantIndex, variant);
    }
}

/// Matching spans page boundaries, but never crosses operations or message variants.
#[tokio::test]
async fn structured_parts_pair_across_pages_and_flush_unmatched_calls() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (_, db, _) = openTestStore("structured-part-pages").await;
    db.store.transaction(|tx| {
        tx.execute("CREATE TABLE legacy_parts(opId, chatId, messageTimestamp, variantIndex,
            partId, sequence, kind, content, toolCallId, toolName, attributesJson)", vec![])?;
        // Insert in reverse order. The call at position 64 ends the first page.
        tx.execute("WITH RECURSIVE parts(n) AS (VALUES(68) UNION ALL SELECT n-1 FROM parts WHERE n>1)
            INSERT INTO legacy_parts SELECT CASE WHEN n>=67 THEN 'b' ELSE 'a' END,
            'chat', 1, 0, CAST(n AS TEXT), n,
            CASE WHEN n IN (64,66,68) THEN 'tool_call' WHEN n IN (65,67) THEN 'tool_result'
                 ELSE 'markdown' END, '', 'same', 'read_file', '{}' FROM parts", vec![])?;
        migrateMessagePartTables(tx, &[("legacy_parts", "opId")])?;
        let rows = tx.queryRows("SELECT toolCallId, incomplete FROM legacy_parts
            WHERE sequence>=64 ORDER BY sequence", vec![])?;
        assert_eq!(rows.len(), 5);
        let call: String = rows[0].get(0)?;
        assert!(call.starts_with("legacy:"));
        assert_eq!(rows[1].get::<_, String>(0)?, call);
        assert_eq!(rows[3].get::<_, String>(0)?, "same");
        for (row, expected) in rows.iter().zip([0, 0, 1, 1, 1]) {
            assert_eq!(row.get::<_, i32>(1)?, expected);
        }
        Ok(())
    }).await.unwrap();
}

/// Even a three-row journal is compacted before opening sync, with atomic publication.
#[tokio::test]
async fn version33_compacts_small_journals_before_sync_and_preserves_source_on_failure() {
    let _guard = DATABASE_MUTEX.lock().await;
    // Build the pre-receipt-index schema directly so the staged upgrade sees a version 33 database.
    let paths = crate::sync::SqlChatSyncStore::tests::testPaths("early-compaction");
    let host = crate::RuntimeStorageHost::defaultRuntimeStorageHost();
    crate::CoreNodeIdentityStore::CoreNodeIdentityStore::new(host).initialize().await.unwrap();
    let database = AppDatabase::getDatabaseWithStorage(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths.clone()).await.unwrap();
    let store = database.store();
    store.executeBatch(REMOVE_PART_SETS).await.unwrap();
    crate::sync::SqlChatSyncStore::prepareChatSchema(store).await.unwrap();
    for table in ["message_parts", "sync_sql_message_part_rows"] {
        for column in ["argumentsJson", "providerDataJson", "incomplete"] {
            store.execute(&format!("ALTER TABLE {table} DROP COLUMN {column}"), vec![]).await.unwrap();
        }
    }
    store.executeBatch(r#"
        PRAGMA user_version=33;
        INSERT INTO _operit_compaction_progress VALUES(1),(3);
        INSERT INTO sync_sql_operations VALUES
            ('old','a',1,'chat','message','x','upsert','entity_state',1,8),
            ('keep','a',2,'chat','message','y','upsert','entity_state',2,8),
            ('del','a',3,'chat','message','x','delete','transaction',3,8);
        INSERT INTO sync_sql_message_part_rows VALUES
            ('old','c',1,0,'p',0,'markdown','gone',NULL,NULL,'{}'),
            ('keep','c',2,0,'p',0,'tool_call','','id','read_file','{"path":"x"}'),
            ('keep','c',2,0,'r',1,'tool_result','ok','id','read_file','{}');
        INSERT INTO sync_sql_deletions VALUES ('del',0,'messages','c',1,NULL);
        INSERT INTO sync_sql_versions VALUES ('messages','c',1,-1,1,'a',1);
        INSERT INTO _operit_compacted VALUES ('old','a',1,1,'old-hash',0),('keep','a',2,2,'keep-hash',0);
        INSERT INTO _operit_compaction_scopes VALUES ('["parts","c",1,0]','old'),('["parts","c",2,0]','keep');
    "#).await.unwrap();
    let original = tableRows(store).await;
    let mut early = BTreeMap::new();
    let result = store.rebuild(async |stage| {
        assert!(rebuildChatDatabase(stage.clone()).await?);
        early = tableRows(&stage).await;
        Err(SqliteStoreError::Message("abort before publication".into()))
    }).await;
    assert!(result.is_err());
    assert_eq!(store.getUserVersion().await.unwrap(), 33);
    assert_eq!(tableRows(store).await, original);
    assert_eq!(early["sync_sql_message_part_rows"].len(), 2);
    assert_eq!(early["sync_sql_deletions"].len(), 1);
    database.openWithMigrations().await.unwrap();
    assert_eq!(store.getUserVersion().await.unwrap(), DATABASE_VERSION);
    early.insert("sync_sql_part_sets".into(), Vec::new());
    early.insert("sync_sql_state_parts".into(), Vec::new());
    assert_eq!(tableRows(store).await, early);
    crate::sync::SqlChatSyncStore::SqlChatSyncStore::newWithStorage(
        crate::RuntimeStorageHost::defaultRuntimeStorageHost(), paths, &database).await.unwrap();
    early.insert("_operit_receipt_ranges".into(), Vec::new());
    assert_eq!(tableRows(store).await, early);
}
