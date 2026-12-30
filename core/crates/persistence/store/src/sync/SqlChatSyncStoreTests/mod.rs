#![cfg(test)]
use super::*;

use std::fs;
use std::sync::{Arc, Mutex};

use crate::db::AppDatabase::DATABASE_VERSION;
use crate::sqliteParams;
use crate::RuntimeStorageHost::{setDefaultRuntimeSqliteHost, setDefaultRuntimeStorageHost};

use operit_util::RuntimeStorageLayout::WORKSPACE_DIR_PATH;

use operit_host_native_storage::NativeRuntimeStorageHost;

pub(crate) static DATABASE_MUTEX: Mutex<()> = Mutex::new(());

/// Gives each replica its own Host roots while all production paths remain virtual.
fn testPaths(name: &str) -> RuntimeStorePaths {
    let root = std::env::temp_dir().join(format!("operit2-sql-sync-{name}-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).unwrap();
    let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join(WORKSPACE_DIR_PATH)));
    setDefaultRuntimeStorageHost(host.clone());
    setDefaultRuntimeSqliteHost(host);
    RuntimeStorePaths::default()
}

/// Opens an isolated database through the shared runtime host test fixture.
pub(crate) fn openTestStore(name: &str) -> (RuntimeStorePaths, Arc<AppDatabase>, SqlChatSyncStore) {
    AppDatabase::closeDatabase();
    let paths = testPaths(name);
    crate::CoreNodeIdentityStore::CoreNodeIdentityStore::new(crate::RuntimeStorageHost::defaultRuntimeStorageHost()).initialize().unwrap();
    let database = AppDatabase::getDatabaseWithStorage(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths.clone()).unwrap();
    let syncStore = SqlChatSyncStore::newWithStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost(), paths.clone(), &database).unwrap();
    (paths, database, syncStore)
}

/// The same group stays immutable across rotations; changed and deleted groups do not leak.
#[test]
fn transaction_retention_chat_block_reuse() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (_, db, source) = openTestStore("retention-blocks");
    insertChatMessage(&db, "keep", 100, "first");
    source.recordChatMetadata("keep").unwrap();
    let peer = source.receipt().unwrap();
    let cutoff: i64 = db.store().queryScalar("SELECT MAX(createdAt) FROM sync_sql_operations", vec![]).unwrap();
    insertChatMessage(&db, "recent", 200, "second");
    source.recordChatMetadata("recent").unwrap();
    db.store().execute("UPDATE sync_sql_operations SET createdAt=?1 WHERE sequence=2", sqliteParams![cutoff+1]).unwrap();
    assert!(source.sealExpiredTransactions(cutoff).unwrap());
    let page = source.operationsSince(&peer, &[], 10).unwrap();
    let init = page.iter().find(|op| op.isSqlInitialization()).unwrap();
    assert!(page.iter().any(|op| op.entityId == "recent"));
    assert_eq!(source.operationIdsSince(&peer, &[]).unwrap(), page.iter().map(|op| op.opId.clone()).collect());
    assert!(source.sealExpiredTransactions(cutoff+1).unwrap());
    assert_eq!(crate::Transaction::compaction::initialization_identity(db.store()).unwrap().unwrap().0, init.opId);
    let refs = |chat: &str| db.store().queryScalar::<String>("SELECT group_concat(refs) FROM (SELECT refs FROM _operit_chat_blocks WHERE chat=?1 ORDER BY slot)", sqliteParams![chat]).unwrap();
    let keep = refs("keep");
    let changed = refs("recent");
    db.store().execute("UPDATE message_parts SET content='updated' WHERE chatId='recent'",vec![]).unwrap();
    source.recordChatMetadata("recent").unwrap();
    assert!(!db.store().transaction(|tx| crate::Transaction::chat_blocks::current(tx, init)).unwrap());
    assert!(source.sealExpiredTransactions(i64::MAX).unwrap());
    assert_eq!(keep, refs("keep"));
    assert_ne!(changed, refs("recent"));
    let next = source.dataset().initialization().unwrap().unwrap();
    assert_ne!(next.opId, init.opId);
    assert_eq!(source.files.readSqlInitialization(&next).unwrap().data, source.syncSnapshot().unwrap().data);
    let mut forged = next.clone();
    forged.payload["blocks"][0]["size"] = serde_json::json!(1);
    assert!(RuntimeFileSyncStore::chatBlockReferences(&forged).is_err());
    db.store().execute("DELETE FROM message_parts WHERE chatId='recent'",vec![]).unwrap();
    source.recordChatMetadata("recent").unwrap();
    assert!(source.sealExpiredTransactions(i64::MAX).unwrap());
    let last = source.dataset().initialization().unwrap().unwrap();
    let decoded = source.files.readSqlInitialization(&last).unwrap();
    assert_eq!(decoded.data, source.syncSnapshot().unwrap().data);

    // V2 carried the same rows with a literal ID set in the metadata blob.
    let mut legacy = decoded.clone();
    legacy.data.sql = None;
    let mut v2 = last;
    v2.schemaVersion = 2;
    v2.payload["metadata"] = serde_json::json!(source.files.storeJsonBlob(&legacy).unwrap());
    let hash = crate::Transaction::digest(&("chat-blocks-v2", crate::Transaction::CanonicalValue(&v2.payload))).unwrap();
    v2.originDeviceId = format!("~init:{hash}");
    v2.opId = format!("~init:{hash}:1");
    assert_eq!(source.files.readSqlInitialization(&v2).unwrap(), decoded);
}

/// An isolated SQLite backup has no external carriers, including for unchanged hours.
#[test]
fn transaction_retention_chat_restore_rebuilds_missing_blocks() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (_, db, source) = openTestStore("retention-restore");
    insertChatMessage(&db, "saved", 7_200_000, "preserved");
    source.recordChatMetadata("saved").unwrap();
    assert!(source.sealExpiredTransactions(i64::MAX).unwrap());
    let old = source.dataset().initialization().unwrap().unwrap();
    let host = crate::RuntimeStorageHost::defaultRuntimeStorageHost();
    for blob in RuntimeFileSyncStore::chatBlockReferences(&old).unwrap().unwrap() {
        host.delete(&source.files.blobStoragePath(&blob).unwrap(), false).unwrap();
    }
    source.recordChatMetadata("saved").unwrap();
    assert!(source.prepareRetention(i64::MAX).is_err());
    assert_eq!(source.dataset().initialization().unwrap().unwrap(), old);
    assert_eq!(db.store().queryScalar::<i64>("SELECT count(*) FROM _operit_chat_live", vec![]).unwrap(), 1);

    source.establishRestoreBaseline(None).unwrap();
    source.recordChatMetadata("saved").unwrap();
    assert!(source.sealExpiredTransactions(i64::MAX).unwrap());
    let op = source.dataset().initialization().unwrap().unwrap();
    assert_eq!(source.files.readSqlInitialization(&op).unwrap().data, source.syncSnapshot().unwrap().data);
}

/// A prepared generation cannot retire a concurrent edit, and no delivery lock is needed to build it.
#[tokio::test]
async fn transaction_retention_chat_rechecks_after_delivery() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (_, db, source) = openTestStore("retention-concurrent");
    insertChatMessage(&db, "active", 100, "first");
    source.recordChatMetadata("active").unwrap();
    let journal = &source.syncOperationStore;
    let _maintenance = journal.tryRetention().unwrap();
    assert!(journal.tryRetention().is_none());
    let delivery = journal.lockApplication().await;
    let seal = source.prepareRetention(i64::MAX).unwrap().unwrap();
    insertChatMessage(&db, "late", 200, "second");
    source.recordChatMetadata("late").unwrap();
    drop(delivery);
    let _commit = journal.lockApplication().await;
    assert!(!seal.commit().unwrap());
    assert!(source.dataset().initialization().unwrap().is_none());
    assert_eq!(db.store().queryScalar::<i64>("SELECT count(*) FROM _operit_chat_live", vec![]).unwrap(), 2);
}

/// A queued body stays invisible after reopening, and idle collection preserves the receipt.
#[test]
fn transaction_retention_chat_reclaim_after_reopen() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (paths, db, source) = openTestStore("retention-reclaim");
    insertChatMessage(&db, "saved", 100, "value");
    source.recordChatSnapshot("saved").unwrap();
    let original = source.operationsSince(&SyncClock::empty(), &[], 100).unwrap();
    assert!(source.sealExpiredTransactions(i64::MAX).unwrap());
    let receipt = source.receipt().unwrap();
    let queued = || db.store().queryScalar::<i64>("SELECT count(*) FROM _operit_chat_reclaim",vec![]).unwrap();
    let lease = db.store().beginChatExecution("saved").unwrap();
    db.store().chat_maintenance().reclaim().unwrap();
    assert!(queued() > 0);
    drop(lease);
    drop(source);
    drop(db);
    AppDatabase::closeDatabase();
    let db = AppDatabase::getDatabaseWithStorage(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths.clone()).unwrap();
    let source = SqlChatSyncStore::newWithStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost(), paths, &db).unwrap();
    source.applyOperations(&original).unwrap();
    assert!(!source.sealExpiredTransactions(i64::MAX).unwrap());
    let page = source.operationsSince(&SyncClock::empty(), &[], 100).unwrap();
    assert_eq!(page.len(), 1);
    assert!(page[0].isSqlInitialization());
    assert!(sqlOperationCount(&db) > 0);
    db.store().chat_maintenance().reclaim().unwrap();
    assert_eq!(sqlOperationCount(&db), 0);
    assert_eq!(db.store().queryScalar::<i64>("SELECT count(*) FROM _operit_chat_reclaim",vec![]).unwrap(), 0);
    assert_eq!(source.receipt().unwrap(), receipt);
    assert_eq!(db.messagePartDao().getPartsForMessage("saved", 100, 0).unwrap()[0].content, "value");
}

/// Expired chat payloads become an initialization; unsent edits from an offline peer survive it.
#[test]
fn transaction_retention_chat_initialization_keeps_offline_edits() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (_, db, source) = openTestStore("retention-source");
    insertChatMessage(&db, "online", 100, "old");
    source.recordChatSnapshot("online").unwrap();
    let before = source.operationsSince(&SyncClock::empty(), &[], 100).unwrap();
    let time = before.iter().map(|op| op.createdAt).min().unwrap();
    assert!(!source.sealExpiredTransactions(time-1).unwrap());
    assert!(source.sealExpiredTransactions(time).unwrap());
    assert!(!source.sealExpiredTransactions(time).unwrap());
    let page = source.operationsSince(&SyncClock::empty(), &[], 100).unwrap();
    assert!(page.iter().any(SyncOperation::isSqlInitialization));
    let retired = before.iter().find(|op| op.createdAt == time).unwrap();
    assert!(!page.iter().any(|op| op.opId == retired.opId));
    assert!(!source.operationIdsSince(&SyncClock::empty(), &[]).unwrap().contains(&retired.opId));
    let (_, peer_db, peer) = openTestStore("retention-peer");
    insertChatMessage(&peer_db, "offline", 200, "unsent");
    peer.recordChatSnapshot("offline").unwrap();
    let wire = source.files.prepareTransactionForTransport(page.iter().find(|op|op.isSqlInitialization()).unwrap().clone()).unwrap();
    assert_eq!(wire.schemaVersion, 3);
    let blocks = RuntimeFileSyncStore::chatBlockReferences(&wire).unwrap().unwrap();
    assert!(peer.applyOperation(&wire).is_err());
    for block in blocks {
        peer.files.writeBlob(&block, &source.files.readBlob(&block).unwrap()).unwrap();
    }
    peer.applyOperations(&page).unwrap();
    for id in ["online", "offline"] {
        assert!(peer.store.queryOne("SELECT 1 FROM chats WHERE id=?1", sqliteParams![id]).unwrap().is_some());
    }
}

fn chat(chatId: &str) -> ChatEntity {
    ChatEntity::new(chatId.to_string(), "New Chat".to_string(), 1_000)
}

fn message(chatId: &str, timestamp: i64, content: &str) -> MessageEntity {
    MessageEntity {
        messageId: 0,
        chatId: chatId.to_string(),
        sender: "ai".to_string(),
        timestamp,
        orderIndex: 0,
        roleName: String::new(),
        pluginExtensions: BTreeMap::new(),
        selectedVariantIndex: 0,
        provider: "test-provider".to_string(),
        modelName: "test-model".to_string(),
        inputTokens: 0,
        outputTokens: 0,
        cachedInputTokens: 0,
        sentAt: 0,
        outputDurationMs: 0,
        waitDurationMs: 0,
        completedAt: 0,
        completedExecutionGeneration: 0,
        displayMode: "NORMAL".to_string(),
        isFavorite: false,
    }
}

/// Builds the markdown part row used by the sync fixtures.
fn messagePart(chatId: &str, timestamp: i64, content: &str) -> MessagePartEntity {
    MessagePartEntity::fromMessagePart(
        chatId.to_string(),
        timestamp,
        0,
        operit_model::MessagePart::MessagePart::markdown(
            "part-0".to_string(),
            0,
            content.to_string(),
        ),
    )
}

/// A conflict beyond the first SQL batch rolls back the complete message replacement.
#[test]
fn batched_parts_preserve_content_and_roll_back_late_conflicts() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (_paths, database, _store) = openTestStore("batched-parts");
    insertChatMessage(&database, "batched-chat", 100, "original");
    let parts = (0..130).map(|index| {
        let mut part = messagePart("batched-chat", 100, &format!("中文\n\"part {index}"));
        part.partId = format!("part-{index}");
        part.sequence = index;
        part
    }).collect::<Vec<_>>();
    database.store().transaction(|tx| replacePartRows(tx, &parts)).unwrap();
    let before = database.store().queryRows("SELECT * FROM message_parts ORDER BY sequence", vec![]).unwrap();
    assert_eq!(before.len(), 130);
    for (row, part) in before.iter().zip(&parts) {
        assert_eq!(row.get::<_, String>("content").unwrap(), part.content);
        assert_eq!(row.get::<_, String>("partId").unwrap(), part.partId);
    }
    let mut invalid = parts.clone();
    invalid.push(parts[0].clone());
    assert!(database.store().transaction(|tx| replacePartRows(tx, &invalid)).is_err());
    let after = database.store().queryRows("SELECT * FROM message_parts ORDER BY sequence", vec![]).unwrap();
    assert_eq!(before, after);
}

/// Inserts a fixture message and its canonical markdown part without replacing its parent chat.
fn insertChatMessage(database: &AppDatabase, chatId: &str, timestamp: i64, content: &str) -> i64 {
    if database.chatDao().getChatById(chatId).unwrap().is_none() {
        database.chatDao().insertChat(chat(chatId)).unwrap();
    }
    let messageId = database
        .messageDao()
        .insertMessage(message(chatId, timestamp, content))
        .unwrap();
    database
        .messagePartDao()
        .replaceParts(
            chatId,
            timestamp,
            0,
            vec![messagePart(chatId, timestamp, content)],
        )
        .unwrap();
    messageId
}

