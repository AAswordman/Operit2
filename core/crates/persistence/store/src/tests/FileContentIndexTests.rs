use super::*;
use crate::SyncOperationStore::{SyncClock, SyncOperationKnowledge};
use operit_host_native_storage::NativeRuntimeStorageHost;

const ROOT: &str = "runtime/sync";
const FILE: &str = "runtime/plugin_data/space/com.operit.workflow/workflows.json";

/// Repeated exports renew the lease without rewriting an already published immutable blob.
#[test]
fn immutable_json_blobs_are_published_once() {
    let node = Node::new();
    let host = node.host();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    let value = serde_json::json!({"value":"same bytes".repeat(8192)});
    let reference = files.storeJsonBlob(&value).unwrap();
    let path = files.blobStoragePath(&reference).unwrap();
    host.setModifiedAt(&path, 1_000_000).unwrap();
    assert_eq!(files.storeJsonBlob(&value).unwrap(), reference);
    assert_eq!(host.modifiedAt(&path).unwrap(), 1_000_000);
    assert_eq!(files.readJsonBlob::<serde_json::Value>(&reference).unwrap(), value);
}

/// An active transfer lease needs only a read lock, while expired leases are renewed durably.
#[test]
fn active_blob_lease_does_not_compete_for_a_database_write_lock() {
    let node = Node::new();
    let host = node.host();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    let reference = files.storeBlob(b"leased bytes").unwrap();
    files.blobStoragePath(&reference).unwrap();
    let mut connection = host.openTransactionDatabase("runtime/sync/transactions.sqlite").unwrap();
    connection.executeBatch("BEGIN IMMEDIATE").unwrap();
    assert!(files.hasBlob(&reference).unwrap());
    let missing = RuntimeFileSyncReference { contentHash: "a".repeat(64), size: 12 };
    let invalid = RuntimeFileSyncReference { contentHash: "bad".into(), size: 12 };
    connection.executeBatch("ROLLBACK; UPDATE sync_blob_leases SET expires_ms=0").unwrap();
    let results = files.blobPresence(&[reference.clone(), invalid, missing, reference]).unwrap();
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

fn collect(files: &RuntimeFileSyncStore) {
    files.syncOperationStore.withJournal(|journal| journal.collect_blobs(files.storageHost.as_ref(), ROOT, i64::MAX, None)).unwrap();
}

fn legacy(host: &dyn RuntimeStorageHost, origin: &str, sequence: i64, bytes: &[u8]) -> SyncOperation {
    let reference = RuntimeFileSyncReference { contentHash: contentHash(bytes), size: bytes.len() as i64 };
    host.writeBytes(&format!("{ROOT}/blobs/{}", reference.contentHash), bytes).unwrap();
    SyncOperation { opId: format!("{origin}:{sequence}"), originDeviceId: origin.into(), sequence,
        domain: RUNTIME_FILE_SYNC_DOMAIN.into(), entityType: "file".into(), entityId: FILE.into(),
        operation: "upsert".into(), semantics: SyncOperationSemantics::EntityState,
        payload: serde_json::to_value(reference).unwrap(), createdAt: sequence, schemaVersion: 1 }
}

#[test]
fn repeated_file_updates_only_index_live_bytes_and_keep_the_wire_protocol() {
    let node = Node::new();
    let host = node.host();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    let mut latest = Vec::new();
    for run in 0..100 {
        latest = format!("{{\"version\":2,\"run\":{run},\"output\":\"{}\"}}", "x".repeat(100_000)).into_bytes();
        files.writeBytes(FILE, &latest).unwrap();
    }
    assert!(host.list(&format!("{ROOT}/blobs")).unwrap().is_empty());
    let operations = files.syncOperationStore.operationsSince(&SyncClock::empty(), &[RUNTIME_FILE_SYNC_DOMAIN.into()], 100).unwrap();
    assert_eq!(operations.len(), 1);
    assert_eq!(operations[0].sequence, 100);
    let reference = RuntimeFileSyncStore::requiredBlob(&operations[0]).unwrap().unwrap();
    assert!(files.hasBlob(&reference).unwrap());
    let mut transferred = Vec::new();
    while transferred.len() < latest.len() {
        transferred.extend(files.readBlobChunk(&reference.contentHash, transferred.len() as i64, 64 * 1024).unwrap());
    }
    assert_eq!(transferred, latest);
    assert_eq!(files.readBlob(&reference).unwrap(), latest);
    assert_eq!(files.readStagedJson::<serde_json::Value>(&reference,&[]).unwrap().0, serde_json::from_slice::<serde_json::Value>(&latest).unwrap());
    let receipt = files.syncOperationStore.receipt().unwrap();
    assert!((1..=100).all(|sequence| receipt.containsSequence(&operations[0].originDeviceId, sequence)));

    // An unchanged old peer still downloads the same hash/size payload, then materializes it.
    let peer = Node::new();
    let peer_host = peer.host();
    let destination = RuntimeFileSyncStore::new(peer_host.clone(), ROOT);
    destination.syncOperationStore.receiveOperations(&operations).unwrap();
    destination.writeBlob(&reference, &transferred).unwrap();
    RuntimeFileSyncStore::applySyncedOperation(peer_host.clone(), ROOT, FILE, "upsert", operations[0].payload.clone()).unwrap();
    collect(&destination);
    assert!(peer_host.exists(&destination.blobStoragePath(&reference).unwrap()).unwrap(), "pending reception must retain its blob");
    destination.syncOperationStore.completeOperations(&operations).unwrap();
    collect(&destination);
    assert!(!peer_host.exists(&destination.blobStoragePath(&reference).unwrap()).unwrap());
    assert_eq!(destination.readBlob(&reference).unwrap(), latest);
}

#[test]
fn upgrade_deletes_old_logs_and_file_copies_after_a_durable_import() {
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
        let exported = journal.operationsSince(&SyncClock::empty(), &[RUNTIME_FILE_SYNC_DOMAIN.into()], 100).unwrap();
        assert_eq!(exported, vec![operations[2].clone()]);
        assert!(!host.exists(&log).unwrap());
        assert!(!host.exists(&quarantine).unwrap());
        assert!(!host.exists(&pending).unwrap());
        assert!(host.list(&format!("{ROOT}/blobs")).unwrap().is_empty());
        assert!(journal.receipt().unwrap().containsSequence("old-device", 1));
    }
    let files = RuntimeFileSyncStore::new(node.host(), ROOT);
    let reference = RuntimeFileSyncStore::requiredBlob(&operations[2]).unwrap().unwrap();
    assert_eq!(files.readBlob(&reference).unwrap(), b"revision 3");
    assert_eq!(host.readBytes(FILE).unwrap(), b"revision 3");
}

