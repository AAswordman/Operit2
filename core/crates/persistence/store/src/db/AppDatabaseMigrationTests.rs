use super::*;
use crate::sync::SqlChatSyncStore::tests::{openTestStore, DATABASE_MUTEX};
use crate::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore};
use crate::SqliteStore::{SqliteRow, SqliteRowGet, SqliteValue};
use std::collections::BTreeMap;

const VERSION_27_FIXTURE: &str = include_str!("fixtures/version27-chat-records.sql");

/// Adds measurement provenance to existing databases while leaving historical counts unclassified.
#[test]
fn version32_usage_reports_migrate_as_unknown_and_preserve_legacy_counts() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (_, database) = version27Database("database-v32-reported-usage");
    MIGRATION_27_28(&database).unwrap();
    MIGRATION_28_29(&database).unwrap();
    MIGRATION_29_30(&database).unwrap();
    MIGRATION_30_31(&database).unwrap();
    MIGRATION_31_32(&database).unwrap();
    let before = database.store.queryRows("SELECT id, inputTokens, outputTokens, cachedInputTokens FROM usage_request_records ORDER BY id", Vec::new()).unwrap();
    MIGRATION_32_33(&database).unwrap();
    assert_eq!(database.store.getUserVersion().unwrap(), 33);
    assert_eq!(database.store.queryRows("SELECT id, inputTokens, outputTokens, cachedInputTokens FROM usage_request_records ORDER BY id", Vec::new()).unwrap(), before);
    assert_eq!(database.store.queryScalar::<i64>("SELECT COUNT(*) FROM usage_request_records WHERE reportedUsage IS NOT NULL", Vec::new()).unwrap(), 0);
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
fn version27Database(name: &str) -> (RuntimeStorePaths, Arc<AppDatabase>) {
    let (paths, database, _) = openTestStore(name);
    database.dropAllTables().unwrap();
    database.store.executeBatch(VERSION_27_FIXTURE).unwrap();
    assert_eq!(database.store.getUserVersion().unwrap(), 27);
    (paths, database)
}

/// Returns every table name in a stable order, including SQLite's preserved autoincrement state.
fn tableNames(store: &SqliteStore) -> Vec<String> {
    store
        .queryRows(
            "SELECT name FROM sqlite_master WHERE type='table' ORDER BY name",
            Vec::new(),
        )
        .unwrap()
        .iter()
        .map(|row| row.get("name").unwrap())
        .collect()
}

