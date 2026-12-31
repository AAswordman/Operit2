//! Production journal regressions: restart, atomic identity validation and legacy handover.
use std::{path::PathBuf, sync::Arc};
use operit_host_api::{RuntimeStorageHost, SqliteValue};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_store::SyncOperationStore::{SyncClock, SyncOperation, SyncOperationKnowledge, SyncOperationSemantics, SyncOperationStore};
use serde_json::json;

const ROOT: &str = "runtime/sync";
struct Fixture { root: PathBuf, host: Arc<NativeRuntimeStorageHost> }
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("operit-production-journal-{}", uuid::Uuid::new_v4()));
        let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
        Self { root, host }
    }
    fn journal(&self) -> SyncOperationStore { SyncOperationStore::new(self.host.clone(), ROOT) }
    fn reopen(&self) -> SyncOperationStore {
        SyncOperationStore::new(Arc::new(NativeRuntimeStorageHost::new(self.root.join("runtime"), self.root.join("workspaces"))), ROOT)
    }
}
impl Drop for Fixture { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); } }

fn operation(origin: &str, sequence: i64) -> SyncOperation {
    SyncOperation {
        opId: format!("{origin}:{sequence}"), originDeviceId: origin.into(), sequence,
        domain: "test_sql".into(), entityType: "record".into(), entityId: "example".into(),
        operation: "transaction".into(), semantics: SyncOperationSemantics::Transaction,
        payload: json!({"value":sequence}), createdAt: sequence * 10, schemaVersion: 1,
    }
}