/// Sparse, retired and legacy IDs must produce the same CAS evidence as a full snapshot.
#[test]
fn indexed_chat_manifest_tracks_receipts_and_retirement() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (_, db, chat) = openTestStore("receipt-index");
    for seq in [1, 3, 2, 5] { chat.applyOperation(&upsertOperation(seq, "hello")).unwrap(); }
    let receipt = chat.receipt().unwrap();
    assert_eq!(receipt.ranges["remote-sql"], [[1, 3], [5, 5]]);
    let store = db.store();
    assert_eq!(store.queryScalar::<i64>("SELECT count(*) FROM _operit_receipt_ranges", vec![]).unwrap(), 2);
    let before = chat.syncManifest().unwrap();
    assert_eq!(before.token, chat.syncSnapshot().unwrap().token().unwrap());
    store.executeBatch("INSERT INTO _operit_compacted VALUES('legacy-op','older',8,1,'',1);
        DELETE FROM _operit_compacted WHERE id='remote-sql:2';").unwrap();
    let receipt = chat.receipt().unwrap();
    assert_eq!(receipt.ranges["remote-sql"], [[1, 1], [3, 3], [5, 5]]);
    assert_eq!(receipt.ranges["older"], [[8, 8]]);
    let after = chat.syncManifest().unwrap();
    assert_ne!(after.token, before.token);
    assert_eq!(after.token, chat.syncSnapshot().unwrap().token().unwrap());
    assert_eq!(after.revision, before.revision);
}

/// Retired outbox rows are obsolete. Damage to a live original is a hard export error.
#[test]
fn planned_chat_export_distinguishes_retirement_from_corruption() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (_, db, chat) = openTestStore("planned-retirement");
    insertChatMessage(&db, "active", 1, "first");
    chat.recordChatSnapshot("active").unwrap();
    let plan = || chat.planOperationsSince(&SyncReceipt::default(), &[], 10).unwrap();
    let read = |entries| crate::SyncOperationStore::readPlannedSyncOperations(entries, 10, usize::MAX, Ok).unwrap();
    let earlier = plan();
    assert_eq!(earlier.len(), 1);
    chat.recordChatSnapshot("active").unwrap();
    assert_eq!(read(earlier), (vec![], vec![]));
    let (page, errors) = read(plan());
    assert!(errors.is_empty());
    assert_eq!(page.len(), 1);
    db.store().executeBatch("UPDATE sync_sql_message_part_rows SET content='tampered'").unwrap();
    let (page, errors) = read(plan());
    assert!(page.is_empty());
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains("fingerprint"), "{errors:?}");
}

/// A correction must not delete matching rows or cascade through an updated parent.
#[test]
fn chat_partition_repair_keeps_shared_rows_and_checks_the_root() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (paths, db, chat) = openTestStore("partition-repair");
    insertChatMessage(&db, "shared", 100, &"x".repeat(128 * 1024));
    insertChatMessage(&db, "shared", 200, "missing");
    let authority = chat.syncManifest().unwrap();
    let original = chat.syncSnapshot().unwrap();
    db.store().executeBatch("DELETE FROM message_parts WHERE messageTimestamp=200;
        UPDATE chats SET title='a';
        CREATE TRIGGER protect_shared BEFORE DELETE ON message_parts WHEN OLD.messageTimestamp=100
        BEGIN SELECT RAISE(ABORT,'shared row was deleted'); END;").unwrap();
    let before = chat.syncManifest().unwrap();
    let (_, partitions, _) = chat.chatPartitions(&before.token, None).unwrap();
    let mut delta = original.clone();
    delta.covered.insert("previous:1".into());
    let plan = delta.retain_changed_partitions(&partitions).unwrap();
    assert!(serde_json::to_vec(&delta).unwrap().len() < 16384);
    assert!(!chat.repairChatPartitions(&authority.token, &delta, &plan).unwrap());
    let mut invalid = serde_json::to_value(&plan).unwrap();
    invalid["root"] = serde_json::json!("invalid");
    assert!(chat.repairChatPartitions(&before.token, &delta, &serde_json::from_value(invalid).unwrap()).is_err());
    assert_eq!(chat.syncManifest().unwrap().token, before.token);
    assert!(chat.repairChatPartitions(&before.token, &delta, &plan).unwrap());
    assert_eq!(chat.syncManifest().unwrap().digest, authority.digest);
    assert!(crate::Transaction::compaction::initialization_identity(db.store()).unwrap().is_none());
    let mut peer = SyncReceipt::default();
    peer.observe("previous", 1);
    assert!(chat.operationIdsSince(&peer, &[]).unwrap().is_empty());
    assert!(crate::Transaction::compaction::initialization_identity(db.store()).unwrap().is_none());
    db.store().executeBatch("UPDATE chats SET title='later'; UPDATE chats SET title='latest';
        DELETE FROM message_parts WHERE messageTimestamp=200").unwrap();
    insertChatMessage(&db, "new", 300, "not part of the correction");
    drop(chat);
    drop(db);
    AppDatabase::closeDatabase();
    let db = AppDatabase::getDatabaseWithStorage(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths.clone()).unwrap();
    let chat = SqlChatSyncStore::newWithStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost(), paths, &db).unwrap();
    let sealed = chat.operationsSince(&SyncClock::empty(), &[], 1).unwrap().remove(0);
    assert!(db.store().queryOne("SELECT 1 FROM sqlite_master WHERE name GLOB '_operit_frozen_*'", vec![]).unwrap().is_none());
    assert_eq!(chat.files.readSqlInitialization(&sealed).unwrap().data, original.data);
}

/// Canonical in-memory payloads must match the historical SQL outbox fingerprint exactly.
#[test]
fn canonical_payload_matches_persisted_outbox_for_shuffled_rows_and_local_ids() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_paths,database,_) = openTestStore("canonical-outbox");
    let mut payload = ChatSyncPayload::default();
    for id in ["z-chat","a-chat"] {
        payload.chatRows.push(chat(id));
        for time in [200,100] {
            let mut row = message(id,time,"content");
            row.messageId = 123;
            payload.messageRows.push(row);
            for (index,part_id) in ["z-part","a-part"].into_iter().enumerate() {
                let mut part = messagePart(id,time,"content");
                part.partId = part_id.into();
                part.sequence = index as i32;
                payload.partRows.push(part);
            }
        }
    }
    let operation = upsertOperation(1,"unused");
    database.store().transaction(|tx| {
        insertOperation(tx,&operation,payload.clone())?;
        let stored = readPayload(&mut |sql,params|tx.queryRows(sql,params),&operation.opId)?;
        assert_eq!(payload.canonical(),stored);
        let row = tx.queryOne("SELECT fingerprint FROM _operit_compacted WHERE id=?1",sqliteParams![operation.opId])?.unwrap();
        assert_eq!(row.get::<_,String>(0)?,crate::Transaction::operation_digest(&operation.with_payload(serde_json::to_value(stored).unwrap())).unwrap());
        Ok(())
    }).unwrap();
    AppDatabase::closeDatabase();
}

/// Replaces the markdown part used by one sync fixture message.
fn updateMessagePart(database: &AppDatabase, chatId: &str, timestamp: i64, content: String) {
    database
        .messagePartDao()
        .replaceParts(
            chatId,
            timestamp,
            0,
            vec![messagePart(chatId, timestamp, &content)],
        )
        .unwrap();
}

fn exportedPayload(operation: &SyncOperation) -> ChatSyncPayload {
    serde_json::from_value(operation.payload.clone()).unwrap()
}

fn sqlOperationCount(database: &AppDatabase) -> i64 {
    database
        .store()
        .queryScalar("SELECT COUNT(*) FROM sync_sql_operations", sqliteParams![])
        .unwrap()
}

fn sqlMessageRowCount(database: &AppDatabase) -> i64 {
    database
        .store()
        .queryScalar(
            "SELECT COUNT(*) FROM sync_sql_message_rows",
            sqliteParams![],
        )
        .unwrap()
}

/// Builds a current schema sync operation for merge and ordering fixtures.
fn upsertOperation(sequence: i64, content: &str) -> SyncOperation {
    let payload = ChatSyncPayload {
        chatRows: vec![chat("chat-remote")],
        messageRows: vec![message("chat-remote", 2_000, content)],
        partRows: vec![messagePart("chat-remote", 2_000, content)],
        variantRows: Vec::new(),
        deletions: Vec::new(),
    };
    SyncOperation {
        opId: format!("remote-sql:{sequence}"),
        originDeviceId: "remote-sql".to_string(),
        sequence,
        domain: CHAT_SYNC_DOMAIN.to_string(),
        entityType: "message".to_string(),
        entityId: "chat-remote:2000".to_string(),
        operation: "upsert".to_string(),
        semantics: SyncOperationSemantics::EntityState,
        payload: serde_json::to_value(payload).unwrap(),
        createdAt: sequence,
        schemaVersion: CHAT_SYNC_OPERATION_SCHEMA_VERSION,
    }
}

/// Produces the incident-sized input without allocating its body in the test process.
#[test]
#[ignore = "writes a 208 MiB blob and two SQL copies"]
fn incident_sized_chat_stream_and_replay() {
    use crate::RuntimeFileSyncStore::RuntimeFileSyncStore;
    struct Parts;
    impl Serialize for Parts {
        /// Emits canonical, ordered rows one at a time.
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            use serde::ser::SerializeSeq;
            let mut rows = serializer.serialize_seq(Some(78361))?;
            let mut part = messagePart("chat-remote", 0, &"x".repeat(2340));
            for index in 0..78361 {
                part.messageTimestamp = 1 + index * 1273 / 78361;
                part.sequence = index as i32;
                part.partId = format!("part-{index}");
                rows.serialize_element(&crate::Transaction::CanonicalValue(&serde_json::to_value(&part).unwrap()))?;
            }
            rows.end()
        }
    }
    #[derive(Serialize)]
    struct Body {
        chatRows: serde_json::Value, deletions: Vec<ChatSyncDeletion>, messageRows: serde_json::Value,
        partRows: Parts, variantRows: Vec<MessageVariantEntity>,
    }
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (paths, database, store) = openTestStore("incident-stream");
    let files = RuntimeFileSyncStore::new(crate::RuntimeStorageHost::defaultRuntimeStorageHost(), crate::RuntimeStorageHost::runtimeStoragePath(&paths.sync_dir()));
    let mut wire = upsertOperation(1, "");
    wire.entityId = "chat-remote".into();
    wire.entityType = "chat".into();
    wire.semantics = SyncOperationSemantics::Transaction;
    let mut chats = serde_json::json!([chat("chat-remote")]);
    let mut messages = serde_json::to_value((1..=1273).map(|time| message("chat-remote", time, "")).collect::<Vec<_>>()).unwrap();
    chats.sort_all_objects();
    messages.sort_all_objects();
    let reference = files.storeJsonBlob(&wire.with_payload(Body {
        chatRows: chats, deletions: vec![], variantRows: vec![], partRows: Parts,
        messageRows: messages,
    })).unwrap();
    eprintln!("chat blob bytes={}", reference.size);
    wire.payload = serde_json::json!({"transactionBlob": reference});
    let incoming = SqlChatSyncStore::hydrateTransaction(&files, wire).unwrap();
    store.applyOperation(&incoming).unwrap();
    eprintln!("committed");
    for _ in 0..50 { store.applyOperation(&incoming).unwrap(); }
    let planned = store.planOperationsSince(&SyncClock::empty(), &[], 10).unwrap().remove(0);
    assert_eq!((planned.read)(std::slice::from_ref(&planned.id)).unwrap(), Some(incoming.clone()));
    assert_eq!(sqlOperationCount(&database), 1);
    assert_eq!(database.store().queryScalar::<i64>("SELECT COUNT(*) FROM message_parts", vec![]).unwrap(), 78361);
    assert_eq!(database.store().queryScalar::<i64>("SELECT COUNT(*) FROM messages", vec![]).unwrap(), 1273);
}

/// A full chat travels through the journal as a reference, including retries.
#[test]
fn memory_regression_chat_blob_is_bounded_and_atomic() {
    use crate::RuntimeFileSyncStore::RuntimeFileSyncStore;
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (paths, database, store) = openTestStore("chat-stream");
    let host = crate::RuntimeStorageHost::defaultRuntimeStorageHost();
    let files = RuntimeFileSyncStore::new(host.clone(), crate::RuntimeStorageHost::runtimeStoragePath(&paths.sync_dir()));
    let mut original = upsertOperation(1, "");
    original.entityType = "chat".into();
    original.entityId = "chat-remote".into();
    original.semantics = SyncOperationSemantics::Transaction;
    let mut rows = Vec::new();
    for index in 0..193 {
        let mut part = messagePart("chat-remote", 2000, &"文".repeat(1024));
        part.sequence = index;
        part.partId = format!("part-{index}");
        rows.push(part);
    }
    original.payload["partRows"] = serde_json::to_value(rows).unwrap();
    let wire = files.prepareTransactionForTransport(original.clone()).unwrap();
    assert_eq!(files.hydrateTransaction(wire.clone()).unwrap(), original);
    let incoming = SqlChatSyncStore::hydrateTransaction(&files, wire.clone()).unwrap();
    assert!(serde_json::to_vec(&incoming).unwrap().len() < 1024);
    let mut forged = incoming.clone();
    forged.createdAt += 1;
    assert!(store.applyOperation(&forged).is_err());
    let reference = RuntimeFileSyncStore::requiredBlob(&wire).unwrap().unwrap();
    let bytes = files.readBlob(&reference).unwrap();
    let path = files.blobStoragePath(&reference).unwrap();
    host.writeBytes(&path, &bytes[..bytes.len()-2]).unwrap();
    assert!(store.applyOperation(&incoming).is_err());
    assert_eq!(sqlOperationCount(&database), 0);
    assert_eq!(database.store().queryScalar::<i64>("SELECT COUNT(*) FROM sync_sql_message_part_rows", vec![]).unwrap(), 0);
    files.writeBlob(&reference, &bytes).unwrap();
    store.applyOperation(&incoming).unwrap();
    store.applyOperation(&incoming).unwrap();
    assert_eq!(store.operationsSince(&SyncClock::empty(), &[], 10).unwrap(), vec![original]);
    let planned = store.planOperationsSince(&SyncClock::empty(), &[], 10).unwrap().remove(0);
    assert_eq!((planned.read)(std::slice::from_ref(&planned.id)).unwrap(), Some(incoming.clone()));
    assert_eq!(database.store().queryScalar::<i64>("SELECT COUNT(*) FROM message_parts", vec![]).unwrap(), 193);
    assert!(store.applyOperation(&forged).is_err());
    let mut large = upsertOperation(2, &"x".repeat(9 * 1024 * 1024));
    large.entityType = "chat".into();
    large.entityId = "chat-remote".into();
    large.semantics = SyncOperationSemantics::Transaction;
    large.payload["chatRows"][0]["title"] = serde_json::Value::String("t".repeat(17 * 1024 * 1024));
    let wire = files.prepareTransactionForTransport(large).unwrap();
    store.applyOperation(&wire).unwrap();
    assert_eq!(database.messagePartDao().getPartsForMessage("chat-remote", 2000, 0).unwrap()[0].content.len(), 9 * 1024 * 1024);
}