/// Captures every persisted field of every record instead of checking selected counts or sample fields.
fn tableRows(store: &SqliteStore) -> BTreeMap<String, Vec<SqliteRow>> {
    tableNames(store)
        .into_iter()
        .map(|table| {
            let rows = store
                .queryRows(
                    &format!("SELECT * FROM \"{table}\" ORDER BY rowid"),
                    Vec::new(),
                )
                .unwrap();
            (table, rows)
        })
        .collect()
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
fn schemaDefinitions(store: &SqliteStore) -> BTreeMap<String, Vec<SqliteRow>> {
    let mut definitions = BTreeMap::new();
    for table in tableNames(store) {
        definitions.insert(format!("columns:{table}"), store.queryRows(
            "SELECT name,type,\"notnull\",dflt_value,pk FROM pragma_table_info(?1) ORDER BY name",
            crate::sqliteParams![table.as_str()],
        ).unwrap());
        definitions.insert(format!("foreign-keys:{table}"), store
            .queryRows(&format!("PRAGMA foreign_key_list(\"{table}\")"), Vec::new()).unwrap());
    }
    let mut indexes = store.queryRows("SELECT name,tbl_name,sql FROM sqlite_master WHERE type='index' ORDER BY name", Vec::new()).unwrap();
    for row in &mut indexes {
        for value in &mut row.values {
            if let SqliteValue::Text(sql) = value { *sql = sql.replace("\r\n", "\n"); }
        }
    }
    definitions.insert("indexes".to_string(), indexes);
    definitions
}

/// Removes legacy resurrected rows atomically while retaining deletion history and unrelated chats.
#[test]
fn version28_terminal_chat_migration_rolls_back_and_preserves_source_history() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (_, database) = version27Database("database-v28-terminal-chat");
    MIGRATION_27_28(&database).unwrap();
    database.store.executeBatch("INSERT INTO sync_sql_deletions(opId,ordinal,tableName,chatId) VALUES('v27:1',1,'chats','v27-chat'); INSERT INTO chats(id,title,createdAt,updatedAt) VALUES('live-chat','Keep this',1,1); CREATE TRIGGER reject_lifecycle_migration BEFORE DELETE ON chats BEGIN SELECT RAISE(ABORT,'injected lifecycle failure'); END;").unwrap();
    let before = tableRows(&database.store);
    assert!(MIGRATION_28_29(&database).is_err());
    assert_eq!(database.store.getUserVersion().unwrap(), 28);
    assert_eq!(tableRows(&database.store), before);
    assert!(database.store.queryOne("SELECT 1 FROM sqlite_master WHERE name='index_sync_sql_deletions_chat_lifecycle'", Vec::new()).unwrap().is_none());
    database.store.executeBatch("DROP TRIGGER reject_lifecycle_migration").unwrap();
    MIGRATION_28_29(&database).unwrap();
    assert_eq!(database.store.getUserVersion().unwrap(), 29);
    assert!(database.chatDao().getChatById("v27-chat").unwrap().is_none());
    assert!(database.messageDao().getMessagesForChatAsc("v27-chat", 80).unwrap().is_empty());
    assert!(database.chatDao().getChatById("live-chat").unwrap().is_some());
    assert_eq!(database.store.queryScalar::<i64>("SELECT COUNT(*) FROM sync_sql_deletions WHERE opId='v27:1'", Vec::new()).unwrap(), 2);
    assert!(database.store.queryRows("PRAGMA foreign_key_check", Vec::new()).unwrap().is_empty());
}

/// Proves that opening the actual AppDatabase upgrades all complete records and preserves preferences and file reopen behavior.
#[test]
fn opening_version27_atomically_upgrades_records_and_reopens_current_version() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (paths, old) = version27Database("database-v27-v28");
    let before = tableRows(&old.store);
    let mut expected = expectedVersion28Rows(&before);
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
    let indexes = old
        .store
        .queryRows(
            "SELECT name,tbl_name,sql FROM sqlite_master WHERE type='index' ORDER BY name",
            Vec::new(),
        )
        .unwrap();
    let preferences = PreferencesDataStore::newWithStoragePath(crate::RuntimeStorageHost::defaultRuntimeStorageHost(), paths.current_chat_id_preferences_path());
    let key = stringPreferencesKey("migration-test-pref");
    preferences
        .edit(|values| {
            values.set(&key, "kept-preference".to_string());
        })
        .unwrap();
    AppDatabase::closeDatabase();
    drop(old);
    let database = AppDatabase::getDatabaseWithStorage(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths.clone()).unwrap();
    assert_eq!(database.store.getUserVersion().unwrap(), DATABASE_VERSION);
    expected.insert("usage_reset_watermark".into(), Vec::new());
    expected.insert("tool_result_blobs".into(), Vec::new());
    expected.insert("pending_tool_result_blobs".into(), Vec::new());
    assert_eq!(tableRows(&database.store), expected);
    assert_eq!(
        database
            .store
            .queryRows(
                "SELECT name,tbl_name,sql FROM sqlite_master WHERE type='index' AND name NOT IN ('index_sync_sql_deletions_chat_lifecycle','index_usage_request_records_originNodeId','index_usage_request_records_providerId') AND tbl_name NOT IN ('tool_result_blobs','pending_tool_result_blobs') ORDER BY name",
                Vec::new()
            )
            .unwrap(),
        indexes
    );
    assert!(database
        .store
        .queryRows("PRAGMA foreign_key_check", Vec::new())
        .unwrap()
        .is_empty());
    assert_eq!(
        database
            .store
            .queryScalar::<i32>(
                "SELECT schemaVersion FROM sync_sql_operations WHERE opId='v27:1'",
                Vec::new()
            )
            .unwrap(),
        7
    );
    assert_eq!(
        database
            .store
            .queryScalar::<i32>(
                "SELECT schemaVersion FROM sync_sql_operations WHERE opId='v27:2'",
                Vec::new()
            )
            .unwrap(),
        6
    );
    let chat = database.chatDao().getChatById("v27-chat").unwrap().unwrap();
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
        .getMessageByTimestamp("v27-chat", 42)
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
        .getVariantsForMessage("v27-chat", 42)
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
            .getPartsForChat("v27-chat")
            .unwrap()
            .len(),
        3
    );
    for table in EXTENSION_TABLES {
        let columns = database
            .store
            .queryRows(&format!("PRAGMA table_info({table})"), Vec::new())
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
    let schema = schemaDefinitions(&database.store);
    AppDatabase::closeDatabase();
    drop(database);
    let reopened = AppDatabase::getDatabaseWithStorage(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths).unwrap();
    assert_eq!(reopened.store.getUserVersion().unwrap(), DATABASE_VERSION);
    assert_eq!(tableRows(&reopened.store), expected);
    assert_eq!(schemaDefinitions(&reopened.store), schema);
}