#[test]
fn pending_deferred_and_transaction_references_protect_legacy_content() {
    let node = Node::new();
    let host = node.host();
    let old = legacy(host.as_ref(), "remote", 1, b"pending content");
    let reference = RuntimeFileSyncStore::requiredBlob(&old).unwrap().unwrap();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    files.syncOperationStore.receiveOperations(std::slice::from_ref(&old)).unwrap();
    files.syncOperationStore.withJournal(|journal| journal.transaction(|tx| {
        tx.execute("INSERT OR IGNORE INTO sync_file_garbage VALUES(?1,0)", vec![crate::Transaction::text(&reference.contentHash)])?;
        Ok(())
    })).unwrap();
    collect(&files);
    assert_eq!(files.readBlob(&reference).unwrap(), b"pending content");
    let inventory = format!("{ROOT}/workspace_inventory.json");
    host.writeBytes(&inventory, &serde_json::to_vec(&serde_json::json!({"deferred":{"workspaces/test/file":reference}})).unwrap()).unwrap();
    files.syncOperationStore.completeOperations(std::slice::from_ref(&old)).unwrap();
    files.writeBytes(FILE, b"new live state").unwrap();
    collect(&files);
    assert!(host.exists(&files.blobStoragePath(&reference).unwrap()).unwrap());
    host.delete(&inventory, false).unwrap();
    let mut shared = old;
    shared.opId = "other:1".into();
    shared.originDeviceId = "other".into();
    shared.domain = "attachment".into();
    files.syncOperationStore.appendOperation(&shared).unwrap();
    collect(&files);
    assert!(host.exists(&files.blobStoragePath(&reference).unwrap()).unwrap());
    files.syncOperationStore.withJournal(|journal| journal.transaction(|tx|
        crate::Transaction::Journal::retire_ids(tx, [shared.opId.clone()]))).unwrap();
    collect(&files);
    assert!(!host.exists(&files.blobStoragePath(&reference).unwrap()).unwrap());
}