/// A chat operation larger than the Link ceiling remains atomic and idempotent through blob transport.
#[test]
fn large_chat_operation_round_trips_without_advancing_receipts_on_missing_blobs() {
    use crate::RuntimeFileSyncStore::RuntimeFileSyncStore;
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_, database, store) = openTestStore("large-chat-transport");
    let host = crate::RuntimeStorageHost::defaultRuntimeStorageHost();
    let source = RuntimeFileSyncStore::new(host.clone(), "runtime/sync/large-source");
    let target = RuntimeFileSyncStore::new(host, "runtime/sync/large-target");
    let content = "x".repeat(5 * 1024 * 1024);
    let original = upsertOperation(1, &content);
    let wire = source.prepareTransactionForTransport(original.clone()).unwrap();
    assert!(serde_json::to_vec(&wire).unwrap().len() < 1024);
    let before = store.receipt().unwrap();
    assert!(target.hydrateTransaction(wire.clone()).is_err());
    assert_eq!(store.receipt().unwrap(), before);
    assert!(database.chatDao().getChatById("chat-remote").unwrap().is_none());
    let reference = RuntimeFileSyncStore::requiredBlob(&wire).unwrap().unwrap();
    target.writeBlob(&reference, &source.readBlob(&reference).unwrap()).unwrap();
    let restored = target.hydrateTransaction(wire).unwrap();
    assert_eq!(restored, original);
    store.applyOperation(&restored).unwrap();
    store.applyOperation(&restored).unwrap();
    assert_eq!(database.messagePartDao().getPartsForMessage("chat-remote", 2_000, 0).unwrap()[0].content, content);
    assert!(store.receipt().unwrap().containsSequence(&original.originDeviceId, original.sequence));
    assert_eq!(sqlOperationCount(&database), 1);
}

/// Rejoining replicas converge on deletion despite old snapshots, in-flight replies and repeated delivery.
#[test]
fn chat_deletion_survives_rejoin_and_late_writes_on_three_replicas() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_aPaths, aDatabase, a) = openTestStore("delete-rejoin-a");
    insertChatMessage(&aDatabase, "deleted-chat", 100, "original");
    a.recordChatSnapshot("deleted-chat").unwrap();
    let initial = a.operationsSince(&SyncClock::empty(), &[], 100).unwrap();
    let (_bPaths, bDatabase, b) = openTestStore("delete-rejoin-b");
    for operation in &initial { b.applyOperation(operation).unwrap(); }

    // B keeps executing while A is disconnected and deletes its own copy.
    assert!(a.deleteChat("deleted-chat").unwrap());
    let count = sqlOperationCount(&aDatabase);
    assert!(a.deleteChat("deleted-chat").unwrap());
    assert_eq!(sqlOperationCount(&aDatabase), count, "retry must reuse the durable deletion fact");
    let deletion = a.operationsSince(&SyncClock::empty(), &[], 100).unwrap().into_iter().find(|op| op.operation == "delete").unwrap();
    insertChatMessage(&bDatabase, "deleted-chat", 200, "late remote reply");
    b.recordMessageSnapshot("deleted-chat", 200).unwrap();
    let late = b.operationsSince(&SyncClock::empty(), &[], 100).unwrap().into_iter().find(|op| op.originDeviceId == b.originDeviceId).unwrap();

    let (cPaths, cDatabase, c) = openTestStore("delete-rejoin-c");
    let mut branch = chat("independent-branch");
    branch.parentChatId = Some("deleted-chat".into());
    cDatabase.chatDao().insertChat(branch).unwrap();
    for store in [&a, &b, &c] {
        store.applyOperation(&deletion).unwrap();
        store.applyOperation(&late).unwrap();
        for operation in &initial { store.applyBootstrapOperation(operation).unwrap(); }
        store.applyOperation(&late).unwrap();
        store.applyOperation(&deletion).unwrap();
        assert!(store.chatIsDeleted("deleted-chat").unwrap());
        assert!(store.receipt().unwrap().containsSequence(&late.originDeviceId, late.sequence));
    }
    for database in [&aDatabase, &bDatabase, &cDatabase] {
        assert!(database.chatDao().getChatById("deleted-chat").unwrap().is_none());
        assert!(database.messageDao().getMessagesForChatAsc("deleted-chat", 80).unwrap().is_empty());
        assert_eq!(database.store().queryScalar::<i64>("SELECT COUNT(*) FROM message_parts WHERE chatId='deleted-chat'", Vec::new()).unwrap(), 0);
    }
    assert!(cDatabase.chatDao().getChatById("independent-branch").unwrap().is_some());
    let mut mixed = upsertOperation(500, "unrelated message");
    let mut mixedPayload: ChatSyncPayload = serde_json::from_value(mixed.payload).unwrap();
    mixedPayload.chatRows.push(chat("deleted-chat"));
    mixedPayload.messageRows.push(message("deleted-chat", 300, "must stay deleted"));
    mixedPayload.partRows.push(messagePart("deleted-chat", 300, "must stay deleted"));
    mixed.payload = serde_json::to_value(mixedPayload).unwrap();
    c.applyOperation(&mixed).unwrap();
    assert!(cDatabase.chatDao().getChatById("deleted-chat").unwrap().is_none());
    assert_eq!(cDatabase.messageDao().getMessagesForChatAsc("chat-remote", 80).unwrap().len(), 1);
    assert!(c.receipt().unwrap().containsSequence(&mixed.originDeviceId, mixed.sequence));
    let draft = chat("deleted-chat").toChatHistory(Vec::new());
    assert!(c.commitChatDraft(&draft, None).is_err());
    assert!(c.commitImportedChatRecords(chat("deleted-chat"), Vec::new(), Vec::new(), Vec::new()).is_err());
    assert_eq!(c.operationsSince(&SyncClock::empty(), &[], 100).unwrap().into_iter().find(|op| op.opId == late.opId).unwrap(), late,
        "ignored materializations must still relay their original operation");
    AppDatabase::closeDatabase();
    let reopened = AppDatabase::getDatabaseWithStorage(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), cPaths.clone()).unwrap();
    let reopenedSync = SqlChatSyncStore::newWithStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost(), cPaths, &reopened).unwrap();
    assert!(reopenedSync.chatIsDeleted("deleted-chat").unwrap());
    reopenedSync.applyOperation(&late).unwrap();
    assert!(reopened.chatDao().getChatById("deleted-chat").unwrap().is_none());
}

/// A snapshot captured before deletion must not undo the lifecycle or discard historical accounting.
#[test]
fn chat_deletion_during_snapshot_transfer_preserves_tombstones_and_usage() {
    use crate::repository::UsageStatisticsStore::{UsageRequestSource, UsageStatisticsStore};
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (_, source_database, source) = openTestStore("delete-transfer-source");
    insertChatMessage(&source_database, "deleted-chat", 100, "captured before deletion");
    source.recordChatSnapshot("deleted-chat").unwrap();
    let initial = source.operationsSince(&SyncClock::empty(), &[], 100).unwrap();
    let (paths, database, target) = openTestStore("delete-transfer-target");
    let storage = crate::RuntimeStorageHost::defaultRuntimeStorageHost();
    let sqlite = crate::RuntimeStorageHost::defaultRuntimeSqliteHost();
    target.applyOperations(&initial).unwrap();
    insertChatMessage(&source_database, "independent-chat", 200, "must arrive with the in-flight snapshot");
    source.recordChatSnapshot("independent-chat").unwrap();
    let in_flight = crate::Transaction::compaction::Initialization::from_snapshot(source.syncSnapshot().unwrap())
        .operation(CHAT_SYNC_DOMAIN, false).unwrap();
    let usage = UsageStatisticsStore::new(storage.clone(), sqlite.clone());
    let recorded = usage.recordProviderModelRequest("provider-id".into(), "provider:model".into(),
        operit_model::FunctionType::FunctionType::CHAT, UsageRequestSource::CHAT_RESPONSE,
        Some("deleted-chat".into()), 100, 20, 10).unwrap();
    let ledger = usage.getAllTokenUsageRecords().unwrap();
    let before_deletion = target.syncSnapshot().unwrap();
    assert!(target.deleteChat("deleted-chat").unwrap());
    let after_deletion = target.syncSnapshot().unwrap();

    // A correction prepared before the deletion loses its CAS, without changing any state.
    assert!(!target.repairSyncedSnapshot(&before_deletion.token().unwrap(), &source.syncSnapshot().unwrap()).unwrap());
    assert_eq!(target.syncSnapshot().unwrap().data, after_deletion.data);
    target.applyOperation(&in_flight).unwrap();
    assert!(target.chatIsDeleted("deleted-chat").unwrap());
    assert!(database.chatDao().getChatById("deleted-chat").unwrap().is_none());
    assert!(database.chatDao().getChatById("independent-chat").unwrap().is_some());
    assert_eq!(usage.getAllRequestRecords().unwrap(), vec![recorded.clone()]);
    assert_eq!(usage.getAllTokenUsageRecords().unwrap(), ledger);

    // Seal the deletion as an initializer and verify that its terminal fact survives a fresh replica.
    let sealed = target.syncSnapshot().unwrap();
    assert!(target.repairSyncedSnapshot(&sealed.token().unwrap(), &sealed).unwrap());
    let initializer = target.operationsSince(&SyncClock::empty(), &[], 100).unwrap().remove(0);
    drop(target); drop(database); AppDatabase::closeDatabase();
    let (_, fresh_database, fresh) = openTestStore("delete-transfer-fresh");
    fresh.applyOperation(&initializer).unwrap();
    fresh.applyOperation(&in_flight).unwrap();
    assert!(fresh.chatIsDeleted("deleted-chat").unwrap());
    assert!(fresh_database.chatDao().getChatById("deleted-chat").unwrap().is_none());
    drop(fresh); drop(fresh_database); AppDatabase::closeDatabase();
    let reopened = AppDatabase::getDatabaseWithStorage(sqlite, paths.clone()).unwrap();
    let restarted = SqlChatSyncStore::newWithStorage(storage, paths, &reopened).unwrap();
    assert!(restarted.chatIsDeleted("deleted-chat").unwrap());
    assert_eq!(usage.getAllRequestRecords().unwrap(), vec![recorded]);
    assert_eq!(usage.getAllTokenUsageRecords().unwrap(), ledger);
}

/// A failed journal insert rolls back the chat, its children and its deletion marker together.
#[test]
fn chat_deletion_is_atomic_and_respects_the_local_lock() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_, database, store) = openTestStore("delete-atomic");
    insertChatMessage(&database, "atomic-chat", 100, "must survive rollback");
    database.store().executeBatch("CREATE TRIGGER reject_chat_delete BEFORE INSERT ON sync_sql_operations WHEN NEW.operation='delete' BEGIN SELECT RAISE(ABORT,'injected journal failure'); END;").unwrap();
    assert!(store.deleteChat("atomic-chat").is_err());
    assert!(database.chatDao().getChatById("atomic-chat").unwrap().is_some());
    assert_eq!(database.messageDao().getMessagesForChatAsc("atomic-chat", 80).unwrap().len(), 1);
    assert!(!store.chatIsDeleted("atomic-chat").unwrap());
    database.store().executeBatch("DROP TRIGGER reject_chat_delete; UPDATE chats SET locked=1 WHERE id='atomic-chat';").unwrap();
    assert!(!store.deleteChat("atomic-chat").unwrap());
    assert!(!store.chatIsDeleted("atomic-chat").unwrap());
    database.store().executeBatch("UPDATE chats SET locked=0 WHERE id='atomic-chat';").unwrap();
    assert!(store.deleteChat("atomic-chat").unwrap());
    assert!(store.chatIsDeleted("atomic-chat").unwrap());
}

/// Same-ID content corrections cannot erase the terminal lifecycle of an already deleted chat.
#[test]
fn chat_deletion_cannot_be_retracted_by_an_operation_revision() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_, database, store) = openTestStore("delete-revision");
    database.chatDao().insertChat(chat("deleted-chat")).unwrap();
    assert!(store.deleteChat("deleted-chat").unwrap());
    let mut revision = store.operationsSince(&SyncClock::empty(), &[], 100).unwrap().pop().unwrap();
    revision.payload = serde_json::to_value(ChatSyncPayload { chatRows: vec![chat("deleted-chat")], ..Default::default() }).unwrap();
    revision.createdAt += 100;
    assert!(store.applyOperation(&revision).is_err());
    assert!(store.chatIsDeleted("deleted-chat").unwrap());
    assert!(database.chatDao().getChatById("deleted-chat").unwrap().is_none());
}

/// Invalid replacements roll back the prior operation and business state in the same transaction.
#[test]
fn same_id_chat_revision_failed_replacement_preserves_previous_state() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_paths, database, store) = openTestStore("same-id-invalid-revision");
    let old = upsertOperation(1, "old");
    store.applyOperation(&old).unwrap();
    let mut invalid = upsertOperation(1, "invalid");
    invalid.createdAt += 1;
    invalid.payload["partRows"] = serde_json::json!([]);
    assert!(store.applyOperation(&invalid).is_err());
    assert_eq!(database.messagePartDao().getPartsForMessage("chat-remote", 2_000, 0).unwrap()[0].content, "old");
    assert_eq!(store.operationsSince(&SyncClock::empty(), &[CHAT_SYNC_DOMAIN.into()], 10).unwrap(), vec![old]);
    AppDatabase::closeDatabase();
}

