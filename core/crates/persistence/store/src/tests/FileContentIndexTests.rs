use super::*;
use crate::SyncOperationStore::{SyncClock, SyncOperationKnowledge};
use operit_host_native_storage::NativeRuntimeStorageHost;

const ROOT: &str = "runtime/sync";
const FILE: &str = "runtime/plugin_data/space/com.operit.workflow/workflows.json";

/// Repeated exports renew the lease without rewriting an already published immutable blob.
#[tokio::test]
async fn immutable_json_blobs_are_published_once() {
    let node = Node::new();
    let host = node.host();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    let value = serde_json::json!({"value":"same bytes".repeat(8192)});
    let reference = files.storeJsonBlob(value.clone()).await.unwrap();
    let path = files.blobStoragePath(&reference).await.unwrap();
    host.setModifiedAt(&path, 1_000_000).unwrap();
    assert_eq!(files.storeJsonBlob(value.clone()).await.unwrap(), reference);
    assert_eq!(host.modifiedAt(&path).unwrap(), 1_000_000);
    assert_eq!(files.readJsonBlob::<serde_json::Value>(&reference).await.unwrap(), value);
}

/// An active transfer lease needs only a read lock, while expired leases are renewed durably.
#[tokio::test]
async fn active_blob_lease_does_not_compete_for_a_database_write_lock() {
    let node = Node::new();
    let host = node.host();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    let reference = files.storeBlob(b"leased bytes".to_vec()).await.unwrap();
    files.blobStoragePath(&reference).await.unwrap();
    let mut connection = host.openTransactionDatabase("runtime/sync/transactions.sqlite").unwrap();
    connection.executeBatch("BEGIN IMMEDIATE").unwrap();
    assert!(files.hasBlob(&reference).await.unwrap());
    let missing = RuntimeFileSyncReference { contentHash: "a".repeat(64), size: 12 };
    let invalid = RuntimeFileSyncReference { contentHash: "bad".into(), size: 12 };
    connection.executeBatch("ROLLBACK; UPDATE sync_blob_leases SET expires_ms=0").unwrap();
    let results = files.blobPresence(&[reference.clone(), invalid, missing, reference]).await.unwrap();
    assert!(matches!(results.as_slice(), [Ok(true), Err(_), Ok(false), Ok(true)]));
    let rows = connection.query("SELECT expires_ms FROM sync_blob_leases", vec![]).unwrap();
    assert_eq!(rows.len(), 2);
    let now = operit_host_api::TimeUtils::tryCurrentTimeMillis().unwrap();
    assert!(rows.iter().all(|row| row.valueAt(0).unwrap().asI64().unwrap() > now));
}