/// Fails at every boundary, including after the version statement, and verifies explicit rollback preserves schema and every row.
#[test]
fn migration_failure_at_every_boundary_preserves_version27_schema_and_all_records() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (_, database) = version27Database("database-v27-rollback");
    let beforeSchema = database
        .store
        .queryRows(
            "SELECT name,sql FROM sqlite_master ORDER BY name",
            Vec::new(),
        )
        .unwrap();
    let beforeRows = tableRows(&database.store);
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
        });
        assert!(
            result.is_err(),
            "Failure boundary {boundary} must not commit"
        );
        assert_eq!(
            database.store.getUserVersion().unwrap(),
            27,
            "boundary {boundary}"
        );
        assert_eq!(
            database
                .store
                .queryRows(
                    "SELECT name,sql FROM sqlite_master ORDER BY name",
                    Vec::new()
                )
                .unwrap(),
            beforeSchema,
            "boundary {boundary}"
        );
        assert_eq!(
            tableRows(&database.store),
            beforeRows,
            "boundary {boundary}"
        );
        assert!(database
            .store
            .queryRows("PRAGMA foreign_key_check", Vec::new())
            .unwrap()
            .is_empty());
    }
}

/// Requires identical columns, defaults, foreign keys and indexes for fresh and migrated current databases.
#[test]
fn fresh_and_migrated_current_version_have_identical_schema() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (_, database) = version27Database("database-v28-schema-parity");
    database.openWithMigrations().unwrap();
    let upgraded = schemaDefinitions(&database.store);
    database.dropAllTables().unwrap();
    database.createAllTables().unwrap();
    database.store.setUserVersion(DATABASE_VERSION).unwrap();
    let fresh = schemaDefinitions(&database.store);
    assert_eq!(fresh.keys().collect::<Vec<_>>(), upgraded.keys().collect::<Vec<_>>());
    for (key, expected) in upgraded { assert_eq!(fresh[&key], expected, "schema entry: {key}"); }
}

/// Upgrade both observed version-29 layouts and preserve existing chat values.
#[test]
fn version29_missing_sidebar_groups_are_restored_without_changing_records() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (_, database) = version27Database("database-v29-missing-group");
    MIGRATION_27_28(&database).unwrap();
    MIGRATION_28_29(&database).unwrap();
    database.store.executeBatch("ALTER TABLE chats DROP COLUMN \"group\"; ALTER TABLE sync_sql_chat_rows DROP COLUMN \"group\"").unwrap();
    let before = tableRows(&database.store);
    MIGRATION_29_30(&database).unwrap();
    assert_eq!(database.store.getUserVersion().unwrap(), 30);
    let mut after = tableRows(&database.store);
    for table in ["chats", "sync_sql_chat_rows"] {
        for row in after.get_mut(table).unwrap() {
            let position = row.columns.iter().position(|name| name == "group").unwrap();
            assert_eq!(row.values.remove(position), SqliteValue::Null);
            row.columns.remove(position);
        }
    }
    assert_eq!(after, before);
    assert!(database.store.queryRows("PRAGMA foreign_key_check", Vec::new()).unwrap().is_empty());
}