/// Verifies that applying a remote chat operation updates observers of the chats table.
#[test]
fn remote_chat_operation_invalidates_chat_history_flow() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_sourcePaths, sourceDatabase, sourceSyncStore) = openTestStore("history-flow-source");
    sourceDatabase
        .chatDao()
        .insertChat(chat("remote-flow-chat"))
        .unwrap();
    sourceSyncStore
        .recordChatMetadata("remote-flow-chat")
        .unwrap();
    let operations = sourceSyncStore
        .operationsSince(&SyncClock::default(), &[CHAT_SYNC_DOMAIN.to_string()], 10)
        .unwrap();
    assert_eq!(operations.len(), 1);

    AppDatabase::closeDatabase();
    let (_targetPaths, targetDatabase, targetSyncStore) = openTestStore("history-flow-target");
    let chatHistoriesFlow = targetDatabase.chatDao().getAllChats().unwrap();
    let observedChatIds = Arc::new(Mutex::new(Vec::<Vec<String>>::new()));
    let observedChatIdsForSubscription = Arc::clone(&observedChatIds);
    let _subscription = chatHistoriesFlow.subscribe(move |histories| {
        observedChatIdsForSubscription
            .lock()
            .unwrap()
            .push(histories.into_iter().map(|history| history.id).collect());
    });

    assert!(chatHistoriesFlow.value().is_empty());
    for operation in &operations {
        targetSyncStore.applyOperation(operation).unwrap();
    }

    assert_eq!(
        chatHistoriesFlow
            .value()
            .into_iter()
            .map(|history| history.id)
            .collect::<Vec<_>>(),
        vec!["remote-flow-chat".to_string()]
    );
    assert!(observedChatIds
        .lock()
        .unwrap()
        .iter()
        .any(|chatIds| chatIds == &["remote-flow-chat".to_string()]));
}
/// Verifies assistant completion, chat metadata, and sync rows commit as one generation.
#[test]
fn assistant_segment_commit_is_atomic_and_synchronizable() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_sourcePaths, sourceDatabase, sourceSyncStore) = openTestStore("assistant-commit-source");
    let chatId = "chat-assistant-commit";
    let timestamp = 7_000;
    sourceDatabase.chatDao().insertChat(chat(chatId)).unwrap();
    insertChatMessage(&sourceDatabase, chatId, timestamp, "partial");

    let mut completedChat = sourceDatabase
        .chatDao()
        .getChatById(chatId)
        .unwrap()
        .expect("assistant completion chat must exist");
    completedChat.updatedAt = 7_100;
    completedChat.inputTokens = 11;
    completedChat.outputTokens = 13;
    completedChat.currentWindowSize = 4_096;
    let mut completedMessage = message(chatId, timestamp, "complete");
    completedMessage.completedAt = 7_100;
    completedMessage.completedExecutionGeneration = 1;
    completedMessage.inputTokens = 11;
    completedMessage.outputTokens = 13;
    // Caller snapshots cannot supply authoritative totals; the transaction owns accounting.
    let mut staleChat = completedChat.clone();
    staleChat.inputTokens = 999;
    staleChat.outputTokens = 888;
    staleChat.currentWindowSize = 123;
    let committedClock = sourceSyncStore
        .commitAssistantMessageSegment(
            staleChat.clone(),
            completedMessage.clone(),
            vec![messagePart(chatId, timestamp, "complete")],
            Some(4_096),
        )
        .unwrap();
    // Replaying a segment also preserves the latest persisted context window.
    sourceSyncStore
        .commitAssistantMessageSegment(
            staleChat,
            completedMessage.clone(),
            vec![messagePart(chatId, timestamp, "complete")],
            None,
        )
        .unwrap();
    assert!(committedClock.sequenceFor(&sourceSyncStore.originDeviceId) > 0);
    assert_eq!(
        sourceDatabase
            .messageDao()
            .getMessageByTimestamp(chatId, timestamp)
            .unwrap()
            .expect("completed assistant message must exist")
            .completedExecutionGeneration,
        1
    );
    assert_eq!(
        sourceDatabase
            .messagePartDao()
            .getPartsForMessage(chatId, timestamp, 0)
            .unwrap()[0]
            .content,
        "complete"
    );
    assert_eq!(
        sourceDatabase
            .chatDao()
            .getChatById(chatId)
            .unwrap()
            .expect("completed assistant chat metadata must exist"),
        completedChat
    );
    let operations = sourceSyncStore
        .operationsSince(&SyncClock::empty(), &[CHAT_SYNC_DOMAIN.to_string()], 10)
        .unwrap();
    AppDatabase::closeDatabase();

    let (_targetPaths, targetDatabase, targetSyncStore) = openTestStore("assistant-commit-target");
    for operation in &operations {
        targetSyncStore.applyOperation(operation).unwrap();
    }
    assert_eq!(
        targetDatabase
            .messageDao()
            .getMessageByTimestamp(chatId, timestamp)
            .unwrap()
            .expect("synchronized completed assistant message must exist")
            .completedExecutionGeneration,
        1
    );
    assert_eq!(
        targetDatabase
            .messagePartDao()
            .getPartsForMessage(chatId, timestamp, 0)
            .unwrap()[0]
            .content,
        "complete"
    );
    assert_eq!(
        targetDatabase
            .chatDao()
            .getChatById(chatId)
            .unwrap()
            .expect("synchronized completed assistant chat metadata must exist")
            .currentWindowSize,
        4_096
    );
    let synchronizedChat = targetDatabase.chatDao().getChatById(chatId).unwrap().unwrap();
    assert_eq!((synchronizedChat.inputTokens, synchronizedChat.outputTokens), (11, 13));
    AppDatabase::closeDatabase();
}

#[test]
fn chat_dao_update_chats_preserves_child_messages() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_paths, database, _syncStore) = openTestStore("chat-dao-update");
    let chatId = "chat-update";
    insertChatMessage(&database, chatId, 9_000, "kept");

    let mut chat = database
        .chatDao()
        .getChatById(chatId)
        .unwrap()
        .expect("chat must exist");
    chat.displayOrder = 42;
    chat.workspaceId = Some("updated-workspace".to_string());
    chat.updatedAt = 9_100;
    database.chatDao().updateChats(vec![chat]).unwrap();

    let updated = database
        .chatDao()
        .getChatById(chatId)
        .unwrap()
        .expect("chat must remain");
    assert_eq!(updated.displayOrder, 42);
    assert_eq!(updated.workspaceId.as_deref(), Some("updated-workspace"));
    let messages = database.messageDao().getMessagesForChatAsc(chatId, 80).unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(
        database
            .messagePartDao()
            .getPartsForMessage(chatId, messages[0].timestamp, 0)
            .unwrap()[0]
            .content,
        "kept"
    );
    AppDatabase::closeDatabase();
}

/// Verifies the logical message identity replaces repeated writes instead of duplicating rows.
#[test]
fn repeated_message_entity_insert_replaces_the_existing_row() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_paths, database, _syncStore) = openTestStore("message-entity-identity");
    let chatId = "chat-message-entity-identity";
    let timestamp = 9_200;
    database.chatDao().insertChat(chat(chatId)).unwrap();

    let mut first = message(chatId, timestamp, "first");
    first.outputTokens = 1;
    database.messageDao().insertMessage(first).unwrap();

    let mut second = message(chatId, timestamp, "second");
    second.outputTokens = 2;
    database.messageDao().insertMessage(second).unwrap();

    let messages = database.messageDao().getMessagesForChatAsc(chatId, 80).unwrap();
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].outputTokens, 2);
    AppDatabase::closeDatabase();
}

#[test]
fn message_dao_locator_previews_match_kotlin_projection() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_paths, database, _syncStore) = openTestStore("message-dao-locator");
    let chatId = "chat-locator";
    insertChatMessage(&database, chatId, 10_000, "alpha content");
    insertChatMessage(&database, chatId, 10_100, "beta searchable content");

    let previews = database
        .messageDao()
        .getMessageLocatorIndex(chatId, "", 80)
        .unwrap();
    assert_eq!(previews.len(), 2);
    assert_eq!(previews[0].messageIndex, Some(0));
    assert_eq!(previews[1].messageIndex, Some(1));

    let searchPreviews = database
        .messageDao()
        .getMessageLocatorIndex(chatId, "searchable", 80)
        .unwrap();
    assert_eq!(searchPreviews.len(), 1);
    assert_eq!(searchPreviews[0].messageIndex, Some(1));
    assert_eq!(searchPreviews[0].previewContent, "beta searchable content");
    AppDatabase::closeDatabase();
}

/// Verifies version-22 migration creates canonical structured message parts.
#[test]
fn migrates_version_22_messages_to_final_structured_parts() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    AppDatabase::closeDatabase();
    let paths = testPaths("structured-message-migration");
    {
        let store = SqliteStore::openWithHost(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), &crate::RuntimeStorageHost::runtimeStoragePath(&paths.sqlite_database_path())).unwrap();
        store
            .executeBatch(
                r#"
                CREATE TABLE chats (id TEXT PRIMARY KEY NOT NULL);
                CREATE TABLE messages (
                    messageId INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL,
                    chatId TEXT NOT NULL,
                    sender TEXT NOT NULL,
                    content TEXT NOT NULL,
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
                    isFavorite INTEGER NOT NULL DEFAULT 0
                );
                CREATE TABLE message_variants (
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
                    completedAt INTEGER NOT NULL DEFAULT 0
                );
                CREATE TABLE sync_sql_operations (
                    opId TEXT PRIMARY KEY NOT NULL,
                    originDeviceId TEXT NOT NULL,
                    sequence INTEGER NOT NULL,
                    domain TEXT NOT NULL,
                    entityType TEXT NOT NULL,
                    entityId TEXT NOT NULL,
                    operation TEXT NOT NULL,
                    createdAt INTEGER NOT NULL,
                    schemaVersion INTEGER NOT NULL
                );
                CREATE TABLE sync_sql_clocks (
                    originDeviceId TEXT PRIMARY KEY NOT NULL,
                    sequence INTEGER NOT NULL
                );
                CREATE TABLE sync_sql_message_rows (
                    opId TEXT NOT NULL,
                    chatId TEXT NOT NULL,
                    sender TEXT NOT NULL,
                    content TEXT NOT NULL,
                    timestamp INTEGER NOT NULL,
                    orderIndex INTEGER NOT NULL DEFAULT 0,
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
                    PRIMARY KEY(opId, chatId, timestamp)
                );
                CREATE TABLE sync_sql_message_variant_rows (
                    opId TEXT NOT NULL,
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
                    completedAt INTEGER NOT NULL DEFAULT 0,
                    PRIMARY KEY(opId, chatId, messageTimestamp, variantIndex)
                );
                INSERT INTO chats (id) VALUES ('chat-22');
                INSERT INTO messages (chatId, sender, content, timestamp, orderIndex)
                VALUES ('chat-22', 'ai', '<think>**Stored thought**</think># Stored heading<tool_G543 name="read_file">', 1, 0);
                INSERT INTO message_variants (chatId, messageTimestamp, variantIndex, content)
                VALUES ('chat-22', 1, 1, '# Stored variant');
                INSERT INTO sync_sql_operations (
                    opId, originDeviceId, sequence, domain, entityType, entityId,
                    operation, createdAt, schemaVersion
                ) VALUES ('operation-22', 'device', 1, 'chat', 'message', 'chat-22:1', 'upsert', 1, 1);
                INSERT INTO sync_sql_message_rows (opId, chatId, sender, content, timestamp)
                VALUES ('operation-22', 'chat-22', 'ai', '# Queued heading', 1);
                "#,
            )
            .unwrap();
        store
            .executeBatch(include_str!("fixtures/historical-migration-support.sql"))
            .unwrap();
        store.setUserVersion(22).unwrap();
    }

    let database = AppDatabase::getDatabaseWithStorage(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths).unwrap();
    assert_eq!(database.store().getUserVersion().unwrap(), DATABASE_VERSION);
    let baseParts = database
        .messagePartDao()
        .getPartsForMessage("chat-22", 1, 0)
        .unwrap();
    assert_eq!(baseParts.len(), 3);
    assert_eq!(baseParts[0].content, "");
    assert_eq!(baseParts[1].content, "**Stored thought**");
    assert_eq!(
        baseParts[2].content,
        "# Stored heading<tool_G543 name=\"read_file\">"
    );
    let variantParts = database
        .messagePartDao()
        .getPartsForMessage("chat-22", 1, 1)
        .unwrap();
    assert_eq!(variantParts[0].content, "# Stored variant");
    assert_eq!(
        database
            .store()
            .queryScalar::<i32>(
                "SELECT schemaVersion FROM sync_sql_operations WHERE opId = 'operation-22'",
                sqliteParams![],
            )
            .unwrap(),
        5
    );
    AppDatabase::closeDatabase();
}

/// Verifies version-24 migration restores parts required by locator previews and hydration.
#[test]
fn migrates_version_23_message_revisions_to_canonical_visible_parts() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    AppDatabase::closeDatabase();
    let paths = testPaths("canonical-visible-parts-migration");
    let chatId = "chat-23";
    let timestamp = 23_000;
    {
        let store = SqliteStore::openWithHost(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), &crate::RuntimeStorageHost::runtimeStoragePath(&paths.sqlite_database_path())).unwrap();
        store
            .executeBatch(
                r#"
                CREATE TABLE chats (id TEXT PRIMARY KEY NOT NULL);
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
                    displayMode TEXT NOT NULL DEFAULT 'NORMAL',
                    isFavorite INTEGER NOT NULL DEFAULT 0
                );
                CREATE INDEX index_messages_chatId_timestamp
                    ON messages(chatId, timestamp);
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
                    completedAt INTEGER NOT NULL DEFAULT 0
                );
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
                    PRIMARY KEY(chatId, messageTimestamp, variantIndex, partId)
                );
                CREATE TABLE sync_sql_clocks (
                    originDeviceId TEXT PRIMARY KEY NOT NULL,
                    sequence INTEGER NOT NULL
                );
                CREATE TABLE sync_sql_operations (
                    opId TEXT PRIMARY KEY NOT NULL,
                    originDeviceId TEXT NOT NULL,
                    sequence INTEGER NOT NULL,
                    domain TEXT NOT NULL,
                    entityType TEXT NOT NULL,
                    entityId TEXT NOT NULL,
                    operation TEXT NOT NULL,
                    createdAt INTEGER NOT NULL,
                    schemaVersion INTEGER NOT NULL
                );
                CREATE TABLE sync_sql_message_rows (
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
                    PRIMARY KEY(opId, chatId, timestamp)
                );
                INSERT INTO chats (id) VALUES ('chat-23');
                INSERT INTO messages (chatId, sender, timestamp, orderIndex)
                VALUES ('chat-23', 'ai', 23000, 0);
                INSERT INTO message_parts (
                    chatId, messageTimestamp, variantIndex, partId, sequence, kind,
                    content, toolCallId, toolName, attributesJson
                ) VALUES ('chat-23', 23000, 0, 'part-0', 0, 'thinking',
                    'internal only', NULL, NULL, '{}');
                "#,
            )
            .unwrap();
        store
            .executeBatch(include_str!("fixtures/historical-migration-support.sql"))
            .unwrap();
        store
            .executeBatch(include_str!("fixtures/version23-sync-variant-rows.sql"))
            .unwrap();
        store.setUserVersion(23).unwrap();
    }

    let database = AppDatabase::getDatabaseWithStorage(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths).unwrap();
    let parts = database
        .messagePartDao()
        .getPartsForMessage(chatId, timestamp, 0)
        .unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0].partId, "part--1");
    assert_eq!(parts[0].sequence, -1);
    assert_eq!(parts[0].content, "");
    assert_eq!(
        parts[1].kind,
        operit_model::MessagePart::MessagePartKind::Thinking
    );
    let previews = database
        .messageDao()
        .getMessageLocatorIndex(chatId, "", 48)
        .unwrap();
    assert_eq!(previews[0].previewContent, "");
    assert_eq!(previews[0].contentLength, 0);
    AppDatabase::closeDatabase();
}