struct Node(std::path::PathBuf);
impl Node {
    fn new() -> Self { Self(std::env::temp_dir().join(format!("operit-file-index-{}", uuid::Uuid::new_v4()))) }
    fn host(&self) -> Arc<NativeRuntimeStorageHost> {
        Arc::new(NativeRuntimeStorageHost::new(self.0.join("runtime"), self.0.join("workspaces")))
    }
}
impl Drop for Node { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

/// Collects expired blobs and carriers through the shared journal.
async fn collect(files: &RuntimeFileSyncStore) {
    files.syncOperationStore.withJournal(|journal| journal.collect_blobs(files.storageHost.as_ref(), ROOT, i64::MAX, None)).await.unwrap();
}

fn legacy(host: &dyn RuntimeStorageHost, origin: &str, sequence: i64, bytes: &[u8]) -> SyncOperation {
    let reference = RuntimeFileSyncReference { contentHash: contentHash(bytes), size: bytes.len() as i64 };
    host.writeBytes(&format!("{ROOT}/blobs/{}", reference.contentHash), bytes).unwrap();
    SyncOperation { opId: format!("{origin}:{sequence}"), originDeviceId: origin.into(), sequence,
        domain: RUNTIME_FILE_SYNC_DOMAIN.into(), entityType: "file".into(), entityId: FILE.into(),
        operation: "upsert".into(), semantics: SyncOperationSemantics::EntityState,
        payload: serde_json::to_value(reference).unwrap(), createdAt: sequence, schemaVersion: 1 }
}

#[tokio::test]
async fn repeated_file_updates_only_index_live_bytes_and_keep_the_wire_protocol() {
    let node = Node::new();
    let host = node.host();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    let mut latest = Vec::new();
    for run in 0..100 {
        latest = format!("{{\"version\":2,\"run\":{run},\"output\":\"{}\"}}", "x".repeat(100_000)).into_bytes();
        files.writeOrdinaryBytes(FILE, &latest).await.unwrap();
    }
    assert!(host.list(&format!("{ROOT}/blobs")).unwrap().is_empty());
    let operations = files.syncOperationStore.operationsSince(&SyncClock::empty(), &[RUNTIME_FILE_SYNC_DOMAIN.into()], 100).await.unwrap();
    assert_eq!(operations.len(), 1);
    assert_eq!(operations[0].sequence, 100);
    let reference = RuntimeFileSyncStore::requiredBlob(&operations[0]).unwrap().unwrap();
    assert!(files.hasBlob(&reference).await.unwrap());
    let mut transferred = Vec::new();
    while transferred.len() < latest.len() {
        transferred.extend(files.readBlobChunk(&reference.contentHash, transferred.len() as i64, 64 * 1024).await.unwrap());
    }
    assert_eq!(transferred, latest);
    assert_eq!(files.readBlob(&reference).await.unwrap(), latest);
    assert_eq!(files.readStagedJson::<serde_json::Value>(&reference,&[]).await.unwrap().0, serde_json::from_slice::<serde_json::Value>(&latest).unwrap());
    let receipt = files.syncOperationStore.receipt().await.unwrap();
    assert!((1..=100).all(|sequence| receipt.containsSequence(&operations[0].originDeviceId, sequence)));

    // An unchanged old peer still downloads the same hash/size payload, then materializes it.
    let peer = Node::new();
    let peer_host = peer.host();
    let destination = RuntimeFileSyncStore::new(peer_host.clone(), ROOT);
    destination.syncOperationStore.receiveOperations(&operations).await.unwrap();
    destination.writeBlob(&reference, transferred).await.unwrap();
    RuntimeFileSyncStore::applySyncedOperation(peer_host.clone(), ROOT, FILE, "upsert", operations[0].payload.clone()).await.unwrap();
    collect(&destination).await;
    assert!(peer_host.exists(&destination.blobStoragePath(&reference).await.unwrap()).unwrap(), "pending reception must retain its blob");
    destination.syncOperationStore.completeOperations(&operations).await.unwrap();
    collect(&destination).await;
    assert!(!peer_host.exists(&destination.blobStoragePath(&reference).await.unwrap()).unwrap());
    assert_eq!(destination.readBlob(&reference).await.unwrap(), latest);
}

#[tokio::test]
async fn upgrade_deletes_old_logs_and_file_copies_after_a_durable_import() {
    let node = Node::new();
    let host = node.host();
    let operations: Vec<_> = (1..=3).map(|sequence| legacy(host.as_ref(), "old-device", sequence, format!("revision {sequence}").as_bytes())).collect();
    host.writeBytes(FILE, b"revision 3").unwrap();
    // Discovery also imports a log whose devices.json registration was lost.
    let log = format!("{ROOT}/operations/old-device.jsonl");
    let bytes = operations.iter().map(|op| serde_json::to_string(op).unwrap()+"\n").collect::<String>();
    host.writeBytes(&log, bytes.as_bytes()).unwrap();
    let quarantine = format!("{log}.quarantine");
    host.writeBytes(&quarantine, b"manual recovery evidence").unwrap();
    let pending = format!("{ROOT}/pending/orphan.json");
    host.writeBytes(&pending, b"orphan private staging").unwrap();
    {
        let journal = SyncOperationStore::new(host.clone(), ROOT);
        let exported = journal.operationsSince(&SyncClock::empty(), &[RUNTIME_FILE_SYNC_DOMAIN.into()], 100).await.unwrap();
        assert_eq!(exported, vec![operations[2].clone()]);
        assert!(!host.exists(&log).unwrap());
        assert!(!host.exists(&quarantine).unwrap());
        assert!(!host.exists(&pending).unwrap());
        assert!(host.list(&format!("{ROOT}/blobs")).unwrap().is_empty());
        assert!(journal.receipt().await.unwrap().containsSequence("old-device", 1));
    }
    let files = RuntimeFileSyncStore::new(node.host(), ROOT);
    let reference = RuntimeFileSyncStore::requiredBlob(&operations[2]).unwrap().unwrap();
    assert_eq!(files.readBlob(&reference).await.unwrap(), b"revision 3");
    assert_eq!(host.readBytes(FILE).unwrap(), b"revision 3");
}

#[tokio::test]
async fn pending_deferred_and_transaction_references_protect_legacy_content() {
    let node = Node::new();
    let host = node.host();
    let old = legacy(host.as_ref(), "remote", 1, b"pending content");
    let reference = RuntimeFileSyncStore::requiredBlob(&old).unwrap().unwrap();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    files.syncOperationStore.receiveOperations(std::slice::from_ref(&old)).await.unwrap();
    files.syncOperationStore.withJournal(|journal| journal.transaction(|tx| {
        tx.execute("INSERT OR IGNORE INTO sync_file_garbage VALUES(?1,0)", vec![crate::Transaction::text(&reference.contentHash)])?;
        Ok(())
    })).await.unwrap();
    collect(&files).await;
    assert_eq!(files.readBlob(&reference).await.unwrap(), b"pending content");
    let inventory = format!("{ROOT}/workspace_inventory.json");
    host.writeBytes(&inventory, &serde_json::to_vec(&serde_json::json!({"deferred":{"workspaces/test/file":reference}})).unwrap()).unwrap();
    files.syncOperationStore.completeOperations(std::slice::from_ref(&old)).await.unwrap();
    files.writeOrdinaryBytes(FILE, b"new live state").await.unwrap();
    collect(&files).await;
    assert!(host.exists(&files.blobStoragePath(&reference).await.unwrap()).unwrap());
    host.delete(&inventory, false).unwrap();
    let mut shared = old;
    shared.opId = "other:1".into();
    shared.originDeviceId = "other".into();
    shared.domain = "attachment".into();
    files.syncOperationStore.appendOperation(&shared).await.unwrap();
    collect(&files).await;
    assert!(host.exists(&files.blobStoragePath(&reference).await.unwrap()).unwrap());
    files.syncOperationStore.withJournal(|journal| journal.transaction(|tx|
        crate::Transaction::Journal::retire_ids(tx, [shared.opId.clone()]))).await.unwrap();
    collect(&files).await;
    assert!(!host.exists(&files.blobStoragePath(&reference).await.unwrap()).unwrap());
}

#[tokio::test]
async fn externally_changed_files_never_serve_the_previous_hash() {
    let node = Node::new();
    let host = node.host();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    files.writeOrdinaryBytes(FILE, b"before").await.unwrap();
    let reference = RuntimeFileSyncReference { contentHash: contentHash(b"before"), size: 6 };
    let modified_at = host.modifiedAt(FILE).unwrap();
    host.setModifiedAt(FILE, modified_at + 1000).unwrap();
    assert!(files.hasBlob(&reference).await.unwrap(), "metadata changes cannot invalidate identical content");
    assert_eq!(files.readBlobChunk(&reference.contentHash, 0, 3).await.unwrap(), b"bef");
    host.writeBytes(FILE, b"external edit").unwrap();
    host.setModifiedAt(FILE, modified_at + 2000).unwrap();
    assert_eq!(files.readBlobChunk(&reference.contentHash, 3, 3).await.unwrap(), b"ore", "an active transfer retains its original bytes");
    files.writeOrdinaryBytes(FILE, b"external edit").await.unwrap();
    collect(&files).await;
    assert!(!files.hasBlob(&reference).await.unwrap(), "unreferenced expired carriers are collected");
    let reference = RuntimeFileSyncReference { contentHash: contentHash(b"external edit"), size: 13 };
    host.writeBytes(FILE, b"changed content").unwrap();
    host.setModifiedAt(FILE, modified_at + 3000).unwrap();
    assert!(!files.hasBlob(&reference).await.unwrap(), "changed bytes cannot serve the old hash");
    assert!(files.readBlob(&reference).await.is_err());
    files.deleteOrdinary(FILE).await.unwrap();
    assert!(!files.hasBlob(&reference).await.unwrap());
}

#[tokio::test]
async fn upgrade_preserves_legacy_blobs_when_live_files_cannot_replace_them() {
    for live in [None, Some(b"external edit".as_slice())] {
        let node = Node::new();
        let host = node.host();
        let operation = legacy(host.as_ref(), "old-device", 1, b"original");
        let reference = RuntimeFileSyncStore::requiredBlob(&operation).unwrap().unwrap();
        host.writeBytes(&format!("{ROOT}/operations/old-device.jsonl"), serde_json::to_string(&operation).unwrap().as_bytes()).unwrap();
        if let Some(bytes) = live { host.writeBytes(FILE, bytes).unwrap(); }
        let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
        collect(&files).await;
        assert_eq!(files.readBlob(&reference).await.unwrap(), b"original");
        files.writeOrdinaryBytes(FILE, b"new state").await.unwrap();
        collect(&files).await;
        assert!(!host.exists(&files.blobStoragePath(&reference).await.unwrap()).unwrap());
    }
}

/// Reclaim private scratch databases without aging out live owners or recent upload fragments.
#[tokio::test]
async fn blob_sweep_prunes_abandoned_snapshots_and_private_writes() {
    use operit_host_api::RuntimeStorageWriteHost;
    let node = Node::new();
    let host = node.host();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    let staging = format!("{ROOT}/staging");
    let blobs = format!("{ROOT}/blobs");
    let (snapshot, writer) = crate::Transaction::sql_snapshot::SqlSnapshot::staging(host.clone()).unwrap();
    drop(writer);
    let active = host.list(&staging).unwrap().pop().unwrap().path;
    let stale = format!("{staging}/{}.sqlite", uuid::Uuid::new_v4());
    let other = format!("{staging}/keep.sqlite");
    let recent = format!("{staging}/{}.sqlite", uuid::Uuid::new_v4());
    let target = format!("{blobs}/{}", contentHash(b"live"));
    let partial = format!("{blobs}/.{}.{}.partial", contentHash(b"old"), uuid::Uuid::new_v4());
    let fresh = format!("{blobs}/.{}.{}.partial", contentHash(b"new"), uuid::Uuid::new_v4());
    for path in [&stale, &other, &recent, &partial, &fresh] {
        host.writeBytes(path, b"data").unwrap();
    }
    for path in [&active, &stale, &other, &partial] { host.setModifiedAt(path, 0).unwrap(); }
    let mut session = host.createWriteSession(&target).unwrap();
    session.writeChunk(b"live").unwrap();
    assert!(host.list(&blobs).unwrap().is_empty());
    let now = operit_host_api::TimeUtils::tryCurrentTimeMillis().unwrap();
    let sweep = async |time| files.syncOperationStore.withJournal(|journal|
        journal.collect_blobs(host.as_ref(), ROOT, time, Some(&[]))).await.unwrap();
    for _ in 0..10 {
        host.writeBytes(&format!("{staging}/{}.sqlite", uuid::Uuid::new_v4()), b"aborted").unwrap();
    }
    crate::Transaction::sql_snapshot::cleanup_staging(host.as_ref()).unwrap();
    assert_eq!(host.list(&staging).unwrap().len(), 2);
    assert!(host.exists(&active).unwrap() && host.exists(&other).unwrap());
    host.writeBytes(&recent, b"aborted again").unwrap();
    // The last peer may have been removed before any complete inventory was exchanged.
    files.syncOperationStore.withJournal(|journal|
        journal.collect_blobs(host.as_ref(), ROOT, now, None)).await.unwrap();
    assert!(!host.exists(&stale).unwrap());
    assert!(!host.exists(&recent).unwrap());
    assert!(host.exists(&active).unwrap());
    sweep(now).await;
    for path in [&stale, &partial] { assert!(!host.exists(path).unwrap()); }
    for path in [&fresh, &other] { assert!(host.exists(path).unwrap()); }
    sweep(now + 90_000_000).await;
    assert!(host.exists(&active).unwrap());
    session.commit().unwrap();
    assert_eq!(host.readBytes(&target).unwrap(), b"live");
    drop(snapshot);
    assert!(!host.exists(&active).unwrap());
}

/// Checkpoint expiry uses the latest block time and respects a newly resumed transfer.
#[tokio::test]
async fn partial_blob_sweep_uses_file_times_and_transfer_leases() {
    let node = Node::new();
    let host = node.host();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    let now = operit_host_api::TimeUtils::tryCurrentTimeMillis().unwrap();
    let sweep = async |time| files.syncOperationStore.withJournal(|journal|
        journal.collect_blobs(host.as_ref(), ROOT, time, None)).await.unwrap();
    let reference = RuntimeFileSyncReference { contentHash: contentHash(b"large"), size: 3 * 1024 * 1024 };
    let directory = files.partialBlobDirectory(&reference).unwrap();
    let first = format!("{directory}/0");
    let last = format!("{directory}/1048576");
    host.writeBytes(&first, b"first").unwrap();
    host.setModifiedAt(&first, 0).unwrap();
    host.writeBytes(&last, b"last").unwrap();
    sweep(now).await;
    assert!(host.exists(&first).unwrap());
    host.setModifiedAt(&last, 0).unwrap();
    files.blobStoragePath(&reference).await.unwrap();
    sweep(now).await;
    assert!(host.exists(&last).unwrap());
    sweep(now + 3_600_000).await;
    assert!(!host.exists(&directory).unwrap());
}

#[tokio::test]
async fn blob_sweep_keeps_sql_roots_and_active_transfers_then_reclaims_replaced_initializers() {
    let node = Node::new();
    let host = node.host();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    let path = "runtime/owner.sqlite".to_owned();
    let mut database = host.openTransactionDatabase(&path).unwrap();
    database.executeBatch("CREATE TABLE _operit_transaction_initialization(original TEXT);
        CREATE TABLE _operit_log(payload TEXT);
        CREATE TABLE sync_sql_operations(opId TEXT);").unwrap();
    let current = files.storeJsonBlob(serde_json::json!({"initialize":"current"})).await.unwrap();
    let history = files.storeJsonBlob(serde_json::json!({"operation":"retained"})).await.unwrap();
    let orphan = files.storeJsonBlob(serde_json::json!({"snapshot":"obsolete"})).await.unwrap();
    let v1 = serde_json::json!({"schemaVersion":1,"payload":{"transactionBlob":&current}});
    database.execute("INSERT INTO _operit_transaction_initialization VALUES(?1)",
        vec![operit_host_api::SqliteValue::Text(v1.to_string())]).unwrap();
    database.execute("INSERT INTO _operit_log VALUES(?1)",
        vec![operit_host_api::SqliteValue::Text(serde_json::to_string(&history).unwrap())]).unwrap();
    let sweep = async |now| files.syncOperationStore.withJournal(|journal|
        journal.collect_blobs(host.as_ref(), ROOT, now, Some(std::slice::from_ref(&path)))).await.unwrap();
    let blob = |reference: &RuntimeFileSyncReference| format!("{ROOT}/blobs/{}", reference.contentHash);
    // An old file being read by a peer is protected even when it has no durable owner.
    host.setModifiedAt(&blob(&orphan), 0).unwrap();
    files.readBlobChunk(&orphan.contentHash, 0, 1).await.unwrap();
    sweep(operit_host_api::TimeUtils::tryCurrentTimeMillis().unwrap()).await;
    assert!(host.exists(&blob(&orphan)).unwrap());
    sweep(i64::MAX).await;
    assert!(!host.exists(&blob(&orphan)).unwrap());
    assert!(host.exists(&blob(&current)).unwrap());
    assert!(host.exists(&blob(&history)).unwrap());
    // The next initializer atomically replaces the previous root; no unbounded snapshot history remains.
    database.execute("DELETE FROM _operit_transaction_initialization", vec![]).unwrap();
    let replacement = files.storeJsonBlob(serde_json::json!({"initialize":"replacement"})).await.unwrap();
    database.execute("INSERT INTO _operit_transaction_initialization VALUES(?1)",vec![operit_host_api::SqliteValue::Text(serde_json::to_string(&replacement).unwrap())]).unwrap();
    sweep(i64::MAX).await;
    assert!(!host.exists(&blob(&current)).unwrap());
    assert!(host.exists(&blob(&replacement)).unwrap());
    assert!(host.exists(&blob(&history)).unwrap());
}

#[tokio::test]
async fn prepared_carriers_keep_verified_revisions_after_source_changes_and_reopen() {
    let node = Node::new();
    let host = node.host();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    let mut references = Vec::new();
    for (suffix, bytes) in [("first", vec![1; 32]), ("second", vec![2; 192 * 1024])] {
        let path = format!("{FILE}.{suffix}");
        files.writeOrdinaryBytes(&path, &bytes).await.unwrap();
        references.push(RuntimeFileSyncReference { contentHash: contentHash(&bytes), size: bytes.len() as i64 });
    }
    let pending = files.syncOperationStore.pendingOperationIds().await.unwrap();
    files.prepareBlobReads(&references.iter().collect::<Vec<_>>()).await.unwrap();
    for suffix in ["first", "second"] { host.writeBytes(&format!("{FILE}.{suffix}"), b"external replacement").unwrap(); }
    let reopened = RuntimeFileSyncStore::new(node.host(), ROOT);
    assert_eq!(reopened.readBlob(&references[0]).await.unwrap(), vec![1; 32]);
    assert_eq!(reopened.readBlob(&references[1]).await.unwrap(), vec![2; 192 * 1024]);
    assert_eq!(files.syncOperationStore.pendingOperationIds().await.unwrap(), pending);
    // Cached carriers can be prepared repeatedly without consulting the changed live files.
    reopened.prepareBlobReads(&references.iter().collect::<Vec<_>>()).await.unwrap();
}

/// Export the delivery page against the receiver's actual durable receipt.
async fn file_delivery(source: &RuntimeFileSyncStore, target: &RuntimeFileSyncStore) -> Vec<SyncOperation> {
    let receipt = target.syncOperationStore.receipt().await.unwrap();
    let plan = source.syncOperationStore.planOperationsSinceWithInventory(
        &receipt, &[RUNTIME_FILE_SYNC_DOMAIN.into()], 100, None).await.unwrap();
    let (page, errors) = crate::SyncOperationStore::readPlannedSyncOperations(plan, 100, usize::MAX,
        async |op| source.prepareTransactionForTransport(op).await).await.unwrap();
    assert!(errors.is_empty(), "{errors:?}");
    page
}

/// Apply ordinary files through the store after transferring the requested content.
async fn deliver_files(source: &RuntimeFileSyncStore, target: &RuntimeFileSyncStore, page: &[SyncOperation]) {
    for op in page {
        let reference = RuntimeFileSyncStore::requiredBlob(op).unwrap().unwrap();
        target.writeBlob(&reference, source.readBlob(&reference).await.unwrap()).await.unwrap();
    }
    let pending = target.syncOperationStore.receiveOperations(page).await.unwrap();
    target.prepareSyncedOperations(&pending).await.unwrap();
    for result in target.materializeFiles(&pending).await.unwrap().into_values() { result.unwrap(); }
    target.syncOperationStore.completeOperations(&pending).await.unwrap();
}

/// Every required original advertised to a joining device must have a holder.
async fn check_join(source: &RuntimeFileSyncStore, target: &RuntimeFileSyncStore, stage: &str) {
    let page = file_delivery(source, target).await;
    assert!(!page.is_empty());
    for op in page {
        assert!(!crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::owns(&op));
        let reference = RuntimeFileSyncStore::requiredBlob(&op).unwrap().unwrap();
        let mut presence = [false; 2];
        for (present, store) in presence.iter_mut().zip([source, target]) {
            *present = store.blobPresence(std::slice::from_ref(&reference)).await.unwrap().remove(0).unwrap();
        }
        eprintln!("{stage} op={} hash={} presence={presence:?}", op.opId, reference.contentHash);
        assert_ne!(presence, [false, false], "{stage}: blob {} is missing from both direct peers", reference.contentHash);
    }
}

/// Exercise concurrent writes to the same file followed by collection and a fresh join.
#[tokio::test]
async fn reproduce_missing_blob_concurrent_edits() {
    let nodes = [Node::new(), Node::new(), Node::new()];
    let [a,b,c] = nodes.each_ref().map(|node| RuntimeFileSyncStore::new(node.host(), ROOT));
    a.writeOrdinaryBytes(FILE, b"v1").await.unwrap();
    deliver_files(&a, &b, &file_delivery(&a, &b).await).await;
    a.writeOrdinaryBytes(FILE, b"version A").await.unwrap();
    b.writeOrdinaryBytes(FILE, b"version B").await.unwrap();
    let (left, right) = (file_delivery(&a, &b).await, file_delivery(&b, &a).await);
    assert_eq!((left.len(), right.len()), (1,1));
    deliver_files(&a, &b, &left).await;
    deliver_files(&b, &a, &right).await;
    assert_eq!(a.storageHost.readBytes(FILE).unwrap(), b.storageHost.readBytes(FILE).unwrap());
    for source in [&a, &b] { collect(source).await; check_join(source, &c, "concurrent").await; }
}

/// Compare the same exported original before and after an unjournaled host overwrite.
#[tokio::test]
async fn reproduce_missing_blob_external_edit() {
    let nodes = [Node::new(), Node::new()];
    let [a,c] = nodes.each_ref().map(|node| RuntimeFileSyncStore::new(node.host(), ROOT));
    a.writeOrdinaryBytes(FILE, b"v1").await.unwrap();
    check_join(&a, &c, "before").await;
    let host = nodes[0].host();
    let modified = host.modifiedAt(FILE).unwrap();
    host.writeBytes(FILE, b"external edit").unwrap();
    host.setModifiedAt(FILE, modified + 3000).unwrap();
    check_join(&a, &c, "after").await;
    let page = file_delivery(&a, &c).await;
    assert_eq!(page.len(), 1);
    deliver_files(&a, &c, &page).await;
    assert_eq!(c.storageHost.readBytes(FILE).unwrap(), b"external edit");
    host.setModifiedAt(FILE, modified + 6000).unwrap();
    assert!(file_delivery(&a, &c).await.is_empty());
    host.delete(FILE, false).unwrap();
    let deleted = file_delivery(&a, &c).await;
    assert_eq!(deleted.len(), 1);
    assert_eq!(deleted[0].operation, "delete");
    assert!(RuntimeFileSyncStore::requiredBlob(&deleted[0]).unwrap().is_none());
}

/// A page can outlive the live file that backed it when it was exported.
#[tokio::test]
async fn reproduce_other_missing_blob_write_during_delivery() {
    let nodes = [Node::new(), Node::new()];
    let [a, b] = nodes.each_ref().map(|n| RuntimeFileSyncStore::new(n.host(), ROOT));
    a.writeOrdinaryBytes(FILE, b"original").await.unwrap();
    let page = file_delivery(&a, &b).await;
    assert_eq!(page.len(), 1);
    let old = RuntimeFileSyncStore::requiredBlob(&page[0]).unwrap().unwrap();
    a.writeOrdinaryBytes(FILE, b"updated").await.unwrap();
    let mut holders = [false; 2];
    for (present, store) in holders.iter_mut().zip([&a, &b]) {
        *present = store.blobPresence(std::slice::from_ref(&old)).await.unwrap().remove(0).unwrap();
    }
    let fresh = file_delivery(&a, &b).await;
    assert_eq!(fresh.len(), 1);
    let new = RuntimeFileSyncStore::requiredBlob(&fresh[0]).unwrap().unwrap();
    assert_eq!(a.readBlob(&new).await.unwrap(), b"updated");
    assert_eq!(a.readBlob(&old).await.unwrap(), b"original");
    assert_ne!(holders, [false, false], "exported original lost before presence check");
}

/// A late losing revision can depend on another path after deduplicated collection.
#[tokio::test]
async fn reproduce_other_missing_blob_shared_source() {
    const OTHER: &str = "runtime/plugin_data/space/com.operit.workflow/other.json";
    let nodes = [Node::new(), Node::new(), Node::new()];
    let [a, b, c] = nodes.each_ref().map(|n| RuntimeFileSyncStore::new(n.host(), ROOT));
    a.writeOrdinaryBytes(FILE, b"old").await.unwrap();
    let late = file_delivery(&a, &b).await;
    assert_eq!(late.len(), 1);
    let old = RuntimeFileSyncStore::requiredBlob(&late[0]).unwrap().unwrap();
    b.writeOrdinaryBytes(OTHER, b"old").await.unwrap();
    b.writeOrdinaryBytes(FILE, b"winner").await.unwrap();
    deliver_files(&a, &b, &late).await;
    assert_eq!(b.storageHost.readBytes(FILE).unwrap(), b"winner");
    collect(&b).await;
    assert!(b.hasBlob(&old).await.unwrap());
    assert!(!b.storageHost.exists(&b.blobStoragePath(&old).await.unwrap()).unwrap());
    b.writeOrdinaryBytes(OTHER, b"other updated").await.unwrap();
    let receipt = b.syncOperationStore.receipt().await.unwrap();
    assert!(receipt.containsSequence(&late[0].originDeviceId, late[0].sequence));
    let page = file_delivery(&b, &c).await;
    assert_eq!(page.len(), 2);
    assert!(!page.iter().any(|op| op.opId == late[0].opId));
    check_join(&b, &c, "shared source").await;
}

/// Upgrade an existing journal without resurrecting a deletion or sealing pending work.
#[tokio::test]
async fn file_winner_upgrade_preserves_receipts_and_pending_files() {
    let node = Node::new();
    let host = node.host();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    let store = &files.syncOperationStore;
    files.deleteOrdinary(FILE).await.unwrap();
    let old = legacy(host.as_ref(), "late", 1, b"old");
    let pending = legacy(host.as_ref(), "pending", 1, b"pending");
    store.appendOperation(&old).await.unwrap();
    store.receiveOperations(std::slice::from_ref(&pending)).await.unwrap();
    store.withJournal(|journal| {
        journal.transaction(|tx| {
            tx.execute("DELETE FROM journal_meta WHERE key='file_winners'", vec![])?;
            Ok(())
        })?;
        journal.migrate_file_index(host.as_ref())?;
        journal.migrate_file_index(host.as_ref())?;
        let applied = journal.operations_with_status(0, Some(RUNTIME_FILE_SYNC_DOMAIN))?;
        assert_eq!(applied.len(), 1);
        assert_eq!(applied[0].operation, "delete");
        Ok(())
    }).await.unwrap();
    assert!(store.receipt().await.unwrap().containsSequence("late", 1));
    assert_eq!(store.pendingOperations().await.unwrap(), vec![pending]);
}
