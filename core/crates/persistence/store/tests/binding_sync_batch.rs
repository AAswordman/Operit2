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

#[tokio::test]
async fn received_batch_publishes_one_clock_and_keeps_owner_application_independent() {
    let f = Fixture::new();
    let bindings = CoreNodeBindingStore::new(f.host.clone()).await.unwrap();
    assert!(bindings.bindingOptional("first").unwrap().is_none());
    let journal = f.journal();
    let operations = vec![operation(1, "first"), operation(2, "second"), operation(3, "first")];
    journal.receiveOperations(&operations).await.unwrap();
    f.host.clock_writes.store(0, Ordering::SeqCst);
    bindings.prepareSyncedOperations(&operations).await.unwrap();
    assert_eq!(f.host.clock_writes.load(Ordering::SeqCst), 1);
    assert_eq!(journal.pendingOperations().await.unwrap().len(), 3);
    assert!(journal.shouldApplyOperation(&operations[0]).await.unwrap());
    assert!(bindings.bindingOptional("first").unwrap().is_none());
    let outcomes = bindings.applyReceivedOperations(binding_owners(&operations)).await.unwrap();
    assert_eq!(outcomes.len(), 2);
    assert!(outcomes.values().all(Result::is_ok));
    assert_eq!(journal.pendingOperations().await.unwrap().len(), 3);
    assert_eq!(f.host.clock_writes.load(Ordering::SeqCst), 1, "application must reuse the durable batch clock");
    assert_eq!(bindings.binding("first").unwrap().generation, 3);
    journal.completeOperations(&operations).await.unwrap();
    bindings.prepareSyncedOperations(&operations).await.unwrap();
    assert!(bindings.applyReceivedOperations(binding_owners(&operations)).await.unwrap().values().all(Result::is_ok));
    assert_eq!(f.host.clock_writes.load(Ordering::SeqCst), 1, "replay must not rewrite an unchanged clock");
    assert_eq!(bindings.binding("first").unwrap().generation, 3);
    assert!(journal.pendingOperations().await.unwrap().is_empty());
    let reopened_host = Fixture::host(&f.root);
    let reopened = CoreNodeBindingStore::new(reopened_host.clone()).await.unwrap();
    assert_eq!(reopened.binding("first").unwrap().generation, 3);
    let reopened_journal = SyncOperationStore::new(reopened_host, "runtime/sync");
    assert_eq!(reopened_journal.currentLocalClock().unwrap().sequenceFor("remote"), 3);
    assert!(!reopened_journal.shouldApplyOperation(&operations[2]).await.unwrap());
}

#[tokio::test]
async fn failed_clock_publication_retains_pending_originals_for_restart_and_retry() {
    let f = Fixture::new();
    let bindings = CoreNodeBindingStore::new(f.host.clone()).await.unwrap();
    let journal = f.journal();
    let operations = vec![operation(1, "first"), operation(2, "second")];
    journal.receiveOperations(&operations).await.unwrap();
    f.host.fail_clock.store(true, Ordering::SeqCst);
    assert!(bindings.prepareSyncedOperations(&operations).await.unwrap_err().contains("injected clock"));
    assert_eq!(journal.currentLocalClock().unwrap().sequenceFor("remote"), 0);
    let host = Fixture::host(&f.root);
    let journal = SyncOperationStore::new(host.clone(), "runtime/sync");
    let bindings = CoreNodeBindingStore::new(host).await.unwrap();
    let pending = journal.pendingOperations().await.unwrap();
    assert_eq!(pending.len(), operations.len());
    bindings.prepareSyncedOperations(&pending).await.unwrap();
    assert!(bindings.applyReceivedOperations(binding_owners(&pending)).await.unwrap().values().all(Result::is_ok));
    journal.completeOperations(&pending).await.unwrap();
    assert!(journal.pendingOperations().await.unwrap().is_empty());
    assert_eq!(bindings.binding("second").unwrap().generation, 2);
}