/// Verifies version-25 migration deterministically renames execution generation columns.
#[test]
fn migrates_version_25_execution_generation_columns() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    AppDatabase::closeDatabase();
    let paths = testPaths("execution-generation-migration");
    {
        let store = SqliteStore::openWithHost(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), &crate::RuntimeStorageHost::runtimeStoragePath(&paths.sqlite_database_path())).unwrap();
        store
            .executeBatch(include_str!("../../db/fixtures/version27-chat-records.sql"))
            .unwrap();
        store
            .executeBatch(
                r#"
                ALTER TABLE messages RENAME COLUMN completedExecutionGeneration TO completedRouteGeneration;
                ALTER TABLE sync_sql_message_rows RENAME COLUMN completedExecutionGeneration TO completedRouteGeneration;
                UPDATE messages SET completedRouteGeneration = 7 WHERE messageId = 1;
                UPDATE sync_sql_message_rows SET completedRouteGeneration = 9 WHERE opId = 'v27:1';
                DROP TABLE token_usage_records;
                DROP TABLE token_stats_models;
                "#,
            )
            .unwrap();
        store.setUserVersion(25).unwrap();
    }

    let database = AppDatabase::getDatabaseWithStorage(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths).unwrap();

    assert_eq!(database.store().getUserVersion().unwrap(), DATABASE_VERSION);
    assert_eq!(
        database
            .store()
            .queryScalar::<i64>(
                "SELECT completedExecutionGeneration FROM messages WHERE messageId = 1",
                sqliteParams![],
            )
            .unwrap(),
        7
    );
    assert_eq!(
        database
            .store()
            .queryScalar::<i64>(
                "SELECT completedExecutionGeneration FROM sync_sql_message_rows WHERE opId = 'v27:1'",
                sqliteParams![],
            )
            .unwrap(),
        9
    );
    AppDatabase::closeDatabase();
}

#[test]
fn record_message_snapshots_are_merged_into_final_stream_state() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_paths, database, syncStore) = openTestStore("stream-merge");
    let chatId = "chat-stream";
    let timestamp = 10_000;
    let messageId = insertChatMessage(&database, chatId, timestamp, "");

    for index in 1..=100 {
        updateMessagePart(&database, chatId, timestamp, format!("token-{index}"));
        syncStore.recordMessageSnapshot(chatId, timestamp).unwrap();
    }

    assert_eq!(sqlOperationCount(&database), 1);
    let operations = syncStore
        .operationsSince(&SyncClock::empty(), &[CHAT_SYNC_DOMAIN.to_string()], 10)
        .unwrap();
    assert_eq!(operations.len(), 1);
    assert_eq!(operations[0].sequence, 100);
    assert_eq!(
        operations[0].schemaVersion,
        CHAT_SYNC_OPERATION_SCHEMA_VERSION
    );
    let payload = exportedPayload(&operations[0]);
    assert_eq!(payload.messageRows.len(), 1);
    assert_eq!(payload.partRows[0].content, "token-100");
    AppDatabase::closeDatabase();
}

#[test]
fn compacted_stream_snapshot_applies_to_new_receiver() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_sourcePaths, sourceDatabase, sourceSyncStore) = openTestStore("source-stream");
    let chatId = "chat-apply";
    let timestamp = 11_000;
    let messageId = insertChatMessage(&sourceDatabase, chatId, timestamp, "");

    for index in 1..=50 {
        updateMessagePart(&sourceDatabase, chatId, timestamp, format!("chunk-{index}"));
        sourceSyncStore
            .recordMessageSnapshot(chatId, timestamp)
            .unwrap();
    }
    let operations = sourceSyncStore
        .operationsSince(&SyncClock::empty(), &[CHAT_SYNC_DOMAIN.to_string()], 10)
        .unwrap();
    AppDatabase::closeDatabase();

    let (_targetPaths, targetDatabase, targetSyncStore) = openTestStore("target-stream");
    for operation in &operations {
        targetSyncStore.applyOperation(operation).unwrap();
    }

    let message = targetDatabase
        .messageDao()
        .getMessageByTimestamp(chatId, timestamp)
        .unwrap()
        .unwrap();
    assert_eq!(
        targetDatabase
            .messagePartDao()
            .getPartsForMessage(chatId, timestamp, 0)
            .unwrap()[0]
            .content,
        "chunk-50"
    );
    assert_eq!(
        targetSyncStore
            .localClock()
            .unwrap()
            .sequenceFor(&operations[0].originDeviceId),
        50
    );
    AppDatabase::closeDatabase();
}

#[test]
fn older_merged_upsert_does_not_revert_newer_state() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_paths, database, syncStore) = openTestStore("older-upsert");
    let newer = upsertOperation(2, "new");
    let older = upsertOperation(1, "old");

    syncStore.applyOperation(&newer).unwrap();
    syncStore.applyOperation(&older).unwrap();

    let message = database
        .messageDao()
        .getMessageByTimestamp("chat-remote", 2_000)
        .unwrap()
        .unwrap();
    assert_eq!(
        database
            .messagePartDao()
            .getPartsForMessage("chat-remote", 2_000, 0)
            .unwrap()[0]
            .content,
        "new"
    );
    assert_eq!(sqlOperationCount(&database), 1);
    AppDatabase::closeDatabase();
}

/// A stale author clock must not reuse a sealed identity or a subsequent live edit.
#[test]
fn deletion_advances_past_sealed_and_live_sql_identities() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (_, db, source) = openTestStore("stale-clock");
    let id = "rewind";
    let origin = &source.originDeviceId;
    insertChatMessage(&db, id, 1, "keep");
    insertChatMessage(&db, id, 2, "remove");
    for _ in 0..40 { source.recordChatMetadata(id).unwrap(); }
    assert!(source.sealExpiredTransactions(i64::MAX).unwrap());
    assert!(source.receipt().unwrap().containsSequence(origin, 40));
    db.store().execute("UPDATE sync_sql_clocks SET sequence=39 WHERE originDeviceId=?1",
        sqliteParams![origin]).unwrap();
    source.recordMessagesFromDeletion(id, 2).unwrap();
    assert_eq!(source.localClock().unwrap().sequenceFor(origin), 41);
    let messages = db.messageDao().getMessagesForChatAsc(id, 10).unwrap();
    assert_eq!(messages.iter().map(|row| row.timestamp).collect::<Vec<_>>(), [1]);
    db.store().execute("DELETE FROM sync_sql_clocks WHERE originDeviceId=?1",
        sqliteParams![origin]).unwrap();
    source.recordChatMetadata(id).unwrap();
    assert_eq!(source.localClock().unwrap().sequenceFor(origin), 42);
    assert!(source.receipt().unwrap().containsSequence(origin, 40));
}

/// A partially covered batch must survive until the last outstanding message is explicitly deleted.
#[test]
fn deletion_releases_only_fully_covered_chat_batches() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_, db, source) = openTestStore("delete-batch");
    let id = "batch";
    for time in 1..=4 { insertChatMessage(&db, id, time, "original"); }
    source.recordChatSnapshot(id).unwrap();
    let original = source.operationsSince(&SyncClock::empty(), &[], 10).unwrap().remove(0);
    source.recordMessageSnapshot(id, 1).unwrap();
    source.recordMessagesFromDeletion(id, 3).unwrap();
    assert_eq!(sqlMessageRowCount(&db), 5, "message 2 still needs the original batch");
    source.recordMessageDeletion(id, 2).unwrap();
    assert_eq!(sqlMessageRowCount(&db), 1);
    assert!(source.receipt().unwrap().containsSequence(&original.originDeviceId, original.sequence));
    let remaining = source.operationsSince(&SyncClock::empty(), &[], 10).unwrap();
    assert_eq!(remaining.iter().filter(|op| op.operation == "delete").count(), 2);
    for offline in [false, true] {
        let (_, peer_db, peer) = openTestStore("delete-batch-peer");
        if offline { peer.applyOperation(&original).unwrap(); }
        peer.applyOperations(&remaining).unwrap();
        peer.applyOperation(&original).unwrap();
        let messages = peer_db.messageDao().getMessagesForChatAsc(id, 20).unwrap();
        assert_eq!(messages.iter().map(|row| row.timestamp).collect::<Vec<_>>(), [1]);
        assert_eq!(sqlMessageRowCount(&peer_db), 1);
    }
}

/// Out-of-order deletes cannot retire a newer rewrite, even if the author's wall clock moved back.
#[test]
fn stale_deletion_preserves_newer_message_and_export() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_, db, store) = openTestStore("delete-stale");
    let fresh = upsertOperation(3, "newer");
    let mut old = upsertOperation(2, "");
    old.createdAt = 100;
    old.semantics = SyncOperationSemantics::Transaction;
    old.operation = "delete".into();
    old.payload = serde_json::to_value(ChatSyncPayload {
        deletions: vec![ChatSyncDeletion { tableName: DELETE_MESSAGES_FOR_CHAT.into(), chatId: "chat-remote".into(),
            messageTimestamp: None, variantIndex: None }], ..Default::default()
    }).unwrap();
    store.applyOperations(&[fresh.clone(), old]).unwrap();
    assert_eq!(db.messagePartDao().getPartsForMessage("chat-remote", 2000, 0).unwrap()[0].content, "newer");
    assert!(store.operationsSince(&SyncClock::empty(), &[], 10).unwrap().contains(&fresh));
}

/// Reopening a v1 index retires a pinned batch without inferring deletions from missing messages.
#[test]
fn deletion_upgrades_existing_coverage_without_reading_bodies() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (paths, db, source) = openTestStore("delete-upgrade");
    let store = db.store();
    insertChatMessage(&db, "old", 1, "vanished");
    insertChatMessage(&db, "old", 2, "removed");
    source.recordChatSnapshot("old").unwrap();
    // Preserve the exact v1 coverage entries while using production writes to prepare the tombstone.
    store.executeBatch("ALTER TABLE _operit_compaction_scopes RENAME TO old_scopes;
        CREATE TABLE _operit_compaction_scopes(scope TEXT,id TEXT,PRIMARY KEY(scope,id));").unwrap();
    db.messageDao().deleteMessageByTimestamp("old", 1).unwrap();
    source.recordMessageDeletion("old", 2).unwrap();
    store.executeBatch("DROP TABLE _operit_compaction_scopes;
        ALTER TABLE old_scopes RENAME TO _operit_compaction_scopes;
        DELETE FROM _operit_compaction_progress WHERE version=2;").unwrap();
    let reopened = SqlChatSyncStore::newWithStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost(), paths, &db).unwrap();
    assert_eq!(sqlMessageRowCount(&db), 2, "missing row alone cannot release the batch");
    assert_eq!(store.queryScalar::<i64>("SELECT COUNT(*) FROM _operit_compaction_scopes", vec![]).unwrap(), 2);
    reopened.recordMessageDeletion("old", 1).unwrap();
    assert_eq!(sqlMessageRowCount(&db), 0);
}

/// Exercise the actual scheduled maintenance handle and measure physical files, not just free pages.
#[test]
fn chat_disk_reclamation_respects_idle_leases_and_upgrades_legacy_files() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    for legacy in [false, true] {
        let (paths, db, source) = openTestStore("chat-disk");
        let store = db.store();
        let host = crate::RuntimeStorageHost::defaultRuntimeStorageHost();
        let path = crate::RuntimeStorageHost::runtimeStoragePath(&paths.sqlite_database_path());
        let size = || host.list(path.rsplit_once('/').unwrap().0).unwrap().into_iter().find(|entry|entry.path == path).unwrap().size;
        assert_eq!(store.queryScalar::<i64>("PRAGMA auto_vacuum", vec![]).unwrap(), 2);
        if legacy { store.executeBatch("PRAGMA auto_vacuum=NONE; VACUUM;").unwrap(); }
        insertChatMessage(&db, "survivor", 1, "preserved");
        source.recordMessageSnapshot("survivor", 1).unwrap();
        let receipt = source.receipt().unwrap();
        store.executeBatch("CREATE TABLE retired(payload BLOB); INSERT INTO retired VALUES(zeroblob(8388608)); DROP TABLE retired;").unwrap();
        let before = size();
        let lease = store.beginChatExecution("survivor").unwrap();
        store.chat_maintenance().reclaim().unwrap();
        assert_eq!(size(), before);
        drop(lease);
        SyncOperationStore::new(host.clone(), crate::RuntimeStorageHost::runtimeStoragePath(&paths.sync_dir())).collectBlobs(None);
        let after = size();
        println!("CHAT_DISK legacy={legacy} before={before} after={after}");
        assert_eq!(store.queryScalar::<i64>("PRAGMA auto_vacuum", vec![]).unwrap(), 2);
        if legacy { assert!(before - after >= 8 * 1024 * 1024); }
        else { assert!((3 * 1024 * 1024..=4 * 1024 * 1024 + 65536).contains(&(before - after))); }
        assert_eq!(store.queryScalar::<String>("PRAGMA integrity_check", vec![]).unwrap(), "ok");
        assert_eq!(source.receipt().unwrap(), receipt);
        assert_eq!(db.messagePartDao().getPartsForMessage("survivor", 1, 0).unwrap()[0].content, "preserved");
    }
}

