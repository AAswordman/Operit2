//! Binding clock preparation must not acknowledge application or lose replayable originals.
use std::{collections::BTreeMap, path::PathBuf, sync::{Arc, atomic::{AtomicBool, AtomicUsize, Ordering}}};
use operit_host_api::{HostError, HostResult, RuntimeSqliteConnection, RuntimeStorageEntry, RuntimeStorageHost};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_store::{CoreNodeBindingStore::CoreNodeBindingStore, SyncOperationStore::{SyncOperation, SyncOperationSemantics, SyncOperationStore}};
use serde_json::json;

struct ObservedHost {
    native: NativeRuntimeStorageHost,
    clock_writes: AtomicUsize,
    fail_clock: AtomicBool,
}
impl RuntimeStorageHost for ObservedHost {
    fn openTransactionDatabase(&self, path: &str) -> HostResult<Box<dyn RuntimeSqliteConnection>> { self.native.openTransactionDatabase(path) }
    fn runtimeRootDir(&self) -> Option<PathBuf> { self.native.runtimeRootDir() }
    fn workspaceRootDir(&self) -> Option<PathBuf> { self.native.workspaceRootDir() }
    fn readBytes(&self, path: &str) -> HostResult<Vec<u8>> { self.native.readBytes(path) }
    fn writeBytes(&self, path: &str, bytes: &[u8]) -> HostResult<()> { self.native.writeBytes(path, bytes) }
    fn writeBytesAtomically(&self, path: &str, bytes: &[u8]) -> HostResult<()> {
        if path.ends_with("/clocks.json") {
            if self.fail_clock.load(Ordering::SeqCst) { return Err(HostError::new("injected clock publication failure")); }
            self.clock_writes.fetch_add(1, Ordering::SeqCst);
        }
        self.native.writeBytesAtomically(path, bytes)
    }
    fn appendBytes(&self, path: &str, bytes: &[u8]) -> HostResult<()> { self.native.appendBytes(path, bytes) }
    fn flushFile(&self, path: &str) -> HostResult<()> { self.native.flushFile(path) }
    fn delete(&self, path: &str, recursive: bool) -> HostResult<()> { self.native.delete(path, recursive) }
    fn exists(&self, path: &str) -> HostResult<bool> { self.native.exists(path) }
    fn list(&self, path: &str) -> HostResult<Vec<RuntimeStorageEntry>> { self.native.list(path) }
}
struct Fixture { root: PathBuf, host: Arc<ObservedHost> }
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("operit-binding-batch-{}", uuid::Uuid::new_v4()));
        let host = Self::host(&root);
        Self { root, host }
    }
    fn host(root: &std::path::Path) -> Arc<ObservedHost> {
        Arc::new(ObservedHost { native: NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")), clock_writes: AtomicUsize::new(0), fail_clock: AtomicBool::new(false) })
    }
    fn journal(&self) -> SyncOperationStore { SyncOperationStore::new(self.host.clone(), "runtime/sync") }
}
impl Drop for Fixture { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); } }
fn operation(sequence: i64, key: &str) -> SyncOperation {
    SyncOperation { opId: format!("remote:{sequence}"), originDeviceId: "remote".into(), sequence,
        domain: "binding".into(), entityType: "binding".into(), entityId: key.into(), operation: "upsert".into(), semantics: SyncOperationSemantics::EntityState,
        payload: json!({"key":key,"nodeId":"remote-node","generation":sequence}), createdAt: sequence, schemaVersion: 1 }
}

/// Groups durably received operations in delivery order for the Binding store.
fn binding_owners(operations: &[SyncOperation]) -> BTreeMap<String, Vec<SyncOperation>> {
    let mut owners = BTreeMap::<String, Vec<SyncOperation>>::new();
    for operation in operations {
        owners.entry(operation.entityId.clone()).or_default().push(operation.clone());
    }
    owners
}

