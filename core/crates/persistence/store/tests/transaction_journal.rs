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

#[test]
fn pending_and_sparse_receipts_survive_restart_without_a_file_ledger() {
    let fixture = Fixture::new();
    let op = operation("peer", 3);
    let journal = fixture.journal();
    journal.receiveOperations(&[op.clone()]).unwrap();
    drop(journal);
    let journal = fixture.reopen();
    assert_eq!(journal.pendingOperations().unwrap(), vec![op.clone()]);
    let receipt = journal.receipt().unwrap();
    assert!(receipt.containsSequence("peer", 3));
    assert!(!receipt.containsSequence("peer", 1));
    assert_eq!(receipt.sequenceFor("peer"), 0);
    assert_eq!(journal.operationsSince(&SyncClock::empty(), &[], 10).unwrap(), vec![op]);
    assert!(!fixture.host.exists(&format!("{ROOT}/receive_state.json")).unwrap());
    assert!(!fixture.host.exists(&format!("{ROOT}/pending")).unwrap());
    assert!(!fixture.host.exists(&format!("{ROOT}/operations")).unwrap());
}

#[test]
fn identity_collision_rolls_back_the_whole_batch_in_both_orders() {
    for conflict_first in [false, true] {
        let fixture = Fixture::new();
        let journal = fixture.journal();
        let original = operation("peer", 1);
        journal.receiveOperations(&[original.clone()]).unwrap();
        let mut conflict = original.clone();
        conflict.payload = json!({"value":"changed original"});
        let fresh = operation("peer", 2);
        let batch = if conflict_first { vec![conflict, fresh] } else { vec![fresh, conflict] };
        assert!(journal.receiveOperations(&batch).is_err());
        let reopened = fixture.reopen();
        assert_eq!(reopened.pendingOperations().unwrap(), vec![original]);
        assert!(!reopened.receipt().unwrap().containsSequence("peer", 2));
    }
}

#[test]
fn completion_preserves_the_original_for_export_and_rejects_changed_redelivery() {
    let fixture = Fixture::new();
    let journal = fixture.journal();
    let op = operation("peer", 1);
    journal.receiveOperations(&[op.clone()]).unwrap();
    journal.completeOperations(&[op.clone()]).unwrap();
    drop(journal);
    let journal = fixture.reopen();
    assert!(journal.pendingOperations().unwrap().is_empty());
    assert_eq!(journal.operationsSince(&SyncClock::empty(), &[], 10).unwrap(), vec![op.clone()]);
    journal.receiveOperations(&[op.clone()]).unwrap();
    assert!(journal.pendingOperations().unwrap().is_empty());
    let mut changed = op;
    changed.createdAt += 1;
    assert!(journal.receiveOperations(&[changed]).is_err());
}

#[test]
fn legacy_handover_imports_pending_before_deleting_original_files() {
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
    assert_eq!(journal.pendingOperations().unwrap(), vec![pending.clone()]);
    journal.completeOperations(&[pending]).unwrap();
    journal.receiveOperations(&[operation("peer", 4)]).unwrap();
    assert!(!fixture.host.exists(&log).unwrap());
    assert!(!fixture.host.exists(&format!("{ROOT}/receive_state.json")).unwrap());
    let receipt = fixture.reopen().receipt().unwrap();
    assert!(receipt.containsSequence("peer", 1));
    assert!(!receipt.containsSequence("peer", 2));
    assert!(receipt.containsSequence("peer", 3));
    assert!(receipt.containsSequence("peer", 4));
}