/// A retained delete carries the parent chat even after its superseded message body is gone.
#[test]
fn delete_transaction_survives_compaction_and_applies() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_sourcePaths, sourceDatabase, sourceSyncStore) = openTestStore("source-delete");
    let chatId = "chat-delete";
    let timestamp = 12_000;
    insertChatMessage(&sourceDatabase, chatId, timestamp, "remove-me");
    sourceSyncStore
        .recordMessageSnapshot(chatId, timestamp)
        .unwrap();
    sourceDatabase
        .messageDao()
        .deleteMessageByTimestamp(chatId, timestamp)
        .unwrap();
    sourceSyncStore
        .recordMessageDeletion(chatId, timestamp)
        .unwrap();
    let operations = sourceSyncStore
        .operationsSince(&SyncClock::empty(), &[CHAT_SYNC_DOMAIN.to_string()], 10)
        .unwrap();
    assert_eq!(
        operations
            .iter()
            .map(|operation| operation.operation.as_str())
            .collect::<Vec<_>>(),
        vec!["delete"]
    );
    AppDatabase::closeDatabase();

    let (_targetPaths, targetDatabase, targetSyncStore) = openTestStore("target-delete");
    for operation in &operations {
        targetSyncStore.applyOperation(operation).unwrap();
    }

    assert!(targetDatabase
        .chatDao()
        .getChatById(chatId)
        .unwrap()
        .is_some());
    assert!(targetDatabase
        .messageDao()
        .getMessageByTimestamp(chatId, timestamp)
        .unwrap()
        .is_none());
    AppDatabase::closeDatabase();
}

#[test]
fn stress_stream_snapshots_export_single_final_operation() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_paths, database, syncStore) = openTestStore("stress-stream");
    let chatId = "chat-stress";
    let timestamp = 13_000;
    let messageId = insertChatMessage(&database, chatId, timestamp, "");

    for index in 1..=1_000 {
        updateMessagePart(
            &database,
            chatId,
            timestamp,
            format!("stress-token-{index}"),
        );
        syncStore.recordMessageSnapshot(chatId, timestamp).unwrap();
    }

    assert_eq!(sqlOperationCount(&database), 1);
    let operations = syncStore
        .operationsSince(&SyncClock::empty(), &[CHAT_SYNC_DOMAIN.to_string()], 10)
        .unwrap();
    assert_eq!(operations.len(), 1);
    let payload = exportedPayload(&operations[0]);
    assert_eq!(payload.partRows[0].content, "stress-token-1000");
    AppDatabase::closeDatabase();
}

#[test]
fn stress_many_messages_roundtrip_with_stream_compaction() {
    stressRoundTrip(60, 30);
}

#[test]
#[ignore]
fn stress_ultra_many_messages_roundtrip_with_stream_compaction() {
    stressRoundTrip(600, 300);
}

/// Checks identical compaction and replay invariants at both stress scales.
fn stressRoundTrip(messageCount: usize, updateRounds: usize) {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_sourcePaths, sourceDatabase, sourceSyncStore) = openTestStore("stress-ultra-source");
    let chatId = "chat-stress-ultra";
    sourceDatabase.chatDao().insertChat(chat(chatId)).unwrap();
    let timestamps = 30_000..30_000 + messageCount as i64;
    for timestamp in timestamps.clone() {
        sourceDatabase.messageDao().insertMessage(message(chatId, timestamp, "")).unwrap();
        updateMessagePart(&sourceDatabase, chatId, timestamp, String::new());
    }

    for round in 1..=updateRounds {
        for (messageIndex, timestamp) in timestamps.clone().enumerate() {
            updateMessagePart(&sourceDatabase, chatId, timestamp, format!("message-{messageIndex}-round-{round}"));
            sourceSyncStore.recordMessageSnapshot(chatId, timestamp).unwrap();
        }
    }

    let rawSnapshotCount = messageCount * updateRounds;
    let operationRows = sqlOperationCount(&sourceDatabase);
    let messageRows = sqlMessageRowCount(&sourceDatabase);
    let operations = sourceSyncStore.operationsSince(&SyncClock::empty(), &[CHAT_SYNC_DOMAIN.into()], messageCount + 10).unwrap();
    let exportedPayloadBytes = operations
        .iter()
        .map(|operation| serde_json::to_vec(&operation.payload).unwrap().len())
        .sum::<usize>();
    eprintln!(
            "sql sync ultra stress: raw_snapshots={rawSnapshotCount}, sync_sql_operations={operationRows}, sync_sql_message_rows={messageRows}, exported_operations={}, exported_payload_bytes={exportedPayloadBytes}",
            operations.len()
        );

    assert_eq!(operationRows, messageCount as i64);
    assert_eq!(messageRows, messageCount as i64);
    assert_eq!(operations.len(), messageCount);
    assert!(operations
        .iter()
        .all(|operation| operation.operation == "upsert"));
    AppDatabase::closeDatabase();

    let (_targetPaths, targetDatabase, targetSyncStore) = openTestStore("stress-ultra-target");
    for operation in &operations {
        targetSyncStore.applyOperation(operation).unwrap();
    }

    for (messageIndex, timestamp) in timestamps.enumerate() {
        assert!(targetDatabase.messageDao().getMessageByTimestamp(chatId, timestamp).unwrap().is_some());
        let parts = targetDatabase.messagePartDao().getPartsForMessage(chatId, timestamp, 0).unwrap();
        assert_eq!(parts[0].content, format!("message-{messageIndex}-round-{updateRounds}"));
    }
    let clock = targetSyncStore.localClock().unwrap();
    assert_eq!(clock.sequenceFor(&operations[0].originDeviceId), rawSnapshotCount as i64);
    AppDatabase::closeDatabase();
}

/// Applies an earlier independent SQL entity after a later sequence and exports the exact missing gap.
#[test]
fn sparse_sql_receipts_do_not_hide_earlier_independent_entities() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_paths, database, syncStore) = openTestStore("sparse-sql-receipts");
    let earlier = upsertOperation(1, "earlier");
    let mut later = upsertOperation(2, "later");
    let mut payload: ChatSyncPayload = serde_json::from_value(later.payload.clone()).unwrap();
    payload.messageRows[0].timestamp = 2001;
    payload.partRows[0].messageTimestamp = 2001;
    later.entityId = "chat-remote:2001".into();
    later.payload = serde_json::to_value(payload).unwrap();
    syncStore.applyOperation(&later).unwrap();
    syncStore.applyOperation(&earlier).unwrap();
    assert!(
        database
            .messageDao()
            .getMessageByTimestamp("chat-remote", 2000)
            .unwrap()
            .is_some()
    );
    assert!(
        database
            .messageDao()
            .getMessageByTimestamp("chat-remote", 2001)
            .unwrap()
            .is_some()
    );
    let mut receipt = SyncReceipt::default();
    receipt.observe("remote-sql", 2);
    let exported = syncStore
        .operationsSince(&receipt, &[CHAT_SYNC_DOMAIN.into()], 1)
        .unwrap();
    assert_eq!(exported.len(), 1);
    assert_eq!(exported[0].opId, earlier.opId);
    assert_eq!(
        syncStore.receipt().unwrap().ranges["remote-sql"],
        vec![[1, 2]]
    );
    AppDatabase::closeDatabase();
}

/// Global selection never decodes a later chat payload, while selected damage remains an error.
#[test]
fn combined_export_does_not_read_an_unselected_chat_payload() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_paths, database, store) = openTestStore("global-export-selection");
    let operation = upsertOperation(1,"retained-chat");
    store.applyOperation(&operation).unwrap();
    database.store().execute("UPDATE sync_sql_message_part_rows SET attributesJson='invalid JSON' WHERE opId=?1",
        sqliteParams![operation.opId]).unwrap();
    let mut earlier = operation.clone();
    earlier.opId = "journal:1".into();
    earlier.originDeviceId = "journal".into();
    earlier.createdAt = 0;
    let mut planned = store.planOperationsSince(&SyncReceipt::default(), &[], 512).unwrap();
    planned.push(crate::SyncOperationStore::PlannedSyncOperation::ready(earlier.clone()));
    let (page,errors) = crate::SyncOperationStore::readPlannedSyncOperations(planned,1,usize::MAX,Ok).unwrap();
    assert!(errors.is_empty());
    assert_eq!(page,vec![earlier]);
    assert!(store.operationsSince(&SyncReceipt::default(), &[],512).is_err(), "selected corruption must remain visible");
    AppDatabase::closeDatabase();
}

/// Existing databases gain the export index, and page selection avoids scanning later independent entities.
#[test]
fn large_sql_export_uses_bounded_entity_lookups_after_reopen() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (paths, database, store) = openTestStore("export-index");
    database.store().executeBatch("DROP INDEX sync_sql_operations_entity_state").unwrap();
    drop(store);
    let _reopened = SqlChatSyncStore::newWithStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost(), paths, &database).unwrap();
    let connection = rusqlite::Connection::open_in_memory().unwrap();
    for row in database.store().queryRows("SELECT sql FROM sqlite_master WHERE tbl_name IN ('sync_sql_operations','_operit_chat_reclaim','_operit_chat_live') AND type IN ('table','index','view') AND sql IS NOT NULL ORDER BY type='table' DESC",vec![]).unwrap() {
        connection.execute_batch(&row.get::<_,String>(0).unwrap()).unwrap();
    }
    connection.execute_batch("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<30000)
        INSERT INTO sync_sql_operations SELECT 'phone:'||i,'phone',i,'chat','message','chat:'||i,'upsert','entity_state',i,8 FROM n;
        INSERT INTO sync_sql_operations VALUES('phone:30001','phone',30001,'chat','message','chat:1','upsert','entity_state',30001,8);").unwrap();
    let mut statement = connection.prepare(EXPORT_OPERATIONS_SQL).unwrap();
    let sequences = statement.query_map(rusqlite::params!["chat","phone",1,256], |row| row.get::<_,i64>(2))
        .unwrap().collect::<Result<Vec<_>,_>>().unwrap();
    assert_eq!(sequences,(2..=257).collect::<Vec<_>>());
    assert!(statement.get_status(rusqlite::StatementStatus::VmStep) < 20000, "export scanned unrelated later entities");
    AppDatabase::closeDatabase();
}

/// Keeps accepted sequence membership after SQL deliberately compacts an older entity snapshot.
#[test]
fn native_sql_compaction_does_not_erase_durable_receipts() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_paths, database, syncStore) = openTestStore("compacted-sql-receipts");
    let earlier = upsertOperation(1, "earlier");
    let later = upsertOperation(2, "later");
    let operations = vec![earlier, later];
    syncStore
        .syncOperationStore
        .receiveOperations(&operations)
        .unwrap();
    for operation in &operations {
        syncStore.applyOperation(operation).unwrap();
        syncStore
            .syncOperationStore
            .completeOperations(std::slice::from_ref(operation))
            .unwrap();
    }
    assert_eq!(sqlOperationCount(&database), 1);
    assert_eq!(
        syncStore.receipt().unwrap().ranges["remote-sql"],
        vec![[1, 2]]
    );
    assert!(!syncStore.syncOperationStore.receipt().unwrap().ranges.contains_key("remote-sql"));
    assert!(
        syncStore
            .syncOperationStore
            .pendingOperations()
            .unwrap()
            .is_empty()
    );
    AppDatabase::closeDatabase();
}

/// A business update gets a new identity; an archived original remains immutable.
#[test]
fn later_chat_write_has_a_new_identity_and_collision_keeps_business_state() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_paths, database, store) = openTestStore("immutable-chat-history");
    let original = upsertOperation(1, "old");
    let latest = upsertOperation(2, "latest");
    store.applyOperation(&original).unwrap();
    store.applyOperation(&latest).unwrap();
    let mut collision = original.clone();
    collision.createdAt += 100;
    collision.payload["partRows"][0]["content"] = serde_json::json!("overwritten original");
    assert!(store.applyOperation(&collision).is_err());
    store.applyOperation(&original).unwrap();
    assert_eq!(database.messagePartDao().getPartsForMessage("chat-remote", 2_000, 0).unwrap()[0].content, "latest");
    assert_eq!(sqlOperationCount(&database), 1);
    assert_eq!(store.operationsSince(&SyncClock::empty(), &[CHAT_SYNC_DOMAIN.into()], 10).unwrap(), vec![latest]);
    AppDatabase::closeDatabase();
}

/// SQL correction must preserve scoped business priority while accepting an older independent message.
#[test]
fn chat_correction_keeps_scoped_versions_after_restart() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_source_paths, source_database, source) = openTestStore("correction-source");
    let mut newest = upsertOperation(1, "newest");
    newest.createdAt = 50;
    source.applyOperation(&newest).unwrap();
    let authoritative = source.syncSnapshot().unwrap();
    assert_eq!(source.syncCoverage().unwrap(), authoritative.covered);
    drop(source);drop(source_database);AppDatabase::closeDatabase();

    let (target_paths, database, target) = openTestStore("correction-target");
    let captured = target.syncSnapshot().unwrap();
    assert!(target.repairSyncedSnapshot(&captured.token().unwrap(), &authoritative).unwrap());
    assert_eq!(target.syncSnapshot().unwrap().data, authoritative.data);
    drop(target);drop(database);AppDatabase::closeDatabase();
    let database = AppDatabase::getDatabaseWithStorage(crate::RuntimeStorageHost::defaultRuntimeSqliteHost(), target_paths.clone()).unwrap();
    let target = SqlChatSyncStore::newWithStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost(), target_paths, &database).unwrap();
    assert_eq!(target.syncCoverage().unwrap(), target.syncSnapshot().unwrap().covered);
    let mut older_x = upsertOperation(1, "stale");
    older_x.originDeviceId = "delayed-device".into();
    older_x.opId = "delayed-device:1".into();
    older_x.createdAt = 40;
    target.applyOperation(&older_x).unwrap();
    let mut older_y = upsertOperation(2, "independent");
    older_y.originDeviceId = "delayed-device".into();
    older_y.opId = "delayed-device:2".into();
    older_y.createdAt = 40;
    older_y.entityId = "chat-remote:3000".into();
    older_y.payload = serde_json::to_value(ChatSyncPayload {
        chatRows: vec![chat("chat-remote")],
        messageRows: vec![message("chat-remote",3_000,"independent")],
        partRows: vec![messagePart("chat-remote",3_000,"independent")],
        ..Default::default()
    }).unwrap();
    target.applyOperation(&older_y).unwrap();
    target.applyOperation(&older_y).unwrap();
    assert_eq!(database.messagePartDao().getPartsForMessage("chat-remote",2_000,0).unwrap()[0].content,"newest");
    assert_eq!(database.messagePartDao().getPartsForMessage("chat-remote",3_000,0).unwrap()[0].content,"independent");
    AppDatabase::closeDatabase();
}

#[test]
fn same_author_chat_changes_follow_sequence_when_its_clock_moves_backwards() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    for reverse in [false,true] {
        let (_paths,database,store) = openTestStore("chat-clock-rollback");
        let mut first = upsertOperation(1,"first"); first.createdAt = 50;
        let mut second = upsertOperation(2,"second"); second.createdAt = 10;
        let operations = if reverse { vec![second,first] } else { vec![first,second] };
        for operation in operations { store.applyOperation(&operation).unwrap(); }
        assert_eq!(database.messagePartDao().getPartsForMessage("chat-remote",2_000,0).unwrap()[0].content,"second");
        AppDatabase::closeDatabase();
    }
}