#[test]
fn received_batch_publishes_one_clock_and_keeps_owner_application_independent() {
    let f = Fixture::new();
    let bindings = CoreNodeBindingStore::new(f.host.clone()).unwrap();
    assert!(bindings.bindingOptional("first").unwrap().is_none());
    let journal = f.journal();
    let operations = vec![operation(1, "first"), operation(2, "second"), operation(3, "first")];
    journal.receiveOperations(&operations).unwrap();
    f.host.clock_writes.store(0, Ordering::SeqCst);
    bindings.prepareSyncedOperations(&operations).unwrap();
    assert_eq!(f.host.clock_writes.load(Ordering::SeqCst), 1);
    assert_eq!(journal.pendingOperations().unwrap().len(), 3);
    assert!(journal.shouldApplyOperation(&operations[0]).unwrap());
    assert!(bindings.bindingOptional("first").unwrap().is_none());
    let outcomes = bindings.applyReceivedOperations(binding_owners(&operations)).unwrap();
    assert_eq!(outcomes.len(), 2);
    assert!(outcomes.values().all(Result::is_ok));
    assert_eq!(journal.pendingOperations().unwrap().len(), 3);
    assert_eq!(f.host.clock_writes.load(Ordering::SeqCst), 1, "application must reuse the durable batch clock");
    assert_eq!(bindings.binding("first").unwrap().generation, 3);
    journal.completeOperations(&operations).unwrap();
    bindings.prepareSyncedOperations(&operations).unwrap();
    assert!(bindings.applyReceivedOperations(binding_owners(&operations)).unwrap().values().all(Result::is_ok));
    assert_eq!(f.host.clock_writes.load(Ordering::SeqCst), 1, "replay must not rewrite an unchanged clock");
    assert_eq!(bindings.binding("first").unwrap().generation, 3);
    assert!(journal.pendingOperations().unwrap().is_empty());
    let reopened_host = Fixture::host(&f.root);
    let reopened = CoreNodeBindingStore::new(reopened_host.clone()).unwrap();
    assert_eq!(reopened.binding("first").unwrap().generation, 3);
    let reopened_journal = SyncOperationStore::new(reopened_host, "runtime/sync");
    assert_eq!(reopened_journal.currentLocalClock().unwrap().sequenceFor("remote"), 3);
    assert!(!reopened_journal.shouldApplyOperation(&operations[2]).unwrap());
}

#[test]
fn failed_clock_publication_retains_pending_originals_for_restart_and_retry() {
    let f = Fixture::new();
    let bindings = CoreNodeBindingStore::new(f.host.clone()).unwrap();
    let journal = f.journal();
    let operations = vec![operation(1, "first"), operation(2, "second")];
    journal.receiveOperations(&operations).unwrap();
    f.host.fail_clock.store(true, Ordering::SeqCst);
    assert!(bindings.prepareSyncedOperations(&operations).unwrap_err().contains("injected clock"));
    assert_eq!(journal.currentLocalClock().unwrap().sequenceFor("remote"), 0);
    let host = Fixture::host(&f.root);
    let journal = SyncOperationStore::new(host.clone(), "runtime/sync");
    let bindings = CoreNodeBindingStore::new(host).unwrap();
    let pending = journal.pendingOperations().unwrap();
    assert_eq!(pending.len(), operations.len());
    bindings.prepareSyncedOperations(&pending).unwrap();
    assert!(bindings.applyReceivedOperations(binding_owners(&pending)).unwrap().values().all(Result::is_ok));
    journal.completeOperations(&pending).unwrap();
    assert!(journal.pendingOperations().unwrap().is_empty());
    assert_eq!(bindings.binding("second").unwrap().generation, 2);
}