/// Retained old originals upgrade their identity atomically, independently of JSON map features.
#[tokio::test]
async fn insertion_order_fingerprints_upgrade_from_retained_originals() {
    use sha2::{Digest, Sha256};
    for completion in [false, true] {
        let fixture = Fixture::new();
        let mut original = operation("author", 242);
        original.payload = serde_json::from_str(r#"{"commandId":"242","spaceId":"space","issuerNodeId":"author","command":{"z":2,"a":1}}"#).unwrap();
        fixture.journal().appendUnobservedOperation(&original).await.unwrap();
        let mut raw: SyncOperation<Box<serde_json::value::RawValue>> =
            serde_json::from_str(&serde_json::to_string(&original).unwrap()).unwrap();
        raw.payload = serde_json::value::RawValue::from_string(r#"{"commandId":"242","spaceId":"space","issuerNodeId":"author","command":{"z":2,"a":1}}"#.into()).unwrap();
        let content = serde_json::to_string(&raw).unwrap();
        let legacy = format!("{:x}", Sha256::digest(content.as_bytes()));
        let sql = rusqlite::Connection::open(fixture.root.join("runtime/sync/transactions.sqlite")).unwrap();
        sql.execute("UPDATE originals SET original=?1,fingerprint=?2", rusqlite::params![content,legacy]).unwrap();
        sql.execute("INSERT INTO journal_work SELECT id,1 FROM originals", []).unwrap();
        sql.execute("INSERT INTO legacy_fingerprints VALUES(?1,?2)",rusqlite::params![original.opId,legacy]).unwrap();
        sql.execute("INSERT INTO _operit_compacted VALUES(?1,?2,?3,?4,?5,0)",
            rusqlite::params![original.opId,original.originDeviceId,original.sequence,original.createdAt,legacy]).unwrap();
        original.payload.sort_all_objects();
        let journal = fixture.reopen();
        if completion { journal.completeOperations(std::slice::from_ref(&original)).await.unwrap(); }
        else { journal.appendUnobservedOperation(&original).await.unwrap(); }
        journal.appendUnobservedOperation(&original).await.unwrap();
        for table in ["originals","legacy_fingerprints","_operit_compacted"] {
            let fingerprint: String = sql.query_row(&format!("SELECT fingerprint FROM {table} WHERE id=?1"),
                [&original.opId], |row|row.get(0)).unwrap();
            assert_eq!(fingerprint,operit_store::Transaction::digest(&original).unwrap());
        }
        let mut conflict = original.clone();
        conflict.payload["command"]["a"] = json!(999);
        assert!(journal.appendUnobservedOperation(&conflict).await.is_err());
        assert_eq!(sql.query_row("SELECT count(*) FROM originals",[],|row|row.get::<_,i64>(0)).unwrap(),1);
        drop(sql);
    }
}

/// A damaged retained original cannot authorize replacing an immutable identity during upgrade.
#[tokio::test]
async fn legacy_fingerprint_upgrade_rejects_corrupt_local_evidence() {
    let fixture = Fixture::new();
    let original = operation("author",1);
    fixture.journal().appendUnobservedOperation(&original).await.unwrap();
    let mut altered = original.clone();
    altered.payload = json!({"z":2,"a":1});
    let sql = rusqlite::Connection::open(fixture.root.join("runtime/sync/transactions.sqlite")).unwrap();
    sql.execute("UPDATE originals SET original=?1",[serde_json::to_string(&altered).unwrap()]).unwrap();
    assert!(fixture.reopen().appendUnobservedOperation(&altered).await.is_err());
    let fingerprint: String = sql.query_row("SELECT fingerprint FROM originals",[],|row|row.get(0)).unwrap();
    assert_eq!(fingerprint,operit_store::Transaction::digest(&original).unwrap());
    drop(sql);
}

#[tokio::test]
async fn pending_and_sparse_receipts_survive_restart_without_a_file_ledger() {
    let fixture = Fixture::new();
    let op = operation("peer", 3);
    let journal = fixture.journal();
    journal.receiveOperations(&[op.clone()]).await.unwrap();
    drop(journal);
    let journal = fixture.reopen();
    assert_eq!(journal.pendingOperations().await.unwrap(), vec![op.clone()]);
    let receipt = journal.receipt().await.unwrap();
    assert!(receipt.containsSequence("peer", 3));
    assert!(!receipt.containsSequence("peer", 1));
    assert_eq!(receipt.sequenceFor("peer"), 0);
    assert_eq!(journal.operationsSince(&SyncClock::empty(), &[], 10).await.unwrap(), vec![op]);
    assert!(!fixture.host.exists(&format!("{ROOT}/receive_state.json")).unwrap());
    assert!(!fixture.host.exists(&format!("{ROOT}/pending")).unwrap());
    assert!(!fixture.host.exists(&format!("{ROOT}/operations")).unwrap());
}

/// Upgrade both legacy work states and confirm without writing the immutable records.
#[tokio::test]
async fn inline_journal_work_migrates_and_completion_leaves_originals_untouched() {
    let fixture = Fixture::new();
    let operations = [operation("peer", 1), operation("peer", 3), operation("peer", 4)];
    fixture.journal().appendUnobservedOperations(&operations).await.unwrap();
    let mut db = fixture.host.openTransactionDatabase("runtime/sync/transactions.sqlite").unwrap();
    db.executeBatch("ALTER TABLE originals ADD COLUMN pending INTEGER NOT NULL DEFAULT 0;
        UPDATE originals SET pending=1 WHERE sequence=3;
        UPDATE originals SET pending=2 WHERE sequence=4;
        CREATE INDEX originals_pending ON originals(pending,domain);
        CREATE TRIGGER old_work_check BEFORE UPDATE ON originals BEGIN SELECT RAISE(ABORT,'unexpected original update'); END;").unwrap();
    drop(db);
    let journal = fixture.reopen();
    assert_eq!(journal.pendingOperations().await.unwrap(), operations[1..2]);
    assert_eq!(journal.skippedOperations().await.unwrap(), operations[2..]);
    journal.completeOperations(&operations).await.unwrap();
    assert_eq!(journal_scalar(&fixture, "SELECT count(*) FROM journal_work"), 0);
    assert_eq!(fixture.reopen().operationsSince(&SyncClock::empty(), &[], 10).await.unwrap(), operations);
}

/// An old incompatible file retains its receipt and fingerprint when admission rules migrate.
#[tokio::test]
async fn legacy_nonportable_files_retire_once_and_reject_conflicting_redelivery() {
    let fixture = Fixture::new();
    let journal = fixture.journal();
    let mut original = operation("file-peer", 1);
    original.domain = "runtime_file".into();
    original.entityType = "file".into();
    original.entityId = "workspaces/project/good.txt".into();
    original.operation = "upsert".into();
    original.semantics = SyncOperationSemantics::EntityState;
    journal.receiveOperations(&[original.clone()]).await.unwrap();
    original.entityId = "workspaces/project/old?.txt".into();
    let sql = rusqlite::Connection::open(fixture.root.join("runtime/sync/transactions.sqlite")).unwrap();
    sql.execute("UPDATE originals SET target=?1,original=?2,fingerprint=?3,header=json_set(header,'$.entity_id',?1)",
        rusqlite::params![original.entityId, serde_json::to_string(&original).unwrap(), operit_store::Transaction::digest(&original).unwrap()]).unwrap();
    sql.execute("DELETE FROM journal_meta WHERE key='portable_file_admission'", []).unwrap();
    drop(sql);
    let reopened = fixture.reopen();
    assert!(reopened.pendingOperations().await.unwrap().is_empty());
    assert!(reopened.receipt().await.unwrap().containsSequence("file-peer", 1));
    reopened.receiveOperations(&[original.clone()]).await.unwrap();
    original.payload = json!({"value":"conflict"});
    assert!(reopened.receiveOperations(&[original]).await.is_err());
    assert!(fixture.reopen().pendingOperations().await.unwrap().is_empty());
}

#[tokio::test]
async fn identity_collision_rolls_back_the_whole_batch_in_both_orders() {
    for conflict_first in [false, true] {
        let fixture = Fixture::new();
        let journal = fixture.journal();
        let original = operation("peer", 1);
        journal.receiveOperations(&[original.clone()]).await.unwrap();
        let mut conflict = original.clone();
        conflict.payload = json!({"value":"changed original"});
        let fresh = operation("peer", 2);
        let batch = if conflict_first { vec![conflict, fresh] } else { vec![fresh, conflict] };
        assert!(journal.receiveOperations(&batch).await.is_err());
        let reopened = fixture.reopen();
        assert_eq!(reopened.pendingOperations().await.unwrap(), vec![original]);
        assert!(!reopened.receipt().await.unwrap().containsSequence("peer", 2));
    }
}

#[tokio::test]
async fn completion_preserves_the_original_for_export_and_rejects_changed_redelivery() {
    let fixture = Fixture::new();
    let journal = fixture.journal();
    let op = operation("peer", 1);
    journal.receiveOperations(&[op.clone()]).await.unwrap();
    journal.completeOperations(&[op.clone()]).await.unwrap();
    drop(journal);
    let journal = fixture.reopen();
    assert!(journal.pendingOperations().await.unwrap().is_empty());
    assert_eq!(journal.operationsSince(&SyncClock::empty(), &[], 10).await.unwrap(), vec![op.clone()]);
    journal.receiveOperations(&[op.clone()]).await.unwrap();
    assert!(journal.pendingOperations().await.unwrap().is_empty());
    let mut changed = op;
    changed.createdAt += 1;
    assert!(journal.receiveOperations(&[changed]).await.is_err());
}

#[tokio::test]
async fn legacy_handover_imports_pending_before_deleting_original_files() {
    let fixture = Fixture::new();
    let journal = fixture.journal();
    let archived = operation("peer", 1);
    let pending = operation("peer", 3);
    let legacy = format!("{}\n", serde_json::to_string(&archived).unwrap());
    let log = journal.operationsPath("peer");
    fixture.host.writeBytesAtomically(&log, legacy.as_bytes()).unwrap();
    fixture.host.writeBytesAtomically(&format!("{ROOT}/devices.json"), br#"["peer"]"#).unwrap();
    let received = serde_json::to_vec(&json!({
        "receipt":{"ranges":{"peer":[[1,1],[3,3]]}}, "pending":{pending.opId.clone(): pending.clone()}
    })).unwrap();
    fixture.host.writeBytesAtomically(&format!("{ROOT}/receive_state.json"), &received).unwrap();
    assert_eq!(journal.pendingOperations().await.unwrap(), vec![pending.clone()]);
    journal.completeOperations(&[pending]).await.unwrap();
    journal.receiveOperations(&[operation("peer", 4)]).await.unwrap();
    assert!(!fixture.host.exists(&log).unwrap());
    assert!(!fixture.host.exists(&format!("{ROOT}/receive_state.json")).unwrap());
    let receipt = fixture.reopen().receipt().await.unwrap();
    assert!(receipt.containsSequence("peer", 1));
    assert!(!receipt.containsSequence("peer", 2));
    assert!(receipt.containsSequence("peer", 3));
    assert!(receipt.containsSequence("peer", 4));
}

#[tokio::test]
async fn failed_legacy_import_resets_once_before_deleting_retired_files() {
    let fixture = Fixture::new();
    let journal = fixture.journal();
    let op = operation("peer", 1);
    let valid = format!("{}\n", serde_json::to_string(&op).unwrap());
    let log = journal.operationsPath("peer");
    fixture.host.writeBytesAtomically(&log, format!("{valid}broken-json\n").as_bytes()).unwrap();
    fixture.host.writeBytesAtomically(&format!("{ROOT}/devices.json"), br#"["peer"]"#).unwrap();
    assert!(!journal.receipt().await.unwrap().containsSequence("peer", 1));
    assert!(!fixture.host.exists(&log).unwrap());
    let mut sql = fixture.host.openTransactionDatabase(&format!("{ROOT}/transactions.sqlite")).unwrap();
    assert_eq!(sql.query("SELECT COUNT(*) FROM originals", vec![]).unwrap()[0].valueAt(0).unwrap(), &SqliteValue::Integer(0));
    fixture.host.writeBytesAtomically(&log, valid.as_bytes()).unwrap();
    drop(journal);
    let journal = fixture.reopen();
    assert!(!journal.receipt().await.unwrap().containsSequence("peer", 1));
    assert!(journal.operationsSince(&SyncClock::empty(), &[], 10).await.unwrap().is_empty());
    assert!(!fixture.host.exists(&log).unwrap());
}

/// Reads a scalar from the production database without changing its page layout.
fn journal_scalar(fixture: &Fixture, sql: &str) -> i64 {
    fixture.host.openTransactionDatabase(&format!("{ROOT}/transactions.sqlite")).unwrap()
        .query(sql, vec![]).unwrap()[0].valueAt(0).unwrap().asI64().unwrap()
}

/// Seeds the shared SQL rows retained by versions preceding direct owner reception.
async fn legacy_sql(fixture: &Fixture, journal: &SyncOperationStore, operations: &[SyncOperation]) {
    journal.appendUnobservedOperations(operations).await.unwrap();
    fixture.host.openTransactionDatabase(&format!("{ROOT}/transactions.sqlite")).unwrap()
        .executeBatch("INSERT OR REPLACE INTO journal_work SELECT id,1 FROM originals WHERE domain IN ('chat','plugin_storage')").unwrap();
}

/// Existing installations release obsolete commit IDs while retaining sparse pending receipts.
#[tokio::test]
async fn disk_upgrade_reclaims_unused_commit_history_and_preserves_pending() {
    let fixture = Fixture::new();
    let original = operation("offline", 3);
    let journal = fixture.journal();
    journal.receiveOperations(&[original.clone()]).await.unwrap();
    drop(journal);
    let mut sql = fixture.host.openTransactionDatabase(&format!("{ROOT}/transactions.sqlite")).unwrap();
    sql.executeBatch("PRAGMA auto_vacuum=NONE; VACUUM;
        CREATE TABLE IF NOT EXISTS transaction_commits(id TEXT PRIMARY KEY);
        WITH RECURSIVE numbers(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM numbers WHERE n<8192)
        INSERT INTO transaction_commits SELECT printf('%08d',n)||hex(zeroblob(128)) FROM numbers;").unwrap();
    drop(sql);
    let file = fixture.root.join("runtime/sync/transactions.sqlite");
    let before = std::fs::metadata(&file).unwrap().len();
    let journal = fixture.reopen();
    assert_eq!(journal.pendingOperations().await.unwrap(), vec![original.clone()]);
    assert_eq!(journal_scalar(&fixture, "SELECT COUNT(*) FROM sqlite_master WHERE name='transaction_commits'"), 0);
    assert_eq!(journal_scalar(&fixture, "PRAGMA auto_vacuum"), 2);
    let after = std::fs::metadata(&file).unwrap().len();
    println!("SYNC_DISK upgrade before={before} after={after}");
    assert!(after < before / 4, "upgrade left obsolete ledger pages allocated");
    let receipt = journal.receipt().await.unwrap();
    assert!(receipt.containsSequence("offline", 3));
    assert!(!receipt.containsSequence("offline", 2));
    let mut conflict = original;
    conflict.payload = json!({"changed":true});
    assert!(journal.receiveOperations(&[conflict]).await.is_err());
}

/// Routine maintenance returns retired payload pages to disk without losing identity verification.
#[tokio::test]
async fn disk_maintenance_shrinks_retired_payloads_across_repeated_sync_batches() {
    let fixture = Fixture::new();
    let pending = operation("offline", 3);
    let mut settled = Vec::new();
    for batch in 0..3 {
        let journal = fixture.reopen();
        journal.receiveOperations(&[pending.clone()]).await.unwrap();
        let originals = (1..=16).map(|index| {
            let mut original = operation("peer:sql", batch * 16 + index);
            original.domain = "chat".into();
            original.payload = json!({"content":"x".repeat(128 * 1024)});
            original
        }).collect::<Vec<_>>();
        legacy_sql(&fixture,&journal,&originals).await;
        let file = fixture.root.join("runtime/sync/transactions.sqlite");
        let before = std::fs::metadata(&file).unwrap().len();
        journal.completeOperations(&originals).await.unwrap();
        journal.collectBlobs(None).await;
        let after = std::fs::metadata(&file).unwrap().len();
        println!("SYNC_DISK batch={batch} before={before} after={after}");
        assert!(after < before / 3, "retired payload space was not returned: {before} -> {after}");
        settled.push(after);
        assert_eq!(journal.receiveOperations(&originals).await.unwrap().len(),originals.len()+1);
        assert_eq!(journal.pendingOperations().await.unwrap(), vec![pending.clone()]);
        assert!(journal.receipt().await.unwrap().containsSequence("peer:sql", (batch + 1) * 16));
        let mut conflict = originals[0].clone();
        conflict.payload = json!({"changed":true});
        assert!(journal.appendUnobservedOperation(&conflict).await.is_err());
    }
    assert!(settled[2] < settled[0] + 128 * 1024, "retired batches accumulated on disk: {settled:?}");
    assert_eq!(journal_scalar(&fixture, "SELECT COUNT(*) FROM originals"), 1);
}

/// Ordinary preference commits must not create a permanent row for each completed handoff.
#[tokio::test]
async fn disk_counter_commits_do_not_accumulate_unused_handoff_ids() {
    use operit_store::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore};
    operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(
        operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new()));
    let fixture = Fixture::new();
    let store = PreferencesDataStore::newWithStorage(fixture.host.clone(), "runtime/config/preferences/api_settings.json");
    let key = stringPreferencesKey("token_input_test");
    for _ in 0..64 { store.try_edit_result(|values| values.incrementInteger(&key, 1)).await.unwrap(); }
    assert_eq!(store.data().await.unwrap().get(&key), Some(&json!(64)));
    assert_eq!(journal_scalar(&fixture, "SELECT COUNT(*) FROM sqlite_master WHERE name='transaction_commits'"), 0);
    drop(store);
    let reopened = PreferencesDataStore::newWithStorage(fixture.host.clone(), "runtime/config/preferences/api_settings.json");
    assert_eq!(reopened.data().await.unwrap().get(&key), Some(&json!(64)));
}

/// A large backlog is reclaimed in bounded passes rather than one full rebuild per write.
#[tokio::test]
async fn disk_maintenance_limits_each_pass_and_reuses_the_existing_throttle() {
    let fixture = Fixture::new();
    let journal = fixture.journal();
    let originals = (1..=80).map(|sequence| {
        let mut original = operation("bulk:sql", sequence);
        original.domain = "chat".into();
        original.payload = json!({"content":"x".repeat(128 * 1024)});
        original
    }).collect::<Vec<_>>();
    legacy_sql(&fixture,&journal,&originals).await;
    journal.completeOperations(&originals).await.unwrap();
    let file = fixture.root.join("runtime/sync/transactions.sqlite");
    let before = std::fs::metadata(&file).unwrap().len();
    journal.collectBlobs(None).await;
    let after = std::fs::metadata(&file).unwrap().len();
    let reclaimed = before - after;
    println!("SYNC_DISK budget before={before} after={after} reclaimed={reclaimed}");
    assert!(reclaimed >= 3 * 1024 * 1024 && reclaimed <= 4 * 1024 * 1024 + 64 * 1024);
    assert!(journal_scalar(&fixture, "PRAGMA freelist_count") > 0);
    journal.collectBlobs(None).await;
    assert_eq!(std::fs::metadata(&file).unwrap().len(), after);
    assert!(journal.receipt().await.unwrap().containsSequence("bulk:sql", 80));
}
