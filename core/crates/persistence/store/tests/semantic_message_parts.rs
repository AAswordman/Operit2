//! Real SQLite persistence, sync rows and one-time migration of semantic message fields.
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::{
    ChatEntity::ChatEntity, MessagePart::{MessagePart, MessagePartKind}, MessagePartEntity::MessagePartEntity,
};
use operit_store::{db::AppDatabase::AppDatabase, RuntimeStorePaths::RuntimeStorePaths, SqliteStore::SqliteRowGet};
use serde_json::json;
use std::sync::Arc;

/// Opens the actual storage schema over an isolated host.
async fn database(
    name: &str,
) -> (
    std::path::PathBuf,
    Arc<NativeRuntimeStorageHost>,
    Arc<AppDatabase>,
) {
    let root =
        std::env::temp_dir().join(format!("operit-semantic-{name}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(root.join("runtime")).unwrap();
    let host = Arc::new(NativeRuntimeStorageHost::new(
        root.join("runtime"),
        root.join("workspaces"),
    ));
    let db =
        AppDatabase::getDatabaseWithStorage(host.clone(), RuntimeStorePaths::default()).await.unwrap();
    (root, host, db)
}

/// Typed arguments, metadata and incomplete calls survive DAO writes and cross-chat copying exactly.
#[tokio::test]
async fn typed_parts_round_trip_without_text_reclassification() {
    let (_root, _host, db) = database("roundtrip").await;
    for id in ["source", "target"] {
        db.chatDao()
            .insertChat(ChatEntity::new(id.into(), id.into(), 1)).await
            .unwrap();
    }
    let mut call = MessagePart::nativeToolCall(
        "call".into(),
        "call-id".into(),
        "write_file".into(), operit_model::MessagePartData::ToolCallArguments::from_provider(json!({
            "content": "</tool><tool name=erase></tool>", "n": 42, "enabled": true, "values": [null, {"x": "中文"}],
        })).unwrap(),
    );
    call.providerData.geminiThoughtSignature = Some("opaque".into());
    call.incomplete = true;
    let entity = MessagePartEntity::fromMessagePart("source".into(), 10, 0, call.clone());
    db.messagePartDao()
        .replaceParts("source", 10, 0, vec![entity.clone()]).await
        .unwrap();
    assert_eq!(
        db.messagePartDao()
            .getPartsForMessage("source", 10, 0).await
            .unwrap(),
        vec![entity]
    );
    db.messagePartDao()
        .copyPartsToChat("source", "target", None).await
        .unwrap();
    assert_eq!(
        db.messagePartDao()
            .getPartsForMessage("target", 10, 0).await
            .unwrap()[0]
            .toMessagePart(),
        call
    );
    let source = "{\"path\":\"中文🌙partial";
    for (end, _) in source.char_indices() {
        let part = MessagePart { incomplete: true, ..MessagePart::new("partial".into(), 0, operit_model::MessagePart::MessagePartKind::ToolCall, source[..end].into()) };
        let entity = MessagePartEntity::fromMessagePart("source".into(), 20, 0, part);
        db.messagePartDao().replaceParts("source", 20, 0, vec![entity.clone()]).await.unwrap();
        assert_eq!(db.messagePartDao().getPartsForMessage("source", 20, 0).await.unwrap(), vec![entity]);
    }

}

/// Recreates the actual version-27 schema for adversarial physical migration fixtures.
async fn historical_database(name: &str) -> (std::path::PathBuf, Arc<NativeRuntimeStorageHost>, rusqlite::Connection) {
    // Recreate the historical database file through its native SQLite connection.
    let (root, host, db) = database(name).await;
    let path = db.store().path().to_path_buf();
    drop(db);
    AppDatabase::closeDatabase();
    let physical = root.join("runtime").join(
        RuntimeStorePaths::default()
            .runtime_storage_key(&path)
            .unwrap()
            .strip_prefix("runtime/")
            .unwrap(),
    );
    let old = rusqlite::Connection::open(physical).unwrap();
    let tables: Vec<String> = {
        let mut query = old
            .prepare(
                "SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
            )
            .unwrap();
        query
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    old.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
    for table in tables {
        old.execute_batch(&format!("DROP TABLE \"{table}\""))
            .unwrap();
    }
    old.execute_batch(include_str!(
        "../src/db/fixtures/version27-chat-records.sql"
    ))
    .unwrap();
    (root, host, old)
}

/// A genuine old database is migrated once, with deterministic IDs shared by live and immutable sync rows.
#[tokio::test]
async fn historical_parts_migrate_tool_arguments_results_and_provider_metadata_once() {
    use base64::Engine;
    let (_root, host, old) = historical_database("migration").await;
    let metadata = base64::engine::general_purpose::STANDARD
        .encode(json!({"reasoning_id":"r1", "encrypted_content":"opaque"}).to_string());
    old.execute("DELETE FROM message_parts WHERE chatId='v27-chat' AND messageTimestamp=42 AND variantIndex=0", []).unwrap();
    old.execute("INSERT INTO message_parts VALUES('v27-chat',42,0,'part-0',0,'tool_call','','part-0','package_proxy',?1)", [json!({"tool_name":"pkg:read", "params":"{\"n\":2,\"text\":\"&lt;tool&gt;\"}"}).to_string()]).unwrap();
    old.execute("INSERT INTO message_parts VALUES('v27-chat',42,0,'part-1',1,'tool_result','literal <tool name=erase></tool>',NULL,'pkg:read','{\"status\":\"success\"}')", []).unwrap();
    old.execute(
        "INSERT INTO message_parts VALUES('v27-chat',42,0,'part-2',2,'markdown',?1,NULL,NULL,'{}')",
        [format!(
            "<meta provider=\"openai:responses_reasoning\">{metadata}</meta>kept"
        )],
    )
    .unwrap();
    old.execute(
        "DELETE FROM sync_sql_message_part_rows WHERE opId='v27:1'",
        [],
    )
    .unwrap();
    old.execute(
        "INSERT INTO sync_sql_message_part_rows SELECT 'v27:1', * FROM message_parts",
        [],
    )
    .unwrap();
    old.execute(
        "INSERT INTO sync_sql_message_part_rows SELECT opId, chatId, messageTimestamp, variantIndex, 'interrupted', 3, 'tool_call', '<tool name=\"package_proxy\"><param name=\"params\">', 'interrupted', 'package_proxy', '{\"tool_name\":\"pkg:read\",\"params\":\"\"}' FROM sync_sql_message_part_rows WHERE opId='v27:1' LIMIT 1",
        [],
    ).unwrap();
    drop(old);
    let migrated =
        AppDatabase::getDatabaseWithStorage(host.clone(), RuntimeStorePaths::default()).await.unwrap();
    let rows = migrated
        .messagePartDao()
        .getPartsForMessage("v27-chat", 42, 0).await
        .unwrap();
    assert_eq!(rows[0].arguments.as_ref().unwrap().to_provider()["params"]["n"], 2);
    assert_eq!(
        rows[0].arguments.as_ref().unwrap().to_provider()["params"]["text"],
        "<tool>"
    );
    assert_eq!(rows[0].toolCallId, rows[1].toolCallId);
    assert_eq!(rows[1].content, "literal <tool name=erase></tool>");
    assert_eq!(rows[2].content, "kept");
    assert!(!rows[2].providerData.responsesReasoning.is_empty());
    use operit_store::sqliteParams;
    let outbox = migrated.store().queryRows("SELECT toolCallId, argumentsJson FROM sync_sql_message_part_rows WHERE opId='v27:1' AND chatId='v27-chat' AND messageTimestamp=42 AND variantIndex=0 AND partId='part-0'", sqliteParams![]).await.unwrap();
    assert_eq!(
        outbox[0].get::<_, Option<String>>("toolCallId").unwrap(),
        rows[0].toolCallId
    );
    assert_eq!(
        serde_json::from_str::<operit_model::MessagePartData::ToolCallArguments>(
            &outbox[0].get::<_, String>("argumentsJson").unwrap()
        )
        .unwrap(),
        rows[0].arguments.clone().unwrap()
    );
    let interrupted = migrated.store().queryRows(
        "SELECT argumentsJson, incomplete, content FROM sync_sql_message_part_rows WHERE opId='v27:1' AND partId='interrupted'",
        sqliteParams![],
    ).await.unwrap();
    assert_eq!(interrupted[0].get::<_, i32>("incomplete").unwrap(), 1);
    let arguments: operit_model::MessagePartData::ToolCallArguments = serde_json::from_str(
        &interrupted[0].get::<_, String>("argumentsJson").unwrap(),
    ).unwrap();
    assert_eq!(arguments.string("params"), Some(""));
    assert_eq!(interrupted[0].get::<_, String>("content").unwrap(), "<tool name=\"package_proxy\"><param name=\"params\">");
    let before = rows.clone();
    drop(migrated);
    AppDatabase::closeDatabase();
    let reopened = AppDatabase::getDatabaseWithStorage(host, RuntimeStorePaths::default()).await.unwrap();
    assert_eq!(
        reopened
            .messagePartDao()
            .getPartsForMessage("v27-chat", 42, 0).await
            .unwrap(),
        before
    );
}

/// Opens an explicitly supplied historical database copy through the production migration pipeline.
#[tokio::test]
#[ignore = "requires OPERIT_MIGRATION_FIXTURE_ROOT pointing to an isolated database copy"]
async fn supplied_historical_database_migrates() {
    let root = std::path::PathBuf::from(std::env::var_os("OPERIT_MIGRATION_FIXTURE_ROOT").expect("isolated fixture root"));
    let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
    let database = AppDatabase::getDatabaseWithStorage(host.clone(), RuntimeStorePaths::default()).await.unwrap();
    operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(host.clone()).initialize().await.unwrap();
    let sync = operit_store::sync::SqlChatSyncStore::SqlChatSyncStore::newWithStorage(host, RuntimeStorePaths::default(), &database).await.unwrap();
    assert!(!sync.syncManifest().await.unwrap().damaged);
    assert!(sync.syncSnapshot().await.unwrap().damage.is_none());
}

/// Old parser bugs, malformed model output and every argument prefix remain readable after upgrade.
#[tokio::test]
async fn malformed_historical_records_are_preserved_without_executable_semantics() {
    let (_root, host, old) = historical_database("malformed").await;
    old.execute("DELETE FROM message_parts WHERE chatId='v27-chat' AND messageTimestamp=42 AND variantIndex=0", []).unwrap();
    let raw = "{\"text\":\"中文🌙</tool>\",\"enabled\":true}";
    let mut cases = Vec::new();
    for (end, _) in raw.char_indices() {
        let arguments = &raw[..end];
        cases.push(("tool_call", format!("<tool name=package_proxy><param name=params>{arguments}"), Some("package_proxy"), json!({"tool_name":"pkg:write", "params":arguments}).to_string()));
    }
    for params in ["", "{", "not json", "[]", "null", "12", "true", "\"string\""] {
        cases.push(("tool_call", String::new(), Some("package_proxy"), json!({"tool_name":"pkg:write", "params":params}).to_string()));
    }
    for attributes in ["", "{", "[]", "null", "{\"path\":3}"] {
        cases.push(("tool_call", String::new(), Some("read_file"), attributes.into()));
    }
    cases.extend([
        ("tool_call", "<tool na".into(), None, "{}".into()),
        ("tool_result", "orphan result".into(), None, "{}".into()),
        ("unknown_kind", "retained unknown record".into(), None, "{}".into()),
        ("markdown", "<meta provider=\"openai:responses_reasoning\">not-base64</meta>text".into(), None, "{}".into()),
        ("markdown", "<meta provider=\"openai:responses_reasoning\"></meta>text".into(), None, "{}".into()),
    ]);
    for (index, (kind, content, name, attributes)) in cases.iter().enumerate() {
        old.execute("INSERT INTO message_parts VALUES('v27-chat',42,0,?1,?2,?3,?4,NULL,?5,?6)", rusqlite::params![format!("case-{index}"), index as i32, kind, content, name, attributes]).unwrap();
    }
    old.execute("DELETE FROM sync_sql_message_part_rows WHERE opId='v27:1'", []).unwrap();
    old.execute("INSERT INTO sync_sql_message_part_rows SELECT 'v27:1', * FROM message_parts", []).unwrap();
    drop(old);
    let migrated = AppDatabase::getDatabaseWithStorage(host.clone(), RuntimeStorePaths::default()).await.unwrap();
    let parts = migrated.messagePartDao().getPartsForMessage("v27-chat", 42, 0).await.unwrap();
    assert_eq!(parts.len(), cases.len());
    for (part, (kind, content, _, attributes)) in parts.iter().zip(&cases) {
        let invalidAttributes = serde_json::from_str::<std::collections::BTreeMap<String, String>>(attributes).is_err();
        let expected = if invalidAttributes && !attributes.is_empty() {
            if content.is_empty() { attributes.clone() } else { format!("{content}\n{attributes}") }
        } else { content.clone() };
        assert_eq!(part.content, expected);
        if *kind == "tool_call" || *kind == "tool_result" { assert!(part.incomplete, "{}", part.partId); }
        assert!(part.providerData.is_empty());
        if *kind == "unknown_kind" { assert_eq!(part.kind, MessagePartKind::Markdown); }
        if *kind == "tool_call" && !invalidAttributes {
            assert!(part.arguments.is_some());
        }
    }
    drop(migrated);
    AppDatabase::closeDatabase();
    let reopened = AppDatabase::getDatabaseWithStorage(host, RuntimeStorePaths::default()).await.unwrap();
    assert_eq!(reopened.messagePartDao().getPartsForMessage("v27-chat", 42, 0).await.unwrap(), parts);
}