#[test]
fn version29_existing_sidebar_groups_survive_upgrade() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (_, database) = version27Database("database-v29-existing-group");
    MIGRATION_27_28(&database).unwrap();
    MIGRATION_28_29(&database).unwrap();
    let before = tableRows(&database.store);
    MIGRATION_29_30(&database).unwrap();
    assert_eq!(database.store.getUserVersion().unwrap(), 30);
    assert_eq!(tableRows(&database.store), before);
    assert_eq!(database.chatDao().getChatById("v27-chat").unwrap().unwrap().group.as_deref(), Some("legacy-sidebar"));
}

#[test]
fn version29_group_migration_rolls_back_when_second_table_is_missing() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (_, database) = version27Database("database-v29-group-rollback");
    MIGRATION_27_28(&database).unwrap();
    MIGRATION_28_29(&database).unwrap();
    database.store.executeBatch("ALTER TABLE chats DROP COLUMN \"group\"; DROP TABLE sync_sql_chat_rows").unwrap();
    let before = tableRows(&database.store);
    assert!(MIGRATION_29_30(&database).is_err());
    assert_eq!(database.store.getUserVersion().unwrap(), 29);
    assert_eq!(tableRows(&database.store), before);
}

#[test]
fn version30_usage_metrics_migration_preserves_rows_and_adds_columns() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (_, database) = version27Database("database-v30-usage-upgrade");
    MIGRATION_27_28(&database).unwrap();
    MIGRATION_28_29(&database).unwrap();
    MIGRATION_29_30(&database).unwrap();
    MIGRATION_30_31(&database).unwrap();
    assert_eq!(database.store.getUserVersion().unwrap(), 31);
    let columns = database
        .store
        .queryRows("PRAGMA table_info(\"usage_request_records\")", Vec::new())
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
    assert!(database.store.queryRows("PRAGMA foreign_key_check", Vec::new()).unwrap().is_empty());
}

/// Preserves telemetry while adding the persistent reset boundary to a version-31 database.
#[test]
fn version31_usage_reset_migration_preserves_existing_rows() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (_, database) = version27Database("database-v31-reset-upgrade");
    MIGRATION_27_28(&database).unwrap();
    MIGRATION_28_29(&database).unwrap();
    MIGRATION_29_30(&database).unwrap();
    MIGRATION_30_31(&database).unwrap();
    let before = tableRows(&database.store);
    MIGRATION_31_32(&database).unwrap();
    assert_eq!(database.store.getUserVersion().unwrap(), 32);
    let mut after = tableRows(&database.store);
    assert!(after.remove("usage_reset_watermark").unwrap().is_empty());
    assert_eq!(after, before);
    assert!(database.store.queryRows("SELECT beforeMs FROM usage_reset_watermark", Vec::new()).unwrap().is_empty());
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

/// A database stamped 33 by a divergent build (usage columns present, no reportedUsage) must
/// converge through the structure-detecting 33→34 migration without losing records.
#[test]
fn version33_divergent_stamp_gains_reported_usage_via_33_34() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (_, database) = version27Database("database-v33-divergent-stamp");
    MIGRATION_27_28(&database).unwrap();
    MIGRATION_28_29(&database).unwrap();
    MIGRATION_29_30(&database).unwrap();
    MIGRATION_30_31(&database).unwrap();
    MIGRATION_31_32(&database).unwrap();
    // Simulate the divergent lineage: stamp 33 without ever adding reportedUsage.
    database.store.execute("PRAGMA user_version = 33", Vec::new()).unwrap();
    let before = database.store.queryRows("SELECT id, inputTokens, outputTokens, cachedInputTokens FROM usage_request_records ORDER BY id", Vec::new()).unwrap();
    MIGRATION_33_34(&database).unwrap();
    assert_eq!(database.store.getUserVersion().unwrap(), 34);
    assert_eq!(database.store.queryRows("SELECT id, inputTokens, outputTokens, cachedInputTokens FROM usage_request_records ORDER BY id", Vec::new()).unwrap(), before);
    assert_eq!(database.store.queryScalar::<i64>("SELECT COUNT(*) FROM usage_request_records WHERE reportedUsage IS NOT NULL", Vec::new()).unwrap(), 0);
}