#[test]
fn externally_changed_files_never_serve_the_previous_hash() {
    let node = Node::new();
    let host = node.host();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    files.writeBytes(FILE, b"before").unwrap();
    let reference = RuntimeFileSyncReference { contentHash: contentHash(b"before"), size: 6 };
    let modified_at = host.modifiedAt(FILE).unwrap();
    host.setModifiedAt(FILE, modified_at + 1000).unwrap();
    assert!(files.hasBlob(&reference).unwrap(), "metadata changes cannot invalidate identical content");
    assert_eq!(files.readBlobChunk(&reference.contentHash, 0, 3).unwrap(), b"bef");
    host.writeBytes(FILE, b"external edit").unwrap();
    host.setModifiedAt(FILE, modified_at + 2000).unwrap();
    assert_eq!(files.readBlobChunk(&reference.contentHash, 3, 3).unwrap(), b"ore", "an active transfer retains its original bytes");
    files.writeBytes(FILE, b"external edit").unwrap();
    collect(&files);
    assert!(!files.hasBlob(&reference).unwrap(), "unreferenced expired carriers are collected");
    let reference = RuntimeFileSyncReference { contentHash: contentHash(b"external edit"), size: 13 };
    host.writeBytes(FILE, b"changed content").unwrap();
    host.setModifiedAt(FILE, modified_at + 3000).unwrap();
    assert!(!files.hasBlob(&reference).unwrap(), "changed bytes cannot serve the old hash");
    assert!(files.readBlob(&reference).is_err());
    files.delete(FILE).unwrap();
    assert!(!files.hasBlob(&reference).unwrap());
}

#[test]
fn upgrade_preserves_legacy_blobs_when_live_files_cannot_replace_them() {
    for live in [None, Some(b"external edit".as_slice())] {
        let node = Node::new();
        let host = node.host();
        let operation = legacy(host.as_ref(), "old-device", 1, b"original");
        let reference = RuntimeFileSyncStore::requiredBlob(&operation).unwrap().unwrap();
        host.writeBytes(&format!("{ROOT}/operations/old-device.jsonl"), serde_json::to_string(&operation).unwrap().as_bytes()).unwrap();
        if let Some(bytes) = live { host.writeBytes(FILE, bytes).unwrap(); }
        let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
        collect(&files);
        assert_eq!(files.readBlob(&reference).unwrap(), b"original");
        files.writeBytes(FILE, b"new state").unwrap();
        collect(&files);
        assert!(!host.exists(&files.blobStoragePath(&reference).unwrap()).unwrap());
    }
}

/// Checkpoint expiry uses the latest block time and respects a newly resumed transfer.
#[test]
fn partial_blob_sweep_uses_file_times_and_transfer_leases() {
    let node = Node::new();
    let host = node.host();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    let now = operit_host_api::TimeUtils::tryCurrentTimeMillis().unwrap();
    let sweep = |time| files.syncOperationStore.withJournal(|journal|
        journal.collect_blobs(host.as_ref(), ROOT, time, Some(&[]))).unwrap();
    let reference = RuntimeFileSyncReference { contentHash: contentHash(b"large"), size: 3 * 1024 * 1024 };
    let directory = files.partialBlobDirectory(&reference).unwrap();
    let first = format!("{directory}/0");
    let last = format!("{directory}/1048576");
    host.writeBytes(&first, b"first").unwrap();
    host.setModifiedAt(&first, 0).unwrap();
    host.writeBytes(&last, b"last").unwrap();
    sweep(now);
    assert!(host.exists(&first).unwrap());
    host.setModifiedAt(&last, 0).unwrap();
    files.blobStoragePath(&reference).unwrap();
    sweep(now);
    assert!(host.exists(&last).unwrap());
    sweep(now + 3_600_000);
    assert!(!host.exists(&directory).unwrap());
}