#[test]
fn invalid_binding_does_not_prevent_preparing_and_applying_other_owners() {
    let f = Fixture::new();
    let bindings = CoreNodeBindingStore::new(f.host.clone()).unwrap();
    let journal = f.journal();
    let prefix = operation(1, "invalid");
    let mut invalid = operation(2, "invalid");
    invalid.originDeviceId = "invalid-origin".into();
    invalid.opId = "invalid-origin:2".into();
    invalid.payload["key"] = json!("different-key");
    let valid = operation(3, "valid");
    let suffix = operation(4, "invalid");
    let operations = [prefix.clone(), invalid, valid.clone(), suffix.clone()];
    journal.receiveOperations(&operations).unwrap();
    bindings.prepareSyncedOperations(&operations).unwrap();
    assert_eq!(journal.currentLocalClock().unwrap().sequenceFor("invalid-origin"), 0);
    let outcomes = bindings.applyReceivedOperations(binding_owners(&operations)).unwrap();
    assert!(outcomes["invalid"].is_err());
    assert!(outcomes["valid"].is_ok());
    assert_eq!(bindings.binding("invalid").unwrap().generation, prefix.sequence);
    assert!(!journal.shouldApplyOperation(&prefix).unwrap());
    assert!(!journal.shouldApplyOperation(&valid).unwrap());
    assert!(journal.shouldApplyOperation(&suffix).unwrap());
    journal.completeOperations(&[valid]).unwrap();
    assert_eq!(journal.pendingOperations().unwrap(), vec![operations[1].clone(), prefix, suffix]);
}

/// A restart between version commit and owner acknowledgment retains the CAS-visible state.
#[test]
fn committed_binding_versions_recover_before_kernel_acknowledgment() {
    let f = Fixture::new();
    let bindings = CoreNodeBindingStore::new(f.host.clone()).unwrap();
    let journal = f.journal();
    let previous = operation(1, "deleted");
    journal.receiveOperations(std::slice::from_ref(&previous)).unwrap();
    assert!(bindings.applyReceivedOperations(binding_owners(std::slice::from_ref(&previous))).unwrap()["deleted"].is_ok());
    journal.completeOperations(&[previous]).unwrap();

    let mut deletion = operation(2, "deleted");
    deletion.operation = "delete".into();
    deletion.payload = serde_json::Value::Null;
    let incoming = operation(3, "route");
    let operations = [deletion, incoming.clone()];
    journal.receiveOperations(&operations).unwrap();
    assert!(bindings.bindingOptional("route").unwrap().is_none());
    assert!(bindings.bindingOptional("deleted").unwrap().is_some());
    assert!(bindings.applyReceivedOperations(binding_owners(&operations)).unwrap().values().all(Result::is_ok));
    assert_eq!(journal.pendingOperations().unwrap(), operations);

    let host = Fixture::host(&f.root);
    let reopened = CoreNodeBindingStore::new(host.clone()).unwrap();
    let recovered_journal = SyncOperationStore::new(host, "runtime/sync");
    assert!(reopened.bindingOptional("deleted").unwrap().is_none());
    assert!(reopened.compareAndSet("route", "wrong-node", "local-node").is_err());
    assert_eq!(reopened.compareAndSet("route", "remote-node", "remote-node").unwrap().operation, incoming);
    let local = reopened.compareAndSet("route", "remote-node", "local-node").unwrap();
    assert_eq!(local.binding.generation, incoming.sequence + 1);
    assert!(reopened.applyReceivedOperations(binding_owners(&operations)).unwrap().values().all(Result::is_ok));
    recovered_journal.completeOperations(&operations).unwrap();
    assert_eq!(reopened.binding("route").unwrap(), local.binding);
    assert!(recovered_journal.pendingOperations().unwrap().is_empty());
}