#[test]
fn failed_legacy_import_resets_once_before_deleting_retired_files() {
    let fixture = Fixture::new();
    let journal = fixture.journal();
    let op = operation("peer", 1);
    let valid = format!("{}\n", serde_json::to_string(&op).unwrap());
    let log = journal.operationsPath("peer");
    fixture.host.writeBytesAtomically(&log, format!("{valid}broken-json\n").as_bytes()).unwrap();
    fixture.host.writeBytesAtomically(&format!("{ROOT}/devices.json"), br#"["peer"]"#).unwrap();
    assert!(!journal.receipt().unwrap().containsSequence("peer", 1));
    assert!(!fixture.host.exists(&log).unwrap());
    let mut sql = fixture.host.openTransactionDatabase(&format!("{ROOT}/transactions.sqlite")).unwrap();
    assert_eq!(sql.query("SELECT COUNT(*) FROM originals", vec![]).unwrap()[0].valueAt(0).unwrap(), &SqliteValue::Integer(0));
    fixture.host.writeBytesAtomically(&log, valid.as_bytes()).unwrap();
    drop(journal);
    let journal = fixture.reopen();
    assert!(!journal.receipt().unwrap().containsSequence("peer", 1));
    assert!(journal.operationsSince(&SyncClock::empty(), &[], 10).unwrap().is_empty());
    assert!(!fixture.host.exists(&log).unwrap());
}

/// Reads a scalar from the production database without changing its page layout.
fn journal_scalar(fixture: &Fixture, sql: &str) -> i64 {
    fixture.host.openTransactionDatabase(&format!("{ROOT}/transactions.sqlite")).unwrap()
        .query(sql, vec![]).unwrap()[0].valueAt(0).unwrap().asI64().unwrap()
}

/// Reads one text column from the production database.
fn journal_text(fixture: &Fixture, sql: &str) -> String {
    fixture.host.openTransactionDatabase(&format!("{ROOT}/transactions.sqlite")).unwrap()
        .query(sql, vec![]).unwrap()[0].valueAt(0).unwrap().asString().unwrap()
}

/// Simulates a fingerprint written by a build that serialized the payload with a
/// different object key order: same content, different bytes.
fn fabricate_fingerprint_drift(fixture: &Fixture, id: &str) {
    fixture.host.openTransactionDatabase(&format!("{ROOT}/transactions.sqlite")).unwrap()
        .execute("UPDATE originals SET fingerprint='fabricated-dialect-fingerprint' WHERE id=?1",
            vec![SqliteValue::Text(id.to_string())]).unwrap();
}

/// Cross-build redeliveries serialize equal payloads with different object key orders
/// (serialization dialect). A redelivery that is logically equal must heal the stored
/// row instead of wedging every later exchange with "Conflicting immutable operation".
#[test]
fn logically_equal_redelivery_heals_a_completed_row_across_fingerprint_drift() {
    let fixture = Fixture::new();
    let journal = fixture.journal();
    let op = operation("peer", 1);
    journal.receiveOperations(&[op.clone()]).unwrap();
    journal.completeOperations(&[op.clone()]).unwrap();
    fabricate_fingerprint_drift(&fixture, &op.opId);
    journal.receiveOperations(&[op.clone()]).unwrap();
    let fingerprint = journal_text(&fixture, "SELECT fingerprint FROM originals WHERE id='peer:1'");
    assert_ne!(fingerprint, "fabricated-dialect-fingerprint");
    assert_eq!(journal_scalar(&fixture, "SELECT pending FROM originals WHERE id='peer:1'"), 0);
    assert_eq!(journal.pendingOperations().unwrap(), Vec::<SyncOperation>::new());
    // The healed row is stable: an immediate repeat no longer needs the tolerance path.
    journal.receiveOperations(&[op]).unwrap();
}

/// The same drift on a pending row must not block application: completion recomputes
/// the fingerprint from the delivered payload and accepts the logically equal drift.
#[test]
fn logically_equal_pending_row_completes_across_fingerprint_drift() {
    let fixture = Fixture::new();
    let journal = fixture.journal();
    let op = operation("peer", 2);
    journal.receiveOperations(&[op.clone()]).unwrap();
    fabricate_fingerprint_drift(&fixture, &op.opId);
    journal.completeOperations(&[op]).unwrap();
    assert!(journal.pendingOperations().unwrap().is_empty());
}

/// Tolerance covers serialization differences only. A payload that actually changed
/// keeps failing receipt and application exactly as before.
#[test]
fn fingerprint_tolerance_never_accepts_changed_payloads() {
    let fixture = Fixture::new();
    let journal = fixture.journal();
    let op = operation("peer", 3);
    journal.receiveOperations(&[op.clone()]).unwrap();
    fabricate_fingerprint_drift(&fixture, &op.opId);
    let mut tampered = op.clone();
    tampered.payload = json!({"value":"replaced content"});
    assert!(journal.receiveOperations(&[tampered.clone()]).is_err());
    assert!(journal.completeOperations(&[tampered]).is_err());
    // The stored row is untouched by the rejected attempts.
    assert_eq!(journal_scalar(&fixture, "SELECT pending FROM originals WHERE id='peer:3'"), 1);
    assert_eq!(journal.pendingOperations().unwrap(), vec![op]);
}

/// Regression for the 2026-12-09 fleet incident: one delivery serialized
/// `{"command":{...},"commandId":...}` and its redelivery arrived as
/// `{"commandId":...,"command":{...}}`. Under order-preserving builds those bytes
/// differ; under ordered-map builds they collapse to the same value. Either way the
/// redelivery must be accepted and the row must converge.
#[test]
fn incident_regression_same_command_in_two_key_orders_is_accepted() {
    let fixture = Fixture::new();
    let journal = fixture.journal();
    let first_delivery: SyncOperation = serde_json::from_str(r#"{
        "opId":"peer:4","originDeviceId":"peer","sequence":4,"domain":"network_control",
        "entityType":"command","entityId":"control-review-example","operation":"apply",
        "semantics":"transaction",
        "payload":{"commandId":"control-review-example","spaceId":"space-example",
            "issuerNodeId":"peer","command":{"admit_space":{"sourceSpaceId":"space-old",
            "identities":{"device-a":"user"}}}},
        "createdAt":100,"schemaVersion":1}"#).unwrap();
    let redelivery: SyncOperation = serde_json::from_str(r#"{
        "opId":"peer:4","originDeviceId":"peer","sequence":4,"domain":"network_control",
        "entityType":"command","entityId":"control-review-example","operation":"apply",
        "semantics":"transaction",
        "payload":{"command":{"admit_space":{"identities":{"device-a":"user"},
            "sourceSpaceId":"space-old"}},"commandId":"control-review-example",
            "issuerNodeId":"peer","spaceId":"space-example"},
        "createdAt":100,"schemaVersion":1}"#).unwrap();
    journal.receiveOperations(&[first_delivery]).unwrap();
    fabricate_fingerprint_drift(&fixture, "peer:4");
    journal.receiveOperations(&[redelivery]).unwrap();
    assert_ne!(journal_text(&fixture, "SELECT fingerprint FROM originals WHERE id='peer:4'"), "fabricated-dialect-fingerprint");
}

/// Existing installations release obsolete commit IDs while retaining sparse pending receipts.
#[test]
fn disk_upgrade_reclaims_unused_commit_history_and_preserves_pending() {
    let fixture = Fixture::new();
    let original = operation("offline", 3);
    let journal = fixture.journal();
    journal.receiveOperations(&[original.clone()]).unwrap();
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
    assert_eq!(journal.pendingOperations().unwrap(), vec![original.clone()]);
    assert_eq!(journal_scalar(&fixture, "SELECT COUNT(*) FROM sqlite_master WHERE name='transaction_commits'"), 0);
    assert_eq!(journal_scalar(&fixture, "PRAGMA auto_vacuum"), 2);
    let after = std::fs::metadata(&file).unwrap().len();
    println!("SYNC_DISK upgrade before={before} after={after}");
    assert!(after < before / 4, "upgrade left obsolete ledger pages allocated");
    let receipt = journal.receipt().unwrap();
    assert!(receipt.containsSequence("offline", 3));
    assert!(!receipt.containsSequence("offline", 2));
    let mut conflict = original;
    conflict.payload = json!({"changed":true});
    assert!(journal.receiveOperations(&[conflict]).is_err());
}

/// Routine maintenance returns retired payload pages to disk without losing identity verification.
#[test]
fn disk_maintenance_shrinks_retired_payloads_across_repeated_sync_batches() {
    let fixture = Fixture::new();
    let pending = operation("offline", 3);
    let mut settled = Vec::new();
    for batch in 0..3 {
        let journal = fixture.reopen();
        journal.receiveOperations(&[pending.clone()]).unwrap();
        let originals = (1..=16).map(|index| {
            let mut original = operation("peer:sql", batch * 16 + index);
            original.domain = "chat".into();
            original.payload = json!({"content":"x".repeat(128 * 1024)});
            original
        }).collect::<Vec<_>>();
        journal.receiveOperations(&originals).unwrap();
        let file = fixture.root.join("runtime/sync/transactions.sqlite");
        let before = std::fs::metadata(&file).unwrap().len();
        journal.completeOperations(&originals).unwrap();
        journal.collectBlobs(None);
        let after = std::fs::metadata(&file).unwrap().len();
        println!("SYNC_DISK batch={batch} before={before} after={after}");
        assert!(after < before / 3, "retired payload space was not returned: {before} -> {after}");
        settled.push(after);
        journal.receiveOperations(&originals).unwrap();
        assert_eq!(journal.pendingOperations().unwrap(), vec![pending.clone()]);
        assert!(journal.receipt().unwrap().containsSequence("peer:sql", (batch + 1) * 16));
        let mut conflict = originals[0].clone();
        conflict.payload = json!({"changed":true});
        assert!(journal.receiveOperations(&[conflict]).is_err());
    }
    assert!(settled[2] < settled[0] + 128 * 1024, "retired batches accumulated on disk: {settled:?}");
    assert_eq!(journal_scalar(&fixture, "SELECT COUNT(*) FROM originals"), 1);
}

/// Ordinary preference commits must not create a permanent row for each completed handoff.
#[test]
fn disk_counter_commits_do_not_accumulate_unused_handoff_ids() {
    use operit_store::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore};
    operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(
        operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new()));
    let fixture = Fixture::new();
    let store = PreferencesDataStore::newWithStorage(fixture.host.clone(), "runtime/config/preferences/api_settings.json");
    let key = stringPreferencesKey("token_input_test");
    for _ in 0..64 { store.try_edit_result(|values| values.incrementInteger(&key, 1)).unwrap(); }
    assert_eq!(store.data().unwrap().get(&key), Some(&json!(64)));
    assert_eq!(journal_scalar(&fixture, "SELECT COUNT(*) FROM sqlite_master WHERE name='transaction_commits'"), 0);
    drop(store);
    let reopened = PreferencesDataStore::newWithStorage(fixture.host.clone(), "runtime/config/preferences/api_settings.json");
    assert_eq!(reopened.data().unwrap().get(&key), Some(&json!(64)));
}