#[test]
fn blob_sweep_keeps_sql_roots_and_active_transfers_then_reclaims_replaced_initializers() {
    let node = Node::new();
    let host = node.host();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    let path = "runtime/owner.sqlite".to_owned();
    let mut database = host.openTransactionDatabase(&path).unwrap();
    database.executeBatch("CREATE TABLE _operit_transaction_initialization(original TEXT);
        CREATE TABLE _operit_log(payload TEXT);
        CREATE TABLE sync_sql_operations(opId TEXT);").unwrap();
    let current = files.storeJsonBlob(&serde_json::json!({"initialize":"current"})).unwrap();
    let history = files.storeJsonBlob(&serde_json::json!({"operation":"retained"})).unwrap();
    let orphan = files.storeJsonBlob(&serde_json::json!({"snapshot":"obsolete"})).unwrap();
    for (table, reference) in [("_operit_transaction_initialization", &current),("_operit_log", &history)] {
        database.execute(&format!("INSERT INTO {table} VALUES(?1)"), vec![operit_host_api::SqliteValue::Text(serde_json::to_string(reference).unwrap())]).unwrap();
    }
    let sweep = |now| files.syncOperationStore.withJournal(|journal|
        journal.collect_blobs(host.as_ref(), ROOT, now, Some(std::slice::from_ref(&path)))).unwrap();
    let blob = |reference: &RuntimeFileSyncReference| format!("{ROOT}/blobs/{}", reference.contentHash);
    // An old file being read by a peer is protected even when it has no durable owner.
    host.setModifiedAt(&blob(&orphan), 0).unwrap();
    files.readBlobChunk(&orphan.contentHash, 0, 1).unwrap();
    sweep(operit_host_api::TimeUtils::tryCurrentTimeMillis().unwrap());
    assert!(host.exists(&blob(&orphan)).unwrap());
    sweep(i64::MAX);
    assert!(!host.exists(&blob(&orphan)).unwrap());
    assert!(host.exists(&blob(&current)).unwrap());
    assert!(host.exists(&blob(&history)).unwrap());
    // The next initializer atomically replaces the previous root; no unbounded snapshot history remains.
    database.execute("DELETE FROM _operit_transaction_initialization", vec![]).unwrap();
    let replacement = files.storeJsonBlob(&serde_json::json!({"initialize":"replacement"})).unwrap();
    database.execute("INSERT INTO _operit_transaction_initialization VALUES(?1)",vec![operit_host_api::SqliteValue::Text(serde_json::to_string(&replacement).unwrap())]).unwrap();
    sweep(i64::MAX);
    assert!(!host.exists(&blob(&current)).unwrap());
    assert!(host.exists(&blob(&replacement)).unwrap());
    assert!(host.exists(&blob(&history)).unwrap());
}

#[test]
fn prepared_carriers_keep_verified_revisions_after_source_changes_and_reopen() {
    let node = Node::new();
    let host = node.host();
    let files = RuntimeFileSyncStore::new(host.clone(), ROOT);
    let mut references = Vec::new();
    for (suffix, bytes) in [("first", vec![1; 32]), ("second", vec![2; 192 * 1024])] {
        let path = format!("{FILE}.{suffix}");
        files.writeBytes(&path, &bytes).unwrap();
        references.push(RuntimeFileSyncReference { contentHash: contentHash(&bytes), size: bytes.len() as i64 });
    }
    let pending = files.syncOperationStore.pendingOperationIds().unwrap();
    files.prepareBlobReads(&references.iter().collect::<Vec<_>>()).unwrap();
    for suffix in ["first", "second"] { host.writeBytes(&format!("{FILE}.{suffix}"), b"external replacement").unwrap(); }
    let reopened = RuntimeFileSyncStore::new(node.host(), ROOT);
    assert_eq!(reopened.readBlob(&references[0]).unwrap(), vec![1; 32]);
    assert_eq!(reopened.readBlob(&references[1]).unwrap(), vec![2; 192 * 1024]);
    assert_eq!(files.syncOperationStore.pendingOperationIds().unwrap(), pending);
    // Cached carriers can be prepared repeatedly without consulting the changed live files.
    reopened.prepareBlobReads(&references.iter().collect::<Vec<_>>()).unwrap();
}