/// A failed metadata transaction leaves every original pending and the cache untouched.
#[test]
fn failed_binding_version_batch_keeps_pending_and_cache_unchanged() {
    let f = Fixture::new();
    let bindings = CoreNodeBindingStore::new(f.host.clone()).unwrap();
    let journal = f.journal();
    let operations = [operation(1, "first"), operation(2, "second")];
    journal.receiveOperations(&operations).unwrap();
    assert!(bindings.bindingOptional("first").unwrap().is_none());
    let mut connection = f.host.openTransactionDatabase("runtime/sync/transactions.sqlite").unwrap();
    connection.executeBatch("CREATE TRIGGER fail_second_binding BEFORE INSERT ON entity_versions
        WHEN NEW.sequence=2 BEGIN SELECT RAISE(ABORT, 'injected version failure'); END;").unwrap();
    assert!(bindings.applyReceivedOperations(binding_owners(&operations)).unwrap_err().contains("injected version failure"));
    assert!(bindings.bindingOptional("first").unwrap().is_none());
    assert!(journal.shouldApplyOperation(&operations[0]).unwrap());
    assert_eq!(journal.pendingOperations().unwrap(), operations);
    connection.executeBatch("DROP TRIGGER fail_second_binding;").unwrap();
    assert!(bindings.applyReceivedOperations(binding_owners(&operations)).unwrap().values().all(Result::is_ok));
    journal.completeOperations(&operations).unwrap();
    assert_eq!(bindings.binding("second").unwrap().generation, 2);
}

#[test]
fn identical_redelivery_does_not_rewrite_pending_originals_and_still_rejects_conflicts() {
    use operit_store::SqliteStore::SqliteRowGet;
    let f = Fixture::new();
    let journal = f.journal();
    let original = operation(1, "first");
    journal.receiveOperations(&[original.clone()]).unwrap();
    let mut connection = f.host.openTransactionDatabase("runtime/sync/transactions.sqlite").unwrap();
    connection.executeBatch("CREATE TABLE write_audit(value INTEGER); CREATE TRIGGER audit_original_update AFTER UPDATE ON originals BEGIN INSERT INTO write_audit VALUES(1); END;").unwrap();
    journal.receiveOperations(&[original.clone()]).unwrap();
    journal.appendOperations(&[original.clone()]).unwrap();
    assert_eq!(connection.query("SELECT COUNT(*) FROM write_audit", vec![]).unwrap()[0].get::<_, i64>(0).unwrap(), 0);
    assert_eq!(journal.pendingOperations().unwrap(), vec![original.clone()]);
    let mut conflicting = original;
    conflicting.payload["nodeId"] = json!("other-peer");
    assert!(journal.receiveOperations(&[conflicting]).is_err());
    assert_eq!(journal.pendingOperations().unwrap().len(), 1);
}

#[tokio::test]
async fn file_clock_batch_survives_reopen_without_acknowledging_missing_blobs() {
    use operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore;
    let f = Fixture::new();
    let files = RuntimeFileSyncStore::new(f.host.clone(), "runtime/sync");
    let journal = f.journal();
    let mut valid = operation(1, "unused");
    valid.domain = "runtime_file".into();
    valid.entityType = "file".into();
    valid.entityId = "runtime/extensions/space/test.txt".into();
    valid.payload = json!({"contentHash":"0".repeat(64),"size":1});
    let mut malformed = valid.clone();
    malformed.opId = "remote:2".into(); malformed.sequence = 2; malformed.payload = json!({"size":1});
    journal.receiveOperations(&[valid.clone(), malformed.clone()]).unwrap();
    let receipt = journal.receipt().unwrap();
    f.host.clock_writes.store(0, Ordering::SeqCst);
    files.prepareSyncedOperations(&[valid.clone(), malformed.clone()]).unwrap();
    assert_eq!(f.host.clock_writes.load(Ordering::SeqCst), 1);
    assert_eq!(journal.localClock().unwrap().sequenceFor("remote"), 1);
    assert_eq!(journal.pendingOperations().unwrap().len(), 2);
    assert!(RuntimeFileSyncStore::applySyncedOperation(f.host.clone(), "runtime/sync", &valid.entityId, &valid.operation, valid.payload.clone()).await.is_err());
    assert!(journal.shouldApplyOperation(&valid).unwrap());
    assert_eq!(journal.receipt().unwrap(), receipt);
    let reopened = SyncOperationStore::new(Fixture::host(&f.root), "runtime/sync");
    assert_eq!(reopened.pendingOperations().unwrap().len(), 2);
    assert!(reopened.shouldApplyOperation(&valid).unwrap());
    let mut deletion = valid.clone();
    deletion.operation = "delete".into(); deletion.payload = serde_json::Value::Null;
    // A different original cannot replace the immutable pending operation.
    assert!(reopened.appendOperation(&deletion).is_err());
}

#[test]
fn control_batch_publishes_one_independent_clock_and_keeps_pending_recoverable() {
    let f = Fixture::new();
    let journal = f.journal();
    let operations = (1..=50).map(|sequence| {
        let mut command = operation(sequence, "control");
        command.domain = operit_store::NetworkControlStore::NETWORK_CONTROL_SYNC_DOMAIN.into();
        command
    }).collect::<Vec<_>>();
    journal.receiveOperations(&operations).unwrap();
    journal.appendUnobservedOperations(&operations).unwrap();
    f.host.fail_clock.store(true, Ordering::SeqCst);
    assert!(journal.observeNetworkControlOperations(&operations).is_err());
    assert_eq!(journal.currentLocalClock().unwrap().sequenceFor("remote"), 0);
    assert_eq!(journal.pendingOperations().unwrap().len(), 50);
    f.host.fail_clock.store(false, Ordering::SeqCst);
    f.host.clock_writes.store(0, Ordering::SeqCst);
    journal.observeNetworkControlOperations(&operations).unwrap();
    journal.observeNetworkControlOperations(&operations).unwrap();
    assert_eq!(f.host.clock_writes.load(Ordering::SeqCst), 1);
    assert_eq!(journal.currentLocalClock().unwrap().sequenceFor("remote"), 0);
    let cold = SyncOperationStore::new(Fixture::host(&f.root), "runtime/sync");
    assert_eq!(cold.currentLocalClock().unwrap(), journal.currentLocalClock().unwrap());
    assert_eq!(cold.pendingOperations().unwrap().len(), 50);
}

#[test]
fn business_clock_batch_preserves_pending_work_and_retries_failed_publication() {
    let f = Fixture::new();
    let journal = f.journal();
    let operations = vec![operation(1, "first"), operation(2, "second"), operation(3, "third")];
    journal.receiveOperations(&operations).unwrap();
    f.host.clock_writes.store(0, Ordering::SeqCst);
    journal.observeOperations(&operations).unwrap();
    assert_eq!(f.host.clock_writes.load(Ordering::SeqCst), 1);
    assert_eq!(journal.pendingOperations().unwrap().len(), 3);
    assert!(operations.iter().all(|op| journal.shouldApplyOperation(op).unwrap()));
    journal.observeOperations(&operations).unwrap();
    assert_eq!(f.host.clock_writes.load(Ordering::SeqCst), 1);
    let later = operation(4, "fourth");
    journal.receiveOperations(std::slice::from_ref(&later)).unwrap();
    f.host.fail_clock.store(true, Ordering::SeqCst);
    assert!(journal.observeOperations([&later]).is_err());
    assert_eq!(journal.currentLocalClock().unwrap().sequenceFor("remote"), 3);
    assert_eq!(journal.pendingOperations().unwrap().len(), 4);
    f.host.fail_clock.store(false, Ordering::SeqCst);
    journal.observeOperations([&later]).unwrap();
    assert_eq!(journal.currentLocalClock().unwrap().sequenceFor("remote"), 4);
    let mut control = operation(5, "control");
    control.domain = "network_control".into();
    assert!(journal.observeOperations([&control]).is_err());
    assert_eq!(journal.currentLocalClock().unwrap().sequenceFor("remote"), 4);
}

/// Only one writer can replace the same generation, including after a cold reopen.
#[test]
fn competing_binding_changes_publish_one_durable_winner() {
    let fixture = Fixture::new();
    let store = CoreNodeBindingStore::new(fixture.host.clone()).unwrap();
    store.create("chat", "original").unwrap();
    let start = std::sync::Barrier::new(2);
    let results = std::thread::scope(|scope| {
        let change = |target| {
            start.wait();
            store.compareAndSet("chat", "original", target)
        };
        let other = scope.spawn(move || change("other"));
        [change("first"), other.join().unwrap()]
    });
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert!(results.iter().find_map(|r| r.as_ref().err()).unwrap().starts_with("Binding conflict"));
    let winner = results.into_iter().find_map(Result::ok).unwrap();
    assert_eq!(winner.binding.generation, 2);
    let owner = &winner.binding.nodeId;
    assert_eq!(store.compareAndSet("chat", owner, owner).unwrap(), winner);
    let reopened = CoreNodeBindingStore::new(Fixture::host(&fixture.root)).unwrap();
    assert_eq!(reopened.binding("chat").unwrap(), winner.binding);
}