/// A large backlog is reclaimed in bounded passes rather than one full rebuild per write.
#[test]
fn disk_maintenance_limits_each_pass_and_reuses_the_existing_throttle() {
    let fixture = Fixture::new();
    let journal = fixture.journal();
    let originals = (1..=80).map(|sequence| {
        let mut original = operation("bulk:sql", sequence);
        original.domain = "chat".into();
        original.payload = json!({"content":"x".repeat(128 * 1024)});
        original
    }).collect::<Vec<_>>();
    journal.receiveOperations(&originals).unwrap();
    journal.completeOperations(&originals).unwrap();
    let file = fixture.root.join("runtime/sync/transactions.sqlite");
    let before = std::fs::metadata(&file).unwrap().len();
    journal.collectBlobs(None);
    let after = std::fs::metadata(&file).unwrap().len();
    let reclaimed = before - after;
    println!("SYNC_DISK budget before={before} after={after} reclaimed={reclaimed}");
    assert!(reclaimed >= 3 * 1024 * 1024 && reclaimed <= 4 * 1024 * 1024 + 64 * 1024);
    assert!(journal_scalar(&fixture, "PRAGMA freelist_count") > 0);
    journal.collectBlobs(None);
    assert_eq!(std::fs::metadata(&file).unwrap().len(), after);
    assert!(journal.receipt().unwrap().containsSequence("bulk:sql", 80));
}