#[tokio::test]
async fn invalid_binding_does_not_prevent_preparing_and_applying_other_owners() {
    let f = Fixture::new();
    let bindings = CoreNodeBindingStore::new(f.host.clone()).await.unwrap();
    let journal = f.journal();
    let prefix = operation(1, "invalid");
    let mut invalid = operation(2, "invalid");
    invalid.originDeviceId = "invalid-origin".into();
    invalid.opId = "invalid-origin:2".into();
    invalid.payload["key"] = json!("different-key");
    let valid = operation(3, "valid");
    let suffix = operation(4, "invalid");
    let operations = [prefix.clone(), invalid, valid.clone(), suffix.clone()];
    journal.receiveOperations(&operations).await.unwrap();
    bindings.prepareSyncedOperations(&operations).await.unwrap();
    assert_eq!(journal.currentLocalClock().unwrap().sequenceFor("invalid-origin"), 0);
    let outcomes = bindings.applyReceivedOperations(binding_owners(&operations)).await.unwrap();
    assert!(outcomes["invalid"].is_err());
    assert!(outcomes["valid"].is_ok());
    assert_eq!(bindings.binding("invalid").unwrap().generation, prefix.sequence);
    assert!(!journal.shouldApplyOperation(&prefix).await.unwrap());
    assert!(!journal.shouldApplyOperation(&valid).await.unwrap());
    assert!(journal.shouldApplyOperation(&suffix).await.unwrap());
    journal.completeOperations(&[valid]).await.unwrap();
    assert_eq!(journal.pendingOperations().await.unwrap(), vec![operations[1].clone(), prefix, suffix]);
}

/// A restart between version commit and owner acknowledgment retains the CAS-visible state.
#[tokio::test]
async fn committed_binding_versions_recover_before_kernel_acknowledgment() {
    let f = Fixture::new();
    let bindings = CoreNodeBindingStore::new(f.host.clone()).await.unwrap();
    let journal = f.journal();
    let previous = operation(1, "deleted");
    journal.receiveOperations(std::slice::from_ref(&previous)).await.unwrap();
    assert!(bindings.applyReceivedOperations(binding_owners(std::slice::from_ref(&previous))).await.unwrap()["deleted"].is_ok());
    journal.completeOperations(&[previous]).await.unwrap();

    let mut deletion = operation(2, "deleted");
    deletion.operation = "delete".into();
    deletion.payload = serde_json::Value::Null;
    let incoming = operation(3, "route");
    let operations = [deletion, incoming.clone()];
    journal.receiveOperations(&operations).await.unwrap();
    assert!(bindings.bindingOptional("route").unwrap().is_none());
    assert!(bindings.bindingOptional("deleted").unwrap().is_some());
    assert!(bindings.applyReceivedOperations(binding_owners(&operations)).await.unwrap().values().all(Result::is_ok));
    assert_eq!(journal.pendingOperations().await.unwrap(), operations);

    let host = Fixture::host(&f.root);
    let reopened = CoreNodeBindingStore::new(host.clone()).await.unwrap();
    let recovered_journal = SyncOperationStore::new(host, "runtime/sync");
    assert!(reopened.bindingOptional("deleted").unwrap().is_none());
    assert!(reopened.compareAndSet("route", "wrong-node", "local-node").await.is_err());
    assert_eq!(reopened.compareAndSet("route", "remote-node", "remote-node").await.unwrap().operation, incoming);
    let local = reopened.compareAndSet("route", "remote-node", "local-node").await.unwrap();
    assert_eq!(local.binding.generation, incoming.sequence + 1);
    assert!(reopened.applyReceivedOperations(binding_owners(&operations)).await.unwrap().values().all(Result::is_ok));
    recovered_journal.completeOperations(&operations).await.unwrap();
    assert_eq!(reopened.binding("route").unwrap(), local.binding);
    assert!(recovered_journal.pendingOperations().await.unwrap().is_empty());
}