/// Stream upserts consume different local auto-increment IDs, but must never require a full snapshot.
#[test]
fn incremental_messages_with_different_local_ids_have_equal_content_digests() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error|error.into_inner());
    let (_, source_database, source) = openTestStore("digest-source");
    let chat_id = "digest-chat";
    insertChatMessage(&source_database, chat_id, 1000, "first");
    let mut delivery = Vec::new();
    for index in 0..4 {
        updateMessagePart(&source_database, chat_id, 1000, format!("chunk-{index}"));
        source.recordMessageSnapshot(chat_id, 1000).unwrap();
        delivery.extend(source.operationsSince(&SyncClock::empty(), &[], 100).unwrap());
    }
    insertChatMessage(&source_database, chat_id, 2000, "second");
    source.recordMessageSnapshot(chat_id, 2000).unwrap();
    delivery.extend(source.operationsSince(&SyncClock::empty(), &[], 100).unwrap());
    let source_snapshot = source.syncSnapshot().unwrap();
    let (_, target_database, target) = openTestStore("digest-target");
    for operation in &delivery { target.applyOperation(operation).unwrap(); }
    let target_snapshot = target.syncSnapshot().unwrap();
    let source_id = source_database.messageDao().getMessageByTimestamp(chat_id, 2000)
        .unwrap().unwrap().messageId;
    let target_id = target_database.messageDao().getMessageByTimestamp(chat_id, 2000)
        .unwrap().unwrap().messageId;
    assert_ne!(source_id, target_id, "fixture must expose independently allocated row IDs");
    assert_eq!(source_snapshot.data.revision, target_snapshot.data.revision);
    assert_ne!(source_snapshot.content_digest().unwrap(), target_snapshot.content_digest().unwrap());

    let source_digest = SqlChatSyncStore::snapshotContentSummary(&source_snapshot).unwrap();
    let target_digest = SqlChatSyncStore::snapshotContentSummary(&target_snapshot).unwrap();
    let source_manifest = source_snapshot.manifest_with_content(source_digest).unwrap();
    let target_manifest = target_snapshot.manifest_with_content(target_digest).unwrap();
    assert_eq!(source.syncManifest().unwrap(), source_manifest);
    assert_eq!(target.syncManifest().unwrap(), target_manifest);
    assert_eq!(source_manifest.digest, target_manifest.digest);
    assert_eq!(source_manifest.contentBytes, target_manifest.contentBytes, "local row IDs must not affect authority size");
    assert_eq!(
        crate::Transaction::compare_manifests(&source_manifest, &target_manifest).unwrap(),
        crate::Transaction::Source::Equal,
    );
    assert_eq!(source_manifest.token, source_snapshot.token().unwrap(), "CAS must still cover physical row IDs");
    let mut changed = target_snapshot.clone();
    changed.data=serde_json::from_slice(&serde_json::to_vec(&changed.data).unwrap()).unwrap();
    let parts = changed.data.values.get_mut("message_parts").unwrap();
    let content = parts["columns"].as_array().unwrap().iter().position(|name| name == "content").unwrap();
    parts["rows"][0][content] = serde_json::json!({"Text":"different business content"});
    assert_ne!(SqlChatSyncStore::snapshotContentSummary(&source_snapshot).unwrap(),
        SqlChatSyncStore::snapshotContentSummary(&changed).unwrap());
    AppDatabase::closeDatabase();
}

/// A writer can change an already indexed key between batches without exposing an intermediate root.
#[test]
fn chat_manifest_releases_dirty_batches_before_publishing() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (_, db, chat) = openTestStore("chat-manifest-batches");
    let store = db.store();
    store.executeBatch("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<150)
        INSERT INTO sync_sql_versions SELECT 'messages','chat',i,-1,i,'writer',i FROM n").unwrap();
    let dataset = chat.dataset();
    store.transaction(|tx| {
        let manifest = crate::Transaction::sql_state::manifest_step(tx, &dataset.owner, dataset.tables)
            .map_err(SqliteStoreError::Message)?;
        assert!(manifest.is_none());
        Ok(())
    }).unwrap();
    assert_eq!(store.queryScalar::<i64>("SELECT count(*) FROM _operit_state_dirty", vec![]).unwrap(), 22);
    store.executeBatch("DELETE FROM sync_sql_versions WHERE timestamp=1").unwrap();
    let manifest = chat.syncManifest().unwrap();
    let full = chat.syncSnapshot().unwrap();
    assert_eq!(manifest, full.manifest_with_content(SqlChatSyncStore::snapshotContentSummary(&full).unwrap()).unwrap());
    AppDatabase::closeDatabase();
}

/// Indexed manifests retain full CAS semantics across direct writes, journal updates and rollback.
#[test]
fn indexed_manifest_matches_snapshot_after_sql_mutations() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (_, database, store) = openTestStore("merkle-manifest");
    insertChatMessage(&database, "manifest-chat", 1000, "before");
    let capture = || {
        let snapshot = store.syncSnapshot().unwrap();
        snapshot.manifest_with_content(SqlChatSyncStore::snapshotContentSummary(&snapshot).unwrap()).unwrap()
    };
    let before = store.syncManifest().unwrap();
    assert_eq!(before, capture());
    let failed: Result<(), SqliteStoreError> = database.store().transaction(|tx| {
        tx.execute("UPDATE message_parts SET content='rolled back'", vec![])?;
        Err(SqliteStoreError::Message("rollback".into()))
    });
    assert!(failed.is_err());
    assert_eq!(store.syncManifest().unwrap(), before);
    database.store().execute("UPDATE message_parts SET content='after'", vec![]).unwrap();
    let changed = store.syncManifest().unwrap();
    assert_ne!(changed.digest, before.digest);
    assert_eq!(changed, capture());
    store.recordMessageSnapshot("manifest-chat", 1000).unwrap();
    let recorded = store.syncManifest().unwrap();
    assert_ne!(recorded.token, changed.token);
    assert_eq!(recorded, capture());
    database.store().execute("UPDATE messages SET messageId=messageId+1000", vec![]).unwrap();
    let local_identity = store.syncManifest().unwrap();
    assert_eq!(local_identity.digest, recorded.digest);
    assert_eq!(local_identity.contentBytes, recorded.contentBytes);
    assert_ne!(local_identity.token, recorded.token);
    assert_eq!(local_identity, capture());
    database.store().execute("ALTER TABLE chats ADD COLUMN merkle_test TEXT", vec![]).unwrap();
    assert_eq!(store.syncManifest().unwrap(), capture());
    assert_ne!(store.syncManifest().unwrap().token, local_identity.token);
    AppDatabase::closeDatabase();
}

#[test]
fn correction_replaces_chat_payloads_with_an_exportable_initializer_and_replays_offline_writes() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|e|e.into_inner());
    let (_,a_db,a) = openTestStore("compact-init-a");
    let first = upsertOperation(1,"A"); let latest = upsertOperation(2,"AB");
    a.applyOperation(&first).unwrap(); a.applyOperation(&latest).unwrap();
    assert_eq!(sqlOperationCount(&a_db),1);
    let (_,b_db,b) = openTestStore("compact-init-b");
    b.applyOperation(&latest).unwrap();
    let (_,offline_db,offline) = openTestStore("compact-init-offline");
    offline.applyOperation(&latest).unwrap();
    let mut pending = upsertOperation(1,"offline");
    pending.originDeviceId = "offline-author".into(); pending.opId = "offline-author:1".into(); pending.createdAt = 30;
    pending.entityId = "chat-remote:3000".into();
    pending.payload = serde_json::to_value(ChatSyncPayload { chatRows:vec![chat("chat-remote")],
        messageRows:vec![message("chat-remote",3000,"offline")],partRows:vec![messagePart("chat-remote",3000,"offline")],..Default::default() }).unwrap();
    offline.applyOperation(&pending).unwrap();
    let a_snapshot = a.syncSnapshot().unwrap(); let b_snapshot = b.syncSnapshot().unwrap();
    let mut authority = a_snapshot.clone(); authority.covered.extend(b_snapshot.covered.iter().cloned());
    for (store,db,capture) in [(&a,&a_db,&a_snapshot),(&b,&b_db,&b_snapshot)] {
        assert!(store.repairSyncedSnapshot(&capture.token().unwrap(),&authority).unwrap());
        assert_eq!(sqlOperationCount(db),0);
        assert!(store.receipt().unwrap().containsSequence("remote-sql",1));
    }
    let initializers = a.operationsSince(&SyncClock::empty(),&[],100).unwrap();
    assert_eq!(initializers.len(),1);
    assert_eq!(initializers,b.operationsSince(&SyncClock::empty(),&[],100).unwrap());
    let mut covered = crate::SyncOperationStore::SyncReceipt::default();
    covered.observe("remote-sql",1);
    covered.observe("remote-sql",2);
    assert!(a.operationIdsSince(&covered,&[]).unwrap().is_empty());
    assert!(a.operationsSince(&covered,&[],100).unwrap().is_empty());
    offline.applyOperation(&initializers[0]).unwrap();
    assert_eq!(offline_db.messagePartDao().getPartsForMessage("chat-remote",2000,0).unwrap()[0].content,"AB");
    assert_eq!(offline_db.messagePartDao().getPartsForMessage("chat-remote",3000,0).unwrap()[0].content,"offline");
    assert_eq!(sqlOperationCount(&offline_db),1);
    let (_,empty_db,empty) = openTestStore("compact-init-empty");
    empty.applyOperation(&initializers[0]).unwrap();
    assert_eq!(empty.syncSnapshot().unwrap().data,authority.data);
    assert_eq!(sqlOperationCount(&empty_db),0);
    let receipt = a.receipt().unwrap();
    assert!(a.operationsSince(&receipt,&[],100).unwrap().is_empty());
    let mut collision = first.clone(); collision.createdAt += 99;
    assert!(a.applyOperation(&collision).is_err());
    a.applyOperation(&first).unwrap(); assert_eq!(sqlOperationCount(&a_db),0);
    AppDatabase::closeDatabase();
}

/// A restore supersedes larger and newer peers, rejects old lineage, and resumes ordinary edits.
#[test]
fn restored_database_baseline_overrides_peers_and_rejects_old_history() {
    use crate::Transaction::{compare_manifests, Source};
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|e| e.into_inner());
    let (_, restored_db, restored) = openTestStore("restore-authority");
    let mut original = upsertOperation(1, "restored");
    original.createdAt = i64::MAX - 10;
    restored.applyOperation(&original).unwrap();
    let old_snapshot = restored.syncSnapshot().unwrap();
    restored.establishRestoreBaseline(None).unwrap();
    assert_eq!(restored_db.store().queryScalar::<i64>("SELECT count(*) FROM _operit_transaction_initialization", vec![]).unwrap(), 0);
    let baseline = restored.syncSnapshot().unwrap();
    assert_eq!(restored.syncManifest().unwrap().token, baseline.token().unwrap());
    let initializers = restored.operationsSince(&SyncClock::empty(), &[], 100).unwrap();
    assert_eq!(initializers.len(), 1);
    assert_eq!(initializers[0].operation, "initialize");
    assert_eq!(sqlOperationCount(&restored_db), 0);

    let (_, peer_db, peer) = openTestStore("restore-peer");
    peer.applyOperation(&original).unwrap();
    let mut future = upsertOperation(2, "much larger remote history that must be replaced");
    future.createdAt = i64::MAX - 1;
    peer.applyOperation(&future).unwrap();
    insertChatMessage(&peer_db, "remote-only", 3000, "must not survive restore");
    peer.recordChatSnapshot("remote-only").unwrap();
    let larger = peer.syncSnapshot().unwrap();
    let a = baseline.manifest().unwrap();
    let b = larger.manifest().unwrap();
    assert!(a.contentBytes < b.contentBytes);
    assert_eq!(compare_manifests(&a, &b).unwrap(), Source::Local);
    assert_eq!(compare_manifests(&b, &a).unwrap(), Source::Remote);
    let required = restored.operationsSince(&peer.receipt().unwrap(), &[], 100).unwrap();
    assert_eq!(required, initializers);

    peer.applyOperation(&initializers[0]).unwrap();
    assert_eq!(peer.syncSnapshot().unwrap().data, baseline.data);
    assert!(peer_db.chatDao().getChatById("remote-only").unwrap().is_none());
    peer.applyOperation(&future).unwrap();
    restored.applyOperation(&future).unwrap();
    let stale_initializer = crate::Transaction::compaction::Initialization::from_snapshot(old_snapshot).operation(CHAT_SYNC_DOMAIN, false).unwrap();
    peer.applyOperation(&stale_initializer).unwrap();
    assert_eq!(peer.syncSnapshot().unwrap().data, baseline.data);
    assert_eq!(restored.syncSnapshot().unwrap().data, baseline.data);

    let receipt = restored.receipt().unwrap();
    insertChatMessage(&peer_db, "chat-remote", 4000, "edit after receiving restored baseline");
    peer.recordMessageSnapshot("chat-remote", 4000).unwrap();
    let edits = peer.operationsSince(&receipt, &[], 100).unwrap();
    assert!(edits.iter().any(|operation| operationRestoration(&operation.originDeviceId).unwrap() == baseline.data.restoration));
    restored.applyOperations(&edits).unwrap();
    assert_eq!(restored_db.messagePartDao().getPartsForMessage("chat-remote", 4000, 0).unwrap()[0].content, "edit after receiving restored baseline");
    assert_eq!(SqlChatSyncStore::snapshotContentSummary(&restored.syncSnapshot().unwrap()).unwrap(),
        SqlChatSyncStore::snapshotContentSummary(&peer.syncSnapshot().unwrap()).unwrap());

    // A restored edit can predate the timestamp of the sealed business state.
    let mut early = edits[0].clone();
    early.createdAt = initializers[0].createdAt - 1;
    let init = initializers[0].clone();
    let planned = [early.clone(), init.clone()].map(crate::SyncOperationStore::PlannedSyncOperation::ready);
    let (page, errors) = crate::SyncOperationStore::readPlannedSyncOperations(planned.into(), 1, usize::MAX, Ok).unwrap();
    assert!(errors.is_empty());
    assert_eq!(page, initializers);
    let incoming = crate::SyncOperationStore::orderForDelivery([early, init]).unwrap();
    assert_eq!(incoming[0], initializers[0]);
    let (_, empty_db, empty) = openTestStore("restore-empty");
    empty.applyOperations(&incoming).unwrap();
    assert_eq!(empty_db.messagePartDao().getPartsForMessage("chat-remote", 4000, 0).unwrap()[0].content, "edit after receiving restored baseline");

    let previous = restored.restoration().unwrap();
    restored_db.store().withDatabaseFile(|| Ok(())).unwrap();
    assert_eq!(restored.restoration().unwrap(), previous);
    restored.establishRestoreBaseline(previous.clone()).unwrap();
    assert!(restored.restoration().unwrap() > previous);
    assert_ne!(restored.operationsSince(&SyncClock::empty(), &[], 100).unwrap()[0].opId, initializers[0].opId);
    AppDatabase::closeDatabase();
}

