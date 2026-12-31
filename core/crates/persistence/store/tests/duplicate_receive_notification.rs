//! A fully acknowledged redelivery must not schedule another synchronization pass.
//! The one-test integration target isolates the process-wide mutation counter.
use std::{path::PathBuf, sync::{Arc, atomic::{AtomicUsize, Ordering}}};
use operit_host_api::RuntimeStorageHost;
use operit_store::CoreNodeBindingStore::CoreNodeBindingStore;
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_store::SyncOperationStore::{subscribeSyncMutations, syncMutationRevision, SyncOperation, SyncOperationKnowledge, SyncOperationSemantics, SyncOperationStore};
use serde_json::json;

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}

fn operation(sequence: i64) -> SyncOperation {
    SyncOperation { opId: format!("remote:{sequence}"), originDeviceId: "remote".into(), sequence,
        domain: "journal_test".into(), entityType: "test".into(), entityId: format!("item-{sequence}"),
        operation: "upsert".into(), semantics: SyncOperationSemantics::EntityState,
        payload: json!({"value":sequence}), createdAt: sequence, schemaVersion: 1 }
}

#[tokio::test]
async fn acknowledged_redelivery_does_not_publish_unchanged_sync_work() {
    let root = Fixture(std::env::temp_dir().join(format!("operit-duplicate-receive-{}", uuid::Uuid::new_v4())));
    let host = Arc::new(NativeRuntimeStorageHost::new(root.0.join("runtime"), root.0.join("workspaces")));
    let store = SyncOperationStore::new(host.clone(), "runtime/sync");
    let notices = Arc::new(AtomicUsize::new(0));
    let observe = notices.clone();
    let _subscription = subscribeSyncMutations(move || { observe.fetch_add(1, Ordering::SeqCst); });
    let original = operation(1);

    let before = syncMutationRevision();
    let first = store.receiveOperations(&[original.clone()]).await.unwrap();
    assert_eq!(first, vec![original.clone()]);
    assert!(syncMutationRevision() > before);
    store.completeOperations(&first).await.unwrap();
    assert!(store.applicationOperations().await.unwrap().is_empty());
    let receipt = store.receipt().await.unwrap();
    let notices_before = notices.load(Ordering::SeqCst);
    let before = syncMutationRevision();
    for _ in 0..32 {
        assert!(store.receiveOperations(&[original.clone()]).await.unwrap().is_empty());
    }
    assert_eq!(store.receipt().await.unwrap(), receipt);
    assert!(store.applicationOperations().await.unwrap().is_empty());
    eprintln!("unchanged redelivery: revision delta={}, notices={}", syncMutationRevision() - before, notices.load(Ordering::SeqCst) - notices_before);
    assert_eq!(syncMutationRevision(), before, "duplicate delivery announced new work");
    assert_eq!(notices.load(Ordering::SeqCst), notices_before);
    // Mixed pages still record a fresh original, notify, and export it to a peer
    // that only has the first receipt.
    let second = operation(2);
    assert_eq!(store.receiveOperations(&[original.clone(), second.clone()]).await.unwrap(), vec![second.clone()]);
    assert_eq!(syncMutationRevision(), before + 1);
    assert_eq!(store.operationsSince(&receipt, &[], 16).await.unwrap(), vec![second.clone()]);

    // Existing pending application work still triggers the original notification.
    let pending_before = syncMutationRevision();
    assert_eq!(store.receiveOperations(&[original.clone()]).await.unwrap(), vec![second.clone()]);
    assert_eq!(syncMutationRevision(), pending_before + 1);

    // Rejected conflicting immutable data must not announce a new committed page.
    let mut conflict = original.clone();
    conflict.payload = json!({"value":"conflict"});
    let conflict_before = syncMutationRevision();
    assert!(store.receiveOperations(&[conflict]).await.is_err());
    assert_eq!(syncMutationRevision(), conflict_before);
    assert_eq!(store.applicationOperations().await.unwrap(), vec![second.clone()]);
    store.completeOperations(&[second]).await.unwrap();
    assert!(store.applicationOperations().await.unwrap().is_empty());

    // Legacy completed receipts can lack archived payloads; restoring a missing
    // original is an actual journal change even though no new work is pending.
    let third = operation(3);
    let mut sql = host.openTransactionDatabase("runtime/sync/transactions.sqlite").unwrap();
    sql.execute("INSERT INTO legacy_receipts(origin,first,last) VALUES('remote',3,3)", vec![]).unwrap();
    assert!(store.receipt().await.unwrap().containsSequence("remote", 3));
    let restore_before = syncMutationRevision();
    assert!(store.receiveOperations(&[third.clone()]).await.unwrap().is_empty());
    assert_eq!(syncMutationRevision(), restore_before + 1);
    assert_eq!(sql.query("SELECT COUNT(*) FROM originals WHERE id='remote:3'", vec![]).unwrap()[0].valueAt(0).unwrap().asI64().unwrap(), 1);
    drop(sql);

    // Persisted acknowledgement and notification behavior survive reopening.
    let reopened = SyncOperationStore::new(Arc::new(NativeRuntimeStorageHost::new(
        root.0.join("runtime"), root.0.join("workspaces"),
    )), "runtime/sync");
    let persisted = reopened.receipt().await.unwrap();
    for sequence in 1..=3 { assert!(persisted.containsSequence("remote", sequence)); }
    let reopen_before = syncMutationRevision();
    assert!(reopened.receiveOperations(&[original, third]).await.unwrap().is_empty());
    assert_eq!(reopened.receipt().await.unwrap(), persisted);
    assert_eq!(syncMutationRevision(), reopen_before);

    // Repeat the real admission/application path for a known replicated owner,
    // not only the generic journal fixture.
    let bindings = CoreNodeBindingStore::new(host).await.unwrap();
    let binding = SyncOperation {
        opId: "binding-peer:1".into(), originDeviceId: "binding-peer".into(), sequence: 1,
        domain: "binding".into(), entityType: "binding".into(), entityId: "binding-test".into(),
        operation: "upsert".into(), semantics: SyncOperationSemantics::EntityState,
        payload: json!({"key":"binding-test","nodeId":"remote-node","generation":1}),
        createdAt: 1, schemaVersion: 1,
    };
    let pending = store.receiveOperations(&[binding.clone()]).await.unwrap();
    bindings.prepareSyncedOperations(&pending).await.unwrap();
    let outcomes = bindings.applyReceivedOperations([("binding-test".into(), pending.clone())].into()).await.unwrap();
    assert!(outcomes.values().all(Result::is_ok));
    store.completeOperations(&pending).await.unwrap();
    assert_eq!(bindings.binding("binding-test").unwrap().generation, 1);
    let applied_receipt = store.receipt().await.unwrap();
    let applied_before = syncMutationRevision();
    assert!(store.receiveOperations(&vec![binding; 128]).await.unwrap().is_empty());
    assert_eq!(store.receipt().await.unwrap(), applied_receipt);
    assert_eq!(store.applicationOperations().await.unwrap().len(), 0);
    assert_eq!(bindings.binding("binding-test").unwrap().generation, 1);
    assert_eq!(syncMutationRevision(), applied_before);
}