/// A failed metadata transaction leaves every original pending and the cache untouched.
#[tokio::test]
async fn failed_binding_version_batch_keeps_pending_and_cache_unchanged() {
    let f = Fixture::new();
    let bindings = CoreNodeBindingStore::new(f.host.clone()).await.unwrap();
    let journal = f.journal();
    let operations = [operation(1, "first"), operation(2, "second")];
    journal.receiveOperations(&operations).await.unwrap();
    assert!(bindings.bindingOptional("first").unwrap().is_none());
    let mut connection = f.host.openTransactionDatabase("runtime/sync/transactions.sqlite").unwrap();
    connection.executeBatch("CREATE TRIGGER fail_second_binding BEFORE INSERT ON entity_versions
        WHEN NEW.sequence=2 BEGIN SELECT RAISE(ABORT, 'injected version failure'); END;").unwrap();
    assert!(bindings.applyReceivedOperations(binding_owners(&operations)).await.unwrap_err().contains("injected version failure"));
    assert!(bindings.bindingOptional("first").unwrap().is_none());
    assert!(journal.shouldApplyOperation(&operations[0]).await.unwrap());
    assert_eq!(journal.pendingOperations().await.unwrap(), operations);
    connection.executeBatch("DROP TRIGGER fail_second_binding;").unwrap();
    assert!(bindings.applyReceivedOperations(binding_owners(&operations)).await.unwrap().values().all(Result::is_ok));
    journal.completeOperations(&operations).await.unwrap();
    assert_eq!(bindings.binding("second").unwrap().generation, 2);
}

#[tokio::test]
async fn identical_redelivery_does_not_rewrite_pending_originals_and_still_rejects_conflicts() {
    use operit_store::SqliteStore::SqliteRowGet;
    let f = Fixture::new();
    let journal = f.journal();
    let original = operation(1, "first");
    journal.receiveOperations(&[original.clone()]).await.unwrap();
    let mut connection = f.host.openTransactionDatabase("runtime/sync/transactions.sqlite").unwrap();
    connection.executeBatch("CREATE TABLE write_audit(value INTEGER); CREATE TRIGGER audit_original_update AFTER UPDATE ON originals BEGIN INSERT INTO write_audit VALUES(1); END;").unwrap();
    journal.receiveOperations(&[original.clone()]).await.unwrap();
    journal.appendOperations(&[original.clone()]).await.unwrap();
    assert_eq!(connection.query("SELECT COUNT(*) FROM write_audit", vec![]).unwrap()[0].get::<_, i64>(0).unwrap(), 0);
    assert_eq!(journal.pendingOperations().await.unwrap(), vec![original.clone()]);
    let mut conflicting = original;
    conflicting.payload["nodeId"] = json!("other-peer");
    assert!(journal.receiveOperations(&[conflicting]).await.is_err());
    assert_eq!(journal.pendingOperations().await.unwrap().len(), 1);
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
    journal.receiveOperations(&[valid.clone(), malformed.clone()]).await.unwrap();
    let receipt = journal.receipt().await.unwrap();
    f.host.clock_writes.store(0, Ordering::SeqCst);
    files.prepareSyncedOperations(&[valid.clone(), malformed.clone()]).await.unwrap();
    assert_eq!(f.host.clock_writes.load(Ordering::SeqCst), 1);
    assert_eq!(journal.localClock().await.unwrap().sequenceFor("remote"), 1);
    assert_eq!(journal.pendingOperations().await.unwrap().len(), 2);
    assert!(RuntimeFileSyncStore::applySyncedOperation(f.host.clone(), "runtime/sync", &valid.entityId, &valid.operation, valid.payload.clone()).await.is_err());
    assert!(journal.shouldApplyOperation(&valid).await.unwrap());
    assert_eq!(journal.receipt().await.unwrap(), receipt);
    let reopened = SyncOperationStore::new(Fixture::host(&f.root), "runtime/sync");
    assert_eq!(reopened.pendingOperations().await.unwrap().len(), 2);
    assert!(reopened.shouldApplyOperation(&valid).await.unwrap());
    let mut deletion = valid.clone();
    deletion.operation = "delete".into(); deletion.payload = serde_json::Value::Null;
    // A different original cannot replace the immutable pending operation.
    assert!(reopened.appendOperation(&deletion).await.is_err());
}

#[tokio::test]
async fn control_batch_publishes_one_independent_clock_and_keeps_pending_recoverable() {
    let f = Fixture::new();
    let journal = f.journal();
    let operations = (1..=50).map(|sequence| {
        let mut command = operation(sequence, "control");
        command.domain = operit_store::NetworkControlStore::NETWORK_CONTROL_SYNC_DOMAIN.into();
        command
    }).collect::<Vec<_>>();
    journal.receiveOperations(&operations).await.unwrap();
    journal.appendUnobservedOperations(&operations).await.unwrap();
    f.host.fail_clock.store(true, Ordering::SeqCst);
    assert!(journal.observeNetworkControlOperations(&operations).await.is_err());
    assert_eq!(journal.currentLocalClock().unwrap().sequenceFor("remote"), 0);
    assert_eq!(journal.pendingOperations().await.unwrap().len(), 50);
    f.host.fail_clock.store(false, Ordering::SeqCst);
    f.host.clock_writes.store(0, Ordering::SeqCst);
    journal.observeNetworkControlOperations(&operations).await.unwrap();
    journal.observeNetworkControlOperations(&operations).await.unwrap();
    assert_eq!(f.host.clock_writes.load(Ordering::SeqCst), 1);
    assert_eq!(journal.currentLocalClock().unwrap().sequenceFor("remote"), 0);
    let cold = SyncOperationStore::new(Fixture::host(&f.root), "runtime/sync");
    assert_eq!(cold.currentLocalClock().unwrap(), journal.currentLocalClock().unwrap());
    assert_eq!(cold.pendingOperations().await.unwrap().len(), 50);
}

#[tokio::test]
async fn business_clock_batch_preserves_pending_work_and_retries_failed_publication() {
    let f = Fixture::new();
    let journal = f.journal();
    let operations = vec![operation(1, "first"), operation(2, "second"), operation(3, "third")];
    journal.receiveOperations(&operations).await.unwrap();
    f.host.clock_writes.store(0, Ordering::SeqCst);
    journal.observeOperations(&operations).await.unwrap();
    assert_eq!(f.host.clock_writes.load(Ordering::SeqCst), 1);
    assert_eq!(journal.pendingOperations().await.unwrap().len(), 3);
    for operation in &operations {
        assert!(journal.shouldApplyOperation(operation).await.unwrap());
    }
    journal.observeOperations(&operations).await.unwrap();
    assert_eq!(f.host.clock_writes.load(Ordering::SeqCst), 1);
    let later = operation(4, "fourth");
    journal.receiveOperations(std::slice::from_ref(&later)).await.unwrap();
    f.host.fail_clock.store(true, Ordering::SeqCst);
    assert!(journal.observeOperations([&later]).await.is_err());
    assert_eq!(journal.currentLocalClock().unwrap().sequenceFor("remote"), 3);
    assert_eq!(journal.pendingOperations().await.unwrap().len(), 4);
    f.host.fail_clock.store(false, Ordering::SeqCst);
    journal.observeOperations([&later]).await.unwrap();
    assert_eq!(journal.currentLocalClock().unwrap().sequenceFor("remote"), 4);
    let mut control = operation(5, "control");
    control.domain = "network_control".into();
    assert!(journal.observeOperations([&control]).await.is_err());
    assert_eq!(journal.currentLocalClock().unwrap().sequenceFor("remote"), 4);
}

/// Only one writer can replace the same generation, including after a cold reopen.
#[tokio::test]
async fn competing_binding_changes_publish_one_durable_winner() {
    let fixture = Fixture::new();
    let store = CoreNodeBindingStore::new(fixture.host.clone()).await.unwrap();
    store.create("chat", "original").await.unwrap();
    let start = Arc::new(tokio::sync::Barrier::new(2));
    let other_start = start.clone();
    let other_store = store.clone();
    let other = tokio::task::spawn_blocking(move || {
        /// Races with the first writer from a second thread.
        #[tokio::main(flavor = "current_thread")]
        async fn change(store: CoreNodeBindingStore, start: Arc<tokio::sync::Barrier>) -> Result<operit_store::CoreNodeBindingStore::CoreNodeBindingCommit, String> {
            start.wait().await;
            store.compareAndSet("chat", "original", "other").await
        }
        change(other_store, other_start)
    });
    start.wait().await;
    let results = [store.compareAndSet("chat", "original", "first").await, other.await.unwrap()];
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert!(results.iter().find_map(|r| r.as_ref().err()).unwrap().starts_with("Binding conflict"));
    let winner = results.into_iter().find_map(Result::ok).unwrap();
    assert_eq!(winner.binding.generation, 2);
    let owner = &winner.binding.nodeId;
    assert_eq!(store.compareAndSet("chat", owner, owner).await.unwrap(), winner);
    let reopened = CoreNodeBindingStore::new(Fixture::host(&fixture.root)).await.unwrap();
    assert_eq!(reopened.binding("chat").unwrap(), winner.binding);
}