/// The canonical upstream lineage (32→33 already added reportedUsage) stays intact and idempotent.
#[test]
fn version33_canonical_lineage_passes_33_34_idempotently() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (_, database) = version27Database("database-v33-canonical-lineage");
    MIGRATION_27_28(&database).unwrap();
    MIGRATION_28_29(&database).unwrap();
    MIGRATION_29_30(&database).unwrap();
    MIGRATION_30_31(&database).unwrap();
    MIGRATION_31_32(&database).unwrap();
    MIGRATION_32_33(&database).unwrap();
    let before = database.store.queryRows("SELECT id, reportedUsage FROM usage_request_records ORDER BY id", Vec::new()).unwrap();
    MIGRATION_33_34(&database).unwrap();
    MIGRATION_33_34(&database).unwrap();
    assert_eq!(database.store.getUserVersion().unwrap(), 34);
    assert_eq!(database.store.queryRows("SELECT id, reportedUsage FROM usage_request_records ORDER BY id", Vec::new()).unwrap(), before);
}

/// DB34 files shipped before blob support must gain the additive tables on reopen.
#[test]
fn version34_without_blob_tables_is_reconciled_without_record_changes() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (_, database, _) = openTestStore("database-v34-before-blobs");
    database.store.executeBatch("DROP TABLE pending_tool_result_blobs; DROP TABLE tool_result_blobs").unwrap();
    let mut before = tableRows(&database.store);
    database.openWithMigrations().unwrap();
    before.insert("tool_result_blobs".into(), Vec::new());
    before.insert("pending_tool_result_blobs".into(), Vec::new());
    assert_eq!(tableRows(&database.store), before);
    assert_eq!(database.store.getUserVersion().unwrap(), 34);
}

/// A legacy fork stamped 31 before usage expansion must retain rows and acquire every column.
#[test]
fn legacy_version31_blob_stamp_gets_usage_columns_backfilled() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (_, database) = version27Database("database-legacy31-blob-stamp");
    MIGRATION_27_28(&database).unwrap(); MIGRATION_28_29(&database).unwrap();
    MIGRATION_29_30(&database).unwrap();
    createToolResultBlobTables(database.store()).unwrap();
    database.store.executeBatch("PRAGMA user_version = 31; INSERT INTO tool_result_blobs VALUES ('legacy-chat','legacy-hash',7,1,'payload')").unwrap();
    let before = database.store.queryRows("SELECT id,inputTokens,outputTokens,cachedInputTokens FROM usage_request_records ORDER BY id", Vec::new()).unwrap();
    database.openWithMigrations().unwrap();
    assert_eq!(database.store.getUserVersion().unwrap(), 34);
    assert_eq!(database.store.queryRows("SELECT id,inputTokens,outputTokens,cachedInputTokens FROM usage_request_records ORDER BY id", Vec::new()).unwrap(), before);
    assert_eq!(database.store.queryScalar::<String>("SELECT content FROM tool_result_blobs", Vec::new()).unwrap(), "payload");
    for column in ["cacheWriteTokens", "reasoningTokens", "waitDurationMs", "outputDurationMs", "totalDurationMs", "status", "originNodeId", "providerId", "keyId", "keyFingerprint", "estimatedCost", "currency", "stream", "reportedUsage"] {
        assert!(database.store.queryRows("PRAGMA table_info(usage_request_records)", Vec::new()).unwrap().iter().any(|row| row.get::<_, String>("name").unwrap() == column));
    }
}