/// A newer desktop title edit cannot make its smaller chat database authoritative.
#[test]
fn correction_preserves_larger_phone_history_after_a_newer_desktop_edit() {
    use crate::Transaction::{compare_manifests, Source};
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|e|e.into_inner());
    let (_, phone_db, phone) = openTestStore("larger-phone");
    let shared = upsertOperation(1, "shared message");
    phone.applyOperation(&shared).unwrap();
    insertChatMessage(&phone_db, "phone-only-chat", 3000, "phone history must survive");
    phone.recordChatSnapshot("phone-only-chat").unwrap();
    let phone_snapshot = phone.syncSnapshot().unwrap();
    let (_, desktop_db, desktop) = openTestStore("newer-desktop");
    desktop.applyOperation(&shared).unwrap();
    let mut edited = desktop_db.chatDao().getChatById("chat-remote").unwrap().unwrap();
    edited.title = "Edited on Windows".into();
    desktop_db.chatDao().updateChats(vec![edited]).unwrap();
    desktop.recordChatSnapshot("chat-remote").unwrap();
    let desktop_snapshot = desktop.syncSnapshot().unwrap();
    assert!(phone_snapshot.data.revision < desktop_snapshot.data.revision);
    let phone_manifest = phone_snapshot.manifest_with_content(SqlChatSyncStore::snapshotContentSummary(&phone_snapshot).unwrap()).unwrap();
    let desktop_manifest = desktop_snapshot.manifest_with_content(SqlChatSyncStore::snapshotContentSummary(&desktop_snapshot).unwrap()).unwrap();
    assert_eq!(compare_manifests(&phone_manifest, &desktop_manifest).unwrap(), Source::Local);
    assert_eq!(compare_manifests(&desktop_manifest, &phone_manifest).unwrap(), Source::Remote);
    let mut baseline = phone_snapshot.clone();
    baseline.covered.extend(desktop_snapshot.covered.iter().cloned());
    for (store, db, before) in [(&phone, &phone_db, &phone_snapshot), (&desktop, &desktop_db, &desktop_snapshot)] {
        assert!(store.repairSyncedSnapshot(&before.token().unwrap(), &baseline).unwrap());
        assert!(db.chatDao().getChatById("phone-only-chat").unwrap().is_some());
        assert_eq!(db.messagePartDao().getPartsForMessage("phone-only-chat", 3000, 0).unwrap()[0].content, "phone history must survive");
        assert_eq!(db.messagePartDao().getPartsForMessage("chat-remote", 2000, 0).unwrap()[0].content, "shared message");
    }
    assert_eq!(phone.operationsSince(&SyncClock::empty(), &[], 100).unwrap(), desktop.operationsSince(&SyncClock::empty(), &[], 100).unwrap());
    let receipt = phone.receipt().unwrap();
    insertChatMessage(&desktop_db, "phone-only-chat", 4000, "new desktop reply");
    desktop.recordMessageSnapshot("phone-only-chat", 4000).unwrap();
    let newer = desktop.operationsSince(&receipt, &[], 100).unwrap();
    assert!(!newer.is_empty());
    phone.applyOperations(&newer).unwrap();
    assert_eq!(phone_db.messagePartDao().getPartsForMessage("phone-only-chat", 4000, 0).unwrap()[0].content, "new desktop reply");
    assert_eq!(SqlChatSyncStore::snapshotContentSummary(&phone.syncSnapshot().unwrap()).unwrap(), SqlChatSyncStore::snapshotContentSummary(&desktop.syncSnapshot().unwrap()).unwrap());
    AppDatabase::closeDatabase();
}

/// Scope clocks record the last writer of each range, so identical history must not look like drift.
#[test]
fn scope_clocks_and_message_ids_are_excluded_from_business_content() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|e|e.into_inner());
    let (_, phone_db, phone) = openTestStore("clock-phone");
    let (_, desktop_db, desktop) = openTestStore("clock-desktop");
    let shared = upsertOperation(1, "shared message");
    phone.applyOperation(&shared).unwrap();
    desktop.applyOperation(&shared).unwrap();
    phone.recordChatSnapshot("chat-remote").unwrap();
    desktop.recordChatSnapshot("chat-remote").unwrap();

    // Each peer keeps its own last-writer clock and its own autoincrement row identity.
    desktop_db.store().executeBatch("UPDATE sync_sql_versions SET createdAt=createdAt+7000, origin='desktop-writer', sequence=sequence+500;
        UPDATE messages SET messageId=messageId+900;").unwrap();
    let phone_snapshot = phone.syncSnapshot().unwrap();
    let desktop_snapshot = desktop.syncSnapshot().unwrap();
    let wire = |snapshot: &crate::Transaction::Snapshot| serde_json::to_value(snapshot).unwrap()["data"]["values"].clone();
    let (phone_wire, desktop_wire) = (wire(&phone_snapshot), wire(&desktop_snapshot));
    assert_ne!(phone_wire["sync_sql_versions"], desktop_wire["sync_sql_versions"]);
    assert_ne!(phone_wire["messages"], desktop_wire["messages"]);
    assert_eq!(SqlChatSyncStore::snapshotContentSummary(&phone_snapshot).unwrap(),
        SqlChatSyncStore::snapshotContentSummary(&desktop_snapshot).unwrap());
    assert_ne!(phone_snapshot.token().unwrap(), desktop_snapshot.token().unwrap());

    // A genuinely different clock set is still business drift.
    desktop_db.store().execute("DELETE FROM sync_sql_versions", vec![]).unwrap();
    let missing = desktop.syncSnapshot().unwrap();
    assert_ne!(SqlChatSyncStore::snapshotContentSummary(&phone_snapshot).unwrap(),
        SqlChatSyncStore::snapshotContentSummary(&missing).unwrap());
    AppDatabase::closeDatabase();
}


/// Checks live indexed, disk-staged and in-memory content against the same immutable raw snapshot.
fn checkedScopeContent(store: &SqlChatSyncStore) -> (String, u64) {
    let snapshot = store.syncSnapshot().unwrap();
    let token = snapshot.token().unwrap();
    let staged = SqlChatSyncStore::snapshotContentSummary(&snapshot).unwrap();
    let mut memory = snapshot.clone();
    memory.data = serde_json::from_slice(&serde_json::to_vec(&snapshot.data).unwrap()).unwrap();
    assert_eq!(staged, SqlChatSyncStore::snapshotContentSummary(&memory).unwrap());
    let manifest = store.syncManifest().unwrap();
    assert_eq!(manifest, snapshot.manifest_with_content(staged.clone()).unwrap());
    assert_eq!(manifest.token, token, "projection must preserve full raw CAS");
    staged
}

/// Terminal chat deletion dominates the old message keys even if the peer never saw the chat.
#[test]
fn terminal_chat_deletion_converges_without_retired_message_clocks() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (_, database, source) = openTestStore("terminal-scope-source");
    insertChatMessage(&database, "deleted-chat", 100, "retired");
    source.recordChatSnapshot("deleted-chat").unwrap();
    checkedScopeContent(&source);
    assert!(source.deleteChat("deleted-chat").unwrap());
    let operations = source.operationsSince(&SyncClock::empty(), &[], 100).unwrap();
    assert_eq!(operations.len(), 1);
    let expected = checkedScopeContent(&source);
    let (_, _database, target) = openTestStore("terminal-scope-offline");
    target.applyOperations(&operations).unwrap();
    assert!(target.chatIsDeleted("deleted-chat").unwrap());
    assert_eq!(expected, checkedScopeContent(&target));
    AppDatabase::closeDatabase();
}

/// An offline peer receives only the range tombstone after two message writes have been retired.
#[test]
fn range_deleted_write_clocks_do_not_diverge_after_offline_compaction() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (_, source_db, source) = openTestStore("range-content-source");
    let mut seed = upsertOperation(1, "");
    seed.createdAt = 100;
    seed.entityType = "chat".into();
    seed.entityId = "chat-remote".into();
    seed.payload = serde_json::to_value(ChatSyncPayload { chatRows: vec![chat("chat-remote")], ..Default::default() }).unwrap();
    source.applyOperation(&seed).unwrap();
    for (sequence, time) in [(2, 2000), (3, 3000)] {
        let mut write = upsertOperation(sequence, "retired content");
        write.createdAt = 100 - sequence;
        write.entityId = format!("chat-remote:{time}");
        write.payload = serde_json::to_value(ChatSyncPayload {
            messageRows: vec![message("chat-remote", time, "retired content")],
            partRows: vec![messagePart("chat-remote", time, "retired content")], ..Default::default()
        }).unwrap();
        source.applyOperation(&write).unwrap();
    }
    checkedScopeContent(&source); // Install the live index before the tombstone arrives.
    let mut deletion = upsertOperation(4, "");
    deletion.createdAt = 10; // Same-author sequence must win even after a clock rollback.
    deletion.entityType = "messages".into();
    deletion.entityId = "chat-remote".into();
    deletion.operation = "delete".into();
    deletion.semantics = SyncOperationSemantics::Transaction;
    deletion.payload = serde_json::to_value(ChatSyncPayload {
        deletions: [DELETE_MESSAGES_FROM, DELETE_VARIANTS_FROM].map(|kind| ChatSyncDeletion {
            tableName: kind.into(), chatId: "chat-remote".into(), messageTimestamp: Some(2000), variantIndex: None,
        }).into(), ..Default::default()
    }).unwrap();
    source.applyOperation(&deletion).unwrap();
    let delivery = source.operationsSince(&SyncClock::empty(), &[], 100).unwrap();
    assert!(delivery.iter().any(|operation| operation.opId == deletion.opId));
    assert!(delivery.iter().all(|operation| exportedPayload(operation).messageRows.is_empty()), "deleted originals must already be retired");
    assert_eq!(source_db.store().queryScalar::<i64>("SELECT count(*) FROM sync_sql_versions WHERE kind='messages'", vec![]).unwrap(), 2);
    let expected = checkedScopeContent(&source);
    let source_token = source.syncSnapshot().unwrap().token().unwrap();

    let (_, target_db, target) = openTestStore("range-content-offline");
    target.applyOperations(&delivery).unwrap();
    assert_eq!(target_db.store().queryScalar::<i64>("SELECT count(*) FROM sync_sql_versions WHERE kind='messages'", vec![]).unwrap(), 0);
    assert_eq!(expected, checkedScopeContent(&target), "two obsolete write keys must not add content bytes or change the digest");
    assert_ne!(source_token, target.syncSnapshot().unwrap().token().unwrap());
    // Removing a real tombstone remains business drift, unlike removing its dominated writes.
    target_db.store().execute("DELETE FROM sync_sql_versions WHERE kind='delete:messages_from'", vec![]).unwrap();
    assert_ne!(expected, checkedScopeContent(&target));
    AppDatabase::closeDatabase();
}

/// Tombstone changes reproject only covered clocks, and old indices upgrade without rebuilding body tables.
#[test]
fn scope_content_index_tracks_deletion_changes_and_upgrades_existing_data() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (_, database, store) = openTestStore("scope-content-index");
    store.applyOperation(&upsertOperation(1, "unchanged body")).unwrap();
    database.store().executeBatch("INSERT INTO sync_sql_versions VALUES
        ('messages','chat-remote',3000,-1,100,'remote-sql',2),
        ('messages','chat-remote',4000,-1,1,'remote-sql',20),
        ('messages','other-chat',3000,-1,1,'remote-sql',2),
        ('message_variants','chat-remote',3000,1,100,'remote-sql',2);").unwrap();
    let before = checkedScopeContent(&store);
    database.store().executeBatch("INSERT INTO sync_sql_versions VALUES('delete:messages_from','chat-remote',3000,-1,10,'remote-sql',10)").unwrap();
    let dirty = database.store().queryRows("SELECT key FROM _operit_state_dirty WHERE name='sync_sql_versions' ORDER BY key", vec![]).unwrap();
    assert_eq!(dirty.len(), 4, "only the tombstone and its three covered write keys become dirty");
    let deleted = checkedScopeContent(&store);
    assert_ne!(before, deleted);
    assert_eq!(database.store().queryScalar::<i64>("SELECT count(*) FROM _operit_state_rows WHERE name='sync_sql_versions' AND content IS NULL", vec![]).unwrap(), 2,
        "same-author later writes survive an older range deletion, regardless of wall clock");

    // Emulate the historical index definition, with stale content for the dominated clocks.
    database.store().executeBatch("CREATE TABLE observed_scope_rebuilds(name TEXT);
        CREATE TRIGGER observe_scope_rebuild AFTER DELETE ON _operit_state_rows WHEN OLD.name!='sync_sql_versions'
            BEGIN INSERT INTO observed_scope_rebuilds VALUES(OLD.name); END;
        UPDATE _operit_state_rows SET content=raw,content_bytes=raw_bytes WHERE name='sync_sql_versions' AND content IS NULL;
        UPDATE _operit_state_tables SET definition='old-scope-projection' WHERE name='sync_sql_versions';
        UPDATE _operit_state_layout SET schema_version=-1;").unwrap();
    let raw = store.syncSnapshot().unwrap().token().unwrap();
    assert_eq!(deleted, checkedScopeContent(&store));
    assert_eq!(raw, store.syncSnapshot().unwrap().token().unwrap());
    assert_eq!(database.store().queryScalar::<i64>("SELECT count(*) FROM observed_scope_rebuilds", vec![]).unwrap(), 0);

    // Moving and then removing a deletion must restore the keys in its old scope as well.
    database.store().execute("UPDATE sync_sql_versions SET timestamp=5000 WHERE kind='delete:messages_from'", vec![]).unwrap();
    checkedScopeContent(&store);
    assert_eq!(database.store().queryScalar::<i64>("SELECT count(*) FROM _operit_state_rows WHERE name='sync_sql_versions' AND content IS NULL", vec![]).unwrap(), 0);
    database.store().execute("DELETE FROM sync_sql_versions WHERE kind='delete:messages_from'", vec![]).unwrap();
    assert_eq!(before, checkedScopeContent(&store));
    // A non-dominated key remains meaningful even if it has no current message body.
    database.store().execute("DELETE FROM sync_sql_versions WHERE kind='messages' AND chatId='other-chat'", vec![]).unwrap();
    assert_ne!(before, checkedScopeContent(&store));
    AppDatabase::closeDatabase();
}
