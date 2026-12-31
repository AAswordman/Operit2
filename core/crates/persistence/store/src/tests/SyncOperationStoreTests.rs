use super::*;
use crate::CoreNodeIdentityStore::CoreNodeIdentityStore;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::Barrier;

use operit_host_api::{HostError, RuntimeStorageEntry};
use operit_util::RuntimeStorageLayout::{
    CONFIG_PREFERENCES_DIR_PATH, RUNTIME_WEBSESSION_BROWSER_BOOKMARKS_PATH,
};
use serde_json::{json, Value};

#[derive(Clone, Default)]
struct MemoryStorageHost {
    journalHost: Arc<crate::transaction_test_host::TransactionJournalHost>,
    releasePreferencesCache: bool,
    files: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    writeCount: Arc<AtomicUsize>,
    readCount: Arc<AtomicUsize>,
    policyReads: Arc<AtomicUsize>,
    rangeBytes: Arc<AtomicUsize>,
    forbidWholeJournalReads: Arc<AtomicBool>,
    forbidControlHistoryReads: Arc<AtomicBool>,
    forbidWholePolicyReads: Arc<AtomicBool>,
    failAtomic: Arc<AtomicUsize>,
    failDelete: Arc<AtomicUsize>,
    journalOpenCount: Arc<AtomicUsize>,
}

impl MemoryStorageHost {
    /// Returns the number of complete writes and appends served by this test host.
    fn writeCount(&self) -> usize {
        self.writeCount.load(Ordering::SeqCst)
    }
}

impl RuntimeStorageHost for MemoryStorageHost {
    fn openTransactionDatabase(&self, path: &str) -> operit_host_api::HostResult<Box<dyn operit_host_api::RuntimeSqliteConnection>> {
        self.journalOpenCount.fetch_add(1, Ordering::SeqCst);
        self.journalHost.open(path)
    }

    fn retainPreferencesCache(&self) -> bool { !self.releasePreferencesCache }
    /// Confirms synchronous in-memory publication without copying or rewriting bytes.
    fn flushFile(&self, path: &str) -> operit_host_api::HostResult<()> {
        if !self.exists(path)? {
            return Err(operit_host_api::HostError::new("runtime storage entry not found"));
        }
        Ok(())
    }

    fn runtimeRootDir(&self) -> Option<std::path::PathBuf> {
        None
    }

    fn workspaceRootDir(&self) -> Option<std::path::PathBuf> {
        None
    }

    fn readBytes(&self, path: &str) -> operit_host_api::HostResult<Vec<u8>> {
        if self.forbidControlHistoryReads.load(Ordering::SeqCst)
            && (path.ends_with(".jsonl") || path.ends_with("space_policy.preferences.json")) {
            return Err(HostError::new("control query attempted to read authority history"));
        }
        if self.forbidWholeJournalReads.load(Ordering::SeqCst) && path.ends_with(".jsonl") {
            return Err(HostError::new("unbounded journal read"));
        }
        if self.forbidWholePolicyReads.load(Ordering::SeqCst) && path.ends_with("space_policy.preferences.json") {
            return Err(HostError::new("unbounded policy read"));
        }
        self.readCount.fetch_add(1, Ordering::SeqCst);
        if path.ends_with("space_policy.preferences.json") { self.policyReads.fetch_add(1, Ordering::SeqCst); }
        let files = self
            .files
            .lock()
            .map_err(|error| HostError::new(error.to_string()))?;
        match files.get(path) {
            Some(content) => Ok(content.clone()),
            None => Err(HostError::new(format!(
                "missing runtime storage file: {path}"
            ))),
        }
    }

    /// Reads one bounded byte range from an in-memory test file.
    fn readBytesRange(
        &self,
        path: &str,
        offset: u64,
        length: usize,
    ) -> operit_host_api::HostResult<Vec<u8>> {
        if self.forbidControlHistoryReads.load(Ordering::SeqCst)
            && (path.ends_with(".jsonl") || path.ends_with("space_policy.preferences.json")) {
            return Err(HostError::new("control query attempted to read authority history"));
        }
        if self.forbidWholeJournalReads.load(Ordering::SeqCst) && path.ends_with(".jsonl") {
            assert!(length <= crate::LegacyTransactionImport::JOURNAL_READ_BYTES);
        }
        self.readCount.fetch_add(1, Ordering::SeqCst);
        if path.ends_with("space_policy.preferences.json") { self.policyReads.fetch_add(1, Ordering::SeqCst); }
        let files = self.files.lock().map_err(|error| HostError::new(error.to_string()))?;
        let content = files.get(path).ok_or_else(|| HostError::new("missing runtime storage file"))?;
        let start = usize::try_from(offset)
            .map_err(|_| HostError::new("runtime storage offset does not fit usize"))?;
        if start >= content.len() {
            return Ok(Vec::new());
        }
        let end = start
            .checked_add(length)
            .ok_or_else(|| HostError::new("runtime storage byte range overflows usize"))?
            .min(content.len());
        self.rangeBytes.fetch_add(end - start, Ordering::SeqCst);
        Ok(content[start..end].to_vec())
    }

    /// Atomically replaces one in-memory file.

    fn writeBytesAtomically(&self, path: &str, content: &[u8]) -> operit_host_api::HostResult<()> {
        match self.failAtomic.load(Ordering::SeqCst) {
            1 if path.ends_with("receive_state.json") => return Err(HostError::new("receive ledger commit failed")),
            2 if path.contains("/pending/") => return Err(HostError::new("pending record commit failed")),
            4 if path.ends_with(".quarantine") => return Err(HostError::new("quarantine commit failed")),
            3 if path.ends_with("clocks.json") => return Err(HostError::new("clock commit failed")),
            _ => {},
        }
        self.writeBytes(path, content)
    }

    fn writeBytes(&self, path: &str, content: &[u8]) -> operit_host_api::HostResult<()> {
        self.writeCount.fetch_add(1, Ordering::SeqCst);
        let mut files = self
            .files
            .lock()
            .map_err(|error| HostError::new(error.to_string()))?;
        files.insert(path.to_string(), content.to_vec());
        Ok(())
    }

    /// Appends bytes to one in-memory sync-operation storage entry.
    fn appendBytes(&self, path: &str, content: &[u8]) -> operit_host_api::HostResult<()> {
        self.writeCount.fetch_add(1, Ordering::SeqCst);
        self.files
            .lock()
            .map_err(|error| HostError::new(error.to_string()))?
            .entry(path.to_string())
            .or_default()
            .extend_from_slice(content);
        Ok(())
    }

    fn delete(&self, path: &str, _recursive: bool) -> operit_host_api::HostResult<()> {
        if self.failDelete.swap(0, Ordering::SeqCst) > 0 { return Err(HostError::new("injected delete failure")); }
        let mut files = self
            .files
            .lock()
            .map_err(|error| HostError::new(error.to_string()))?;
        files.remove(path);
        Ok(())
    }

    fn exists(&self, path: &str) -> operit_host_api::HostResult<bool> {
        let files = self
            .files
            .lock()
            .map_err(|error| HostError::new(error.to_string()))?;
        Ok(files.contains_key(path))
    }

    fn list(&self, prefix: &str) -> operit_host_api::HostResult<Vec<RuntimeStorageEntry>> {
        let files = self
            .files
            .lock()
            .map_err(|error| HostError::new(error.to_string()))?;
        Ok(files
            .iter()
            .filter(|(path, _)| path.starts_with(prefix))
            .map(|(path, content)| RuntimeStorageEntry {
                path: path.clone(),
                isDirectory: false,
                size: content.len() as i64,
            })
            .collect())
    }
}

/// Endpoint reads and recovery stay projection-only; a later Core explicitly loads its journal.
#[tokio::test]
async fn endpoint_control_reads_do_not_open_sql_and_core_can_load_afterwards() {
    use crate::NetworkControlStore::NetworkControlStore;
    use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
    let host = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(host.clone()).initialize().await.unwrap();
    let endpoint = NetworkControlStore::newNodeLocal(host.clone()).unwrap();
    let expected = endpoint.initializeCurrentSpace().await.unwrap();
    assert!(expected.initialized);
    assert_eq!(endpoint.currentState().unwrap(), expected);
    endpoint.currentSpaceOperations().unwrap();
    let journal = SyncOperationStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
    journal.reloadNetworkControlState().unwrap();
    assert_eq!(endpoint.currentState().unwrap(), expected);
    assert_eq!(host.journalOpenCount.load(Ordering::SeqCst), 0);
    let core = NetworkControlStore::new(host.clone()).unwrap();
    assert_eq!(core.currentState().unwrap(), expected);
    assert!(host.journalOpenCount.load(Ordering::SeqCst) > 0);
    core.admitMember("other-node".into()).await.unwrap();
    assert!(core.currentState().unwrap().memberNodeIds.contains("other-node"));
}

/// Endpoint authority can enter a Core journal, and identities survive a
/// projection reset/Space exit and reopening the endpoint store.
#[tokio::test]
async fn endpoint_control_operations_import_into_core_and_do_not_reuse_sequences() {
    use crate::NetworkControlStore::NetworkControlStore;
    use crate::CoreSpaceStore::CoreSpaceStore;
    use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
    let host = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(host.clone()).initialize().await.unwrap();
    let endpoint = NetworkControlStore::newNodeLocal(host.clone()).unwrap();
    endpoint.initializeCurrentSpace().await.unwrap();
    let mut operations = endpoint.currentSpaceOperations().unwrap();
    operations.push(endpoint.admitMember("other-node".into()).await.unwrap());
    let prior_sequence = operations.last().unwrap().sequence;
    CoreSpaceStore::newNodeLocal(host.clone()).leave().await.unwrap();
    endpoint.resetLocalProjection().await.unwrap();
    drop(endpoint);
    let reopened = NetworkControlStore::newNodeLocal(host.clone()).unwrap();
    reopened.initializeCurrentSpace().await.unwrap();
    let next = reopened.currentSpaceOperations().unwrap().pop().unwrap();
    assert!(next.sequence > prior_sequence);
    operations.push(next);
    assert_eq!(host.journalOpenCount.load(Ordering::SeqCst), 0);
    let core_host = Arc::new(MemoryStorageHost::default());
    let journal = SyncOperationStore::new(core_host, RUNTIME_SYNC_DIR_PATH);
    for operation in &operations {
        assert_eq!(operation.opId, format!("{}:{}", operation.originDeviceId, operation.sequence));
        journal.appendUnobservedOperations(std::slice::from_ref(operation)).await.unwrap();
    }
    assert_eq!(journal.operationsSince(&SyncClock::empty(), &[], 100).await.unwrap().len(), operations.len());
}

/// Builds one sync operation fixture with explicit compaction semantics.
fn operation(
    sequence: i64,
    entityType: &str,
    entityId: &str,
    operationName: &str,
    semantics: SyncOperationSemantics,
    payload: Value,
) -> SyncOperation {
    SyncOperation {
        opId: format!("device-a:{sequence}"),
        originDeviceId: "device-a".to_string(),
        sequence,
        domain: "chat".to_string(),
        entityType: entityType.to_string(),
        entityId: entityId.to_string(),
        operation: operationName.to_string(),
        semantics,
        payload,
        createdAt: sequence,
        schemaVersion: 1,
    }
}

/// A mixed source page loads only selected originals and retains causal author order.
#[tokio::test]
async fn planned_export_reads_only_the_global_page() {
    let reads = Arc::new(AtomicUsize::new(0));
    let mut first = operation(1,"transaction","one","commit",SyncOperationSemantics::Transaction,json!(1));
    first.createdAt = 100;
    let mut second = operation(2,"transaction","two","commit",SyncOperationSemantics::Transaction,json!(2));
    second.createdAt = 1;
    let mut other = first.clone();
    other.opId = "device-b:1".into();
    other.originDeviceId = "device-b".into();
    other.createdAt = 50;
    let planned = [second.clone(), first.clone(), other.clone()].into_iter().map(|operation| {
        let reads = reads.clone();
        PlannedSyncOperation { sqlInitialization: false, id: operation.opId.clone(), revision: crate::Transaction::Revision::fromOperation(&operation),
            read: Box::new(move |_| Box::pin(async move {
                reads.fetch_add(1, Ordering::SeqCst);
                Ok(Some(operation))
            })) }
    }).collect();
    let (page,errors) = readPlannedSyncOperations(planned,2,usize::MAX, async |op| Ok(op)).await.unwrap();
    assert!(errors.is_empty());
    assert_eq!(page,vec![other,first]);
    assert_eq!(reads.load(Ordering::SeqCst),2);
}

/// Duplicate candidates retain immutable identity validation and an oversized first record advances.
#[tokio::test]
async fn planned_export_preserves_identity_checks_and_byte_progress() {
    let original = operation(1,"transaction","one","commit",SyncOperationSemantics::Transaction,json!("large"));
    let next = operation(2,"transaction","two","commit",SyncOperationSemantics::Transaction,json!(2));
    let (page, errors) = readPlannedSyncOperations(vec![PlannedSyncOperation::ready(original.clone()),
        PlannedSyncOperation::ready(original.clone()),PlannedSyncOperation::ready(next)],10,1, async |op| Ok(op)).await.unwrap();
    assert!(errors.is_empty());
    assert_eq!(page,vec![original.clone()]);
    let mut conflicting = original.clone();
    conflicting.payload = json!("tampered");
    assert!(readPlannedSyncOperations(vec![PlannedSyncOperation::ready(original),
        PlannedSyncOperation::ready(conflicting)],10,usize::MAX, async |op| Ok(op)).await.unwrap_err().contains("Conflicting immutable"));
}

/// Byte limits apply to the prepared wire representation while originals are checked first.
#[tokio::test]
async fn planned_export_bounds_prepared_operations() {
    let originals = (1..=3).map(|sequence| operation(sequence,"transaction","one","commit",
        SyncOperationSemantics::Transaction,json!("x".repeat(128 * 1024)))).collect::<Vec<_>>();
    let prepared = async |mut operation: SyncOperation| {
        operation.payload = json!({"reference":"blob"});
        Ok(operation)
    };
    let (page, errors) = readPlannedSyncOperations(originals.into_iter().map(PlannedSyncOperation::ready).collect(),
        3, 4096, prepared).await.unwrap();
    assert!(errors.is_empty());
    assert_eq!(page.len(), 3);
    assert!(page.iter().all(|operation| operation.payload == json!({"reference":"blob"})));
}

/// Builds one replaceable entity-state fixture from a specific origin.
fn operationFromOrigin(
    originDeviceId: &str,
    sequence: i64,
    entityType: &str,
    entityId: &str,
    operationName: &str,
    payload: Value,
) -> SyncOperation {
    SyncOperation {
        opId: format!("{originDeviceId}:{sequence}"),
        originDeviceId: originDeviceId.to_string(),
        sequence,
        domain: "chat".to_string(),
        entityType: entityType.to_string(),
        entityId: entityId.to_string(),
        operation: operationName.to_string(),
        semantics: SyncOperationSemantics::EntityState,
        payload,
        createdAt: sequence,
        schemaVersion: 1,
    }
}

fn sequences(operations: &[SyncOperation]) -> Vec<i64> {
    operations
        .iter()
        .map(|operation| operation.sequence)
        .collect()
}

/// Policy reads must leave unrelated durable preference outboxes untouched.
#[tokio::test]
async fn domain_filtered_reads_do_not_publish_unrelated_preference_outboxes() {
    use crate::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore};
    use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;

    for budgeted in [false, true] {
        for exportDomains in [vec!["preferences".to_string()], Vec::new()] {
            let storage = Arc::new(MemoryStorageHost::default());
            let store = SyncOperationStore::new(storage.clone(), RUNTIME_SYNC_DIR_PATH);
            let path = "runtime/config/domain-read.preferences.json";
            let preferences = PreferencesDataStore::newEncryptedWithStorage(storage.clone(), path);
            preferences.edit(|values| values.set(&stringPreferencesKey("enabled"), true)).await.unwrap();
            let mut policy = operationFromOrigin("peer", 1, "command", "policy", "apply", json!({}));
            policy.domain = "network_control".into();
            store.appendOperation(&policy).await.unwrap();
            let domains = vec!["network_control".to_string()];
            let before = storage.readBytes(path).unwrap();
            let read = async |domains: &[String]| {
                if budgeted {
                    store.operationsSinceWithBudget(&SyncClock::empty(), domains, usize::MAX, usize::MAX, |_| true).await
                } else {
                    store.operationsSince(&SyncClock::empty(), domains, usize::MAX).await
                }.unwrap()
            };
            assert_eq!(read(&domains).await, vec![policy.clone()]);
            assert!(storage.readBytes(path).unwrap() == before,
                "policy queries must not drain or rewrite an unrelated encrypted outbox");

            // Exports which request preferences must still publish the pending edit.
            let exported = read(&exportDomains).await;
            assert!(exported.iter().any(|operation| operation.domain == "preferences"));
            assert_eq!(storage.readBytes(path).unwrap(), before);
            assert_eq!(read(&domains).await, vec![policy.clone()]);
            let reads = storage.readCount.load(Ordering::SeqCst);
            for _ in 0..5 { assert_eq!(read(&domains).await, vec![policy.clone()]); }
            // SQL planning does not reread business files or the retired JSONL carrier.
            assert_eq!(storage.readCount.load(Ordering::SeqCst) - reads,
                0,
                "warm policy queries must not load an unrelated encryption key");
        }
    }
}

/// Ensures domain reads avoid unrelated encrypted payloads and observe every append path.
#[tokio::test]
async fn domain_reads_reuse_logs_and_observe_local_remote_and_unobserved_appends() {
    let storage = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(storage.clone(), "domain-read-test");
    let mut unrelated = operationFromOrigin("peer", 1, "preference", "secret", "upsert", json!({
        "format": ENCRYPTED_SYNC_PAYLOAD_FORMAT,
        "envelope": {"invalid": true}
    }));
    unrelated.domain = "unrelated".into();
    store.appendOperation(&unrelated).await.unwrap();
    let domains = vec!["chat".to_string()];
    assert!(store.operationsSince(&SyncClock::empty(), &domains, usize::MAX).await.unwrap().is_empty());
    let reads = storage.readCount.load(Ordering::SeqCst);
    for _ in 0..20 {
        assert!(store.operationsSince(&SyncClock::empty(), &domains, usize::MAX).await.unwrap().is_empty());
    }
    assert_eq!(storage.readCount.load(Ordering::SeqCst), reads);
    let remote = operationFromOrigin("peer", 2, "message", "remote", "upsert", json!({}));
    store.appendOperation(&remote).await.unwrap();
    let local = store.appendLocalOperation("peer", NewSyncOperation {
        domain: "chat".into(), entityType: "message".into(), entityId: "local".into(),
        operation: "upsert".into(), semantics: SyncOperationSemantics::EntityState, payload: json!({}),
    }).await.unwrap();
    let unobserved = operationFromOrigin("peer", 7, "message", "unobserved", "upsert", json!({}));
    store.appendUnobservedOperation(&unobserved).await.unwrap();
    let shared = SyncOperationStore::new(storage.clone(), "domain-read-test");
    let result = shared.operationsSince(&SyncClock::empty(), &domains, usize::MAX).await.unwrap();
    assert_eq!(result.len(), 3);
    for expected in [&remote, &local, &unobserved] {
        assert!(result.iter().any(|operation| operation == expected));
    }
    let mut clock = SyncClock::empty();
    clock.setSequence("peer", local.sequence);
    assert_eq!(shared.operationsSince(&clock, &domains, usize::MAX).await.unwrap(), vec![unobserved]);
    shared.setExportFloor("peer", 7).await.unwrap();
    assert!(shared.operationsSince(&SyncClock::empty(), &domains, usize::MAX).await.unwrap().is_empty());
}

/// Acknowledging a control operation must not hide business operations that
/// share the same origin and straddle its sequence.
#[tokio::test]
async fn network_control_acknowledgement_preserves_business_sequences() {
    use crate::NetworkControlStore::NETWORK_CONTROL_SYNC_DOMAIN;
    let storage = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(storage, "control-clock-test");
    let domains = vec![
        "chat".to_string(),
        NETWORK_CONTROL_SYNC_DOMAIN.to_string(),
    ];
    let earlier = operationFromOrigin("peer", 5, "message", "earlier", "upsert", json!({}));
    let mut control = operationFromOrigin("peer", 6, "command", "policy", "apply", json!({}));
    control.domain = NETWORK_CONTROL_SYNC_DOMAIN.to_string();
    let later = operationFromOrigin("peer", 7, "message", "later", "upsert", json!({}));
    for operation in [&earlier, &control, &later] {
        store.appendUnobservedOperation(operation).await.unwrap();
    }
    store.observeNetworkControlOperations(std::slice::from_ref(&control)).await.unwrap();
    // The acknowledged control page no longer exports, while both business
    // operations on either side of its sequence still do.
    let clock = store.localClock().await.unwrap();
    let pending = store
        .operationsSince(&clock, &domains, usize::MAX).await
        .unwrap();
    assert_eq!(sequences(&pending), vec![5, 7]);
    store.observeOperations([&earlier]).await.unwrap();
    let clock = store.localClock().await.unwrap();
    let pending = store
        .operationsSince(&clock, &domains, usize::MAX).await
        .unwrap();
    assert_eq!(pending, vec![later.clone()]);
    // Replaying the same control page stays idempotent.
    store.observeNetworkControlOperations(std::slice::from_ref(&control)).await.unwrap();
    let clock = store.localClock().await.unwrap();
    assert_eq!(
        store
            .operationsSince(&clock, &domains, usize::MAX).await
            .unwrap(),
        vec![later]
    );
    // The acknowledgement is restricted to the control domain.
    assert!(store.observeNetworkControlOperations(std::slice::from_ref(&earlier)).await.is_err());
}

/// Verifies cached policy reads immediately apply revocation and match a fresh replay.
#[tokio::test]
async fn policy_cache_observes_remote_revocation_and_matches_fresh_replay() {
    use crate::NetworkControlStore::{NetworkControlIdentityAssignment, NetworkControlStore};
    let storage = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(storage.clone()).initialize().await.unwrap();
    let reader = NetworkControlStore::new(storage.clone()).unwrap();
    reader.bootstrapCurrentSpace().await.unwrap();
    let writer = NetworkControlStore::new(storage.clone()).unwrap();
    writer.admitMember("peer".into()).await.unwrap();
    writer.setIdentity(NetworkControlIdentityAssignment {
        nodeId: "peer".into(), roleId: "user".into(),
    }).await.unwrap();
    assert!(reader.nodeHasCapability("peer", "runtime.execute", None).unwrap());
    assert!(!reader.nodeIsDisconnected("peer").unwrap());
    writer.clearIdentity("peer".into()).await.unwrap();
    // Clearing resets to the default user identity: a member never becomes
    // identity-less, so basic capabilities survive the reset.
    assert_eq!(
        reader
            .currentState()
            .unwrap()
            .deviceIdentityIds
            .get("peer")
            .map(String::as_str),
        Some("user")
    );
    assert!(reader.nodeHasCapability("peer", "runtime.execute", None).unwrap());
    writer.disconnectNode("peer".into()).await.unwrap();
    assert!(reader.nodeIsDisconnected("peer").unwrap());
    assert_eq!(reader.currentState().unwrap(), writer.currentState().unwrap());
    let fresh = NetworkControlStore::new(storage).unwrap();
    assert_eq!(reader.currentState().unwrap(), fresh.currentState().unwrap());
}

/// Verifies clearing a restricted identity resets it to the default user
/// role, restoring basic capabilities instead of leaving the member
/// identity-less.
#[tokio::test]
async fn clearing_identity_resets_to_default_user() {
    use crate::NetworkControlStore::{NetworkControlIdentityAssignment, NetworkControlStore};
    let storage = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(storage.clone()).initialize().await.unwrap();
    let store = NetworkControlStore::new(storage.clone()).unwrap();
    store.bootstrapCurrentSpace().await.unwrap();
    store.admitMember("peer".into()).await.unwrap();
    // The relay role has no runtime.execute, so the reset below is observable.
    store.setIdentity(NetworkControlIdentityAssignment {
        nodeId: "peer".into(), roleId: "relay".into(),
    }).await.unwrap();
    assert!(!store.nodeHasCapability("peer", "runtime.execute", None).unwrap());
    store.clearIdentity("peer".into()).await.unwrap();
    let state = store.currentState().unwrap();
    assert_eq!(
        state.deviceIdentityIds.get("peer").map(String::as_str),
        Some("user")
    );
    assert!(state.memberNodeIds.contains("peer"));
    assert!(store.nodeHasCapability("peer", "runtime.execute", None).unwrap());
    // Replaying the same log into a fresh instance converges identically.
    let replay = NetworkControlStore::new(storage).unwrap();
    assert_eq!(replay.currentState().unwrap(), state);
}

/// One generic admission persists mixed identities and remains stable across review retries and replay.
#[tokio::test]
async fn space_admission_preserves_identity_map_through_retry_and_replay() {
    use crate::NetworkControlStore::{NetworkControlCommand, NetworkControlCommandRecord, NetworkControlRole, NetworkControlStore};
    for constrained in [false, true] {
    let storage = Arc::new(MemoryStorageHost { releasePreferencesCache: constrained, ..Default::default() });
    CoreNodeIdentityStore::new(storage.clone()).initialize().await.unwrap();
    let store = if constrained { NetworkControlStore::newNodeLocal(storage.clone()).unwrap() }
        else { NetworkControlStore::new(storage.clone()).unwrap() };
    let bootstrap = store.bootstrapCurrentSpace().await.unwrap();
    let admin = bootstrap.memberNodeIds.iter().next().unwrap().clone();
    store.defineRole(NetworkControlRole {
        roleId: "display".into(), displayName: "Display".into(),
        capabilities: BTreeSet::from(["network.devices.view".into()]),
    }).await.unwrap();
    let identities = BTreeMap::from([
        ("phone".into(), "user".into()),
        ("esp".into(), "edge".into()),
        ("bridge".into(), "relay".into()),
        ("screen".into(), "display".into()),
        // Overlap with the destination must preserve its existing administrator.
        (admin.clone(), "user".into()),
    ]);
    let operation = store.admitSpaceForReview("source-space".into(), identities.clone(), "mixed").await.unwrap();
    let record: NetworkControlCommandRecord = serde_json::from_value(operation.payload.clone()).unwrap();
    assert_eq!(record.command, NetworkControlCommand::AdmitSpace {
        sourceSpaceId: "source-space".into(), identities: identities.clone(),
    });
    let encoded = &operation.payload["command"]["admit_space"];
    assert_eq!(encoded["identities"], serde_json::to_value(&identities).unwrap());
    assert!(encoded.get("nodeIds").is_none());
    assert!(encoded.get("edgeNodeIds").is_none());
    let operations = store.currentSpaceOperations().unwrap();
    assert_eq!(store.admitSpaceForReview("source-space".into(), identities.clone(), "mixed").await.unwrap(), operation);
    let mut changed = identities.clone();
    changed.insert("esp".into(), "relay".into());
    assert!(store.admitSpaceForReview("source-space".into(), changed, "mixed").await.is_err());
    assert_eq!(store.currentSpaceOperations().unwrap(), operations);
    let state = store.currentState().unwrap();
    for (node, identity) in &identities {
        assert!(state.memberNodeIds.contains(node));
        assert_eq!(state.deviceIdentityIds[node], if node == &admin { "admin" } else { identity });
    }
    assert_eq!(store.validateSpacePolicy(&state.spaceId, &operations).unwrap(), state);
    store.validateSpaceAdmission(&state.spaceId, "source-space", &identities.keys().cloned().collect(), &operations).unwrap();
    let reopened = if constrained { NetworkControlStore::newNodeLocal(storage).unwrap() }
        else { NetworkControlStore::new(storage).unwrap() };
    assert_eq!(reopened.currentState().unwrap(), state);
    }
}

/// Upgrade an existing join-only reviewer's log, then persist a new admission and reopen both.
#[tokio::test]
async fn legacy_space_admission_survives_upgrade_without_rewriting_history() {
    for constrained in [false, true] {
    use crate::NetworkControlStore::{NetworkControlCommandRecord, NetworkControlIdentityAssignment, NetworkControlRole, NetworkControlStore};
    let storage = Arc::new(MemoryStorageHost { releasePreferencesCache: constrained, ..Default::default() });
    CoreNodeIdentityStore::new(storage.clone()).initialize().await.unwrap();
    let store = NetworkControlStore::new(storage.clone()).unwrap();
    let space = store.bootstrapCurrentSpace().await.unwrap();
    store.admitMember("zz-reviewer".into()).await.unwrap();
    store.defineRole(NetworkControlRole {
        roleId: "reviewer".into(), displayName: "Reviewer".into(),
        capabilities: BTreeSet::from(["network.members.join".into(), "network.approval".into()]),
    }).await.unwrap();
    let mut legacy = store.setIdentity(NetworkControlIdentityAssignment {
        nodeId: "zz-reviewer".into(), roleId: "reviewer".into(),
    }).await.unwrap();
    legacy.opId = "zz-reviewer:1".into();
    legacy.originDeviceId = "zz-reviewer".into();
    legacy.sequence = 1;
    legacy.entityId = "old-admission".into();
    legacy.payload = json!({
        "commandId": legacy.entityId, "spaceId": space.spaceId, "issuerNodeId": "zz-reviewer",
        "command": {"admit_space": {"sourceSpaceId": "old-space", "nodeIds": ["old-phone"]}},
    });
    // Exercise the peer projection boundary with the reviewer's original join-only authority.
    store.projectPeerControlOperations("zz-reviewer", &[legacy.clone()]).await.unwrap();
    drop(store);
    // Persist the exact pre-upgrade wire record, including its immutable operation ID and payload.
    let journal = SyncOperationStore::new(storage.clone(), operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH);
    journal.appendUnobservedOperation(&legacy).await.unwrap();
    let upgraded = NetworkControlStore::new(storage.clone()).unwrap();
    assert_eq!(upgraded.currentState().unwrap().deviceIdentityIds["old-phone"], "user");
    let operations = upgraded.currentSpaceOperations().unwrap();
    upgraded.validateSpaceAdmission(&space.spaceId, "old-space", &BTreeSet::from(["old-phone".into()]), &operations).unwrap();
    // The same reviewer must not bypass the new identity-assignment checks by using the new format.
    let mut unauthorized = legacy.clone();
    unauthorized.opId = "zz-reviewer:2".into();
    unauthorized.sequence = 2;
    unauthorized.entityId = "new-unauthorized".into();
    unauthorized.payload["commandId"] = json!(unauthorized.entityId);
    unauthorized.payload["command"]["admit_space"] = json!({
        "sourceSpaceId": "new-space", "identities": {"unauthorized-phone": "user"},
    });
    let mut policy = operations.clone();
    policy.push(unauthorized);
    assert!(!upgraded.validateSpacePolicy(&space.spaceId, &policy).unwrap().memberNodeIds.contains("unauthorized-phone"));
    let new = upgraded.admitSpace("new-space".into(), BTreeMap::from([("new-esp".into(), "edge".into())])).await.unwrap();
    assert!(new.payload["command"]["admit_space"].get("nodeIds").is_none());
    let state = upgraded.currentState().unwrap();
    assert_eq!(state.deviceIdentityIds["new-esp"], "edge");
    drop(upgraded);
    let reopened = NetworkControlStore::new(storage).unwrap();
    assert_eq!(reopened.currentState().unwrap(), state);
    let operations = reopened.currentSpaceOperations().unwrap();
    assert_eq!(operations.iter().find(|op| op.opId == legacy.opId), Some(&legacy));
    // Mixed or malformed formats must not activate the legacy authorization path.
    for malformed in [
        json!({"sourceSpaceId":"old-space", "nodeIds":["old-phone"], "identities":{"old-phone":"admin"}}),
        json!({"sourceSpaceId":"old-space", "nodeIds":{"old-phone":"admin"}}),
        json!({"sourceSpaceId":"old-space", "identities":["old-phone"]}),
    ] {
        let mut record = legacy.payload.clone();
        record["command"]["admit_space"] = malformed;
        assert!(serde_json::from_value::<NetworkControlCommandRecord>(record).is_err());
    }
    }
}

/// Invalid assignments must not persist an operation or partially admit a valid prefix.
#[tokio::test]
async fn space_admission_rejects_invalid_identity_maps_without_writes() {
    use crate::NetworkControlStore::NetworkControlStore;
    let storage = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(storage.clone()).initialize().await.unwrap();
    let store = NetworkControlStore::new(storage.clone()).unwrap();
    store.bootstrapCurrentSpace().await.unwrap();
    let before = store.currentState().unwrap();
    let operations = store.currentSpaceOperations().unwrap();
    let writes = storage.writeCount();
    for identity in ["unknown", ""] {
        assert!(store.admitSpace("source-space".into(), BTreeMap::from([
            ("a-valid".into(), "edge".into()), ("z-invalid".into(), identity.into()),
        ])).await.is_err());
    }
    assert!(store.admitSpace("source-space".into(), BTreeMap::new()).await.is_err());
    assert!(store.admitSpace("source-space".into(), BTreeMap::from([
        ("".into(), "edge".into()),
    ])).await.is_err());
    assert_eq!(store.currentState().unwrap(), before);
    assert_eq!(store.currentSpaceOperations().unwrap(), operations);
    assert_eq!(storage.writeCount(), writes);
}

/// A reviewer cannot use the admission map to grant capabilities it does not hold.
#[tokio::test]
async fn space_admission_requires_identity_assignment_authority() {
    use crate::NetworkControlStore::{NetworkControlIdentityAssignment, NetworkControlRole, NetworkControlStore};
    let storage = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(storage.clone()).initialize().await.unwrap();
    let store = NetworkControlStore::new(storage.clone()).unwrap();
    let bootstrap = store.bootstrapCurrentSpace().await.unwrap();
    let local = bootstrap.memberNodeIds.iter().next().unwrap().clone();
    store.admitMember("backup-admin".into()).await.unwrap();
    store.setIdentity(NetworkControlIdentityAssignment { nodeId: "backup-admin".into(), roleId: "admin".into() }).await.unwrap();
    store.defineRole(NetworkControlRole {
        roleId: "reviewer".into(), displayName: "Reviewer".into(),
        capabilities: BTreeSet::from([
            "network.members.join".into(), "network.identity.assign".into(),
            "network.devices.view".into(), "network.approval".into(),
        ]),
    }).await.unwrap();
    store.setIdentity(NetworkControlIdentityAssignment { nodeId: local, roleId: "reviewer".into() }).await.unwrap();
    let before = store.currentState().unwrap();
    let operations = store.currentSpaceOperations().unwrap();
    let writes = storage.writeCount();
    assert!(store.admitSpace("source-space".into(), BTreeMap::from([
        ("new-admin".into(), "admin".into()),
    ])).await.unwrap_err().contains("lacks capability"));
    assert_eq!(store.currentState().unwrap(), before);
    assert_eq!(store.currentSpaceOperations().unwrap(), operations);
    assert_eq!(storage.writeCount(), writes);
}

/// Built-in identities describe node capabilities; removed roles cannot be assigned.
#[tokio::test]
async fn builtin_identities_expose_only_current_node_capabilities() {
    use crate::NetworkControlStore::{NetworkControlIdentityAssignment, NetworkControlStore};
    let host = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(host.clone()).initialize().await.unwrap();
    let store = NetworkControlStore::new(host).unwrap();
    store.bootstrapCurrentSpace().await.unwrap();
    store.admitMember("peer".into()).await.unwrap();
    let state = store.currentState().unwrap();
    assert_eq!(state.roles.keys().map(String::as_str).collect::<Vec<_>>(),
        vec!["admin", "edge", "relay", "user"]);
    for (identity, relay, execute, storage) in [("relay", true, false, true), ("edge", false, true, false), ("user", true, true, true)] {
        store.setIdentity(NetworkControlIdentityAssignment { nodeId: "peer".into(), roleId: identity.into() }).await.unwrap();
        assert!(store.nodeHasCapability("peer", "network.devices.view", None).unwrap());
        assert_eq!(store.nodeHasCapability("peer", "network.relay", None).unwrap(), relay);
        assert_eq!(store.nodeHasCapability("peer", "runtime.execute", None).unwrap(), execute);
        assert_eq!(store.nodeHasCapability("peer", "storage.provide", None).unwrap(), storage);
        assert!(!store.nodeHasCapability("peer", "network.audit.read", None).unwrap());
    }
    for identity in ["auditor", "runner", "storage"] {
        assert!(store.setIdentity(NetworkControlIdentityAssignment { nodeId: "peer".into(), roleId: identity.into() }).await.is_err());
    }
}

/// Measures warm policy queries without rereading or decoding unrelated chat history.
#[tokio::test]
async fn repeated_domain_queries_do_not_rescan_large_history() {
    let storage = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(storage.clone(), "large-history");
    let history = (1..=5000)
        .map(|sequence| {
            operationFromOrigin(
                "peer",
                sequence,
                "message",
                &sequence.to_string(),
                "upsert",
                json!({"content": "x".repeat(512)}),
            )
        })
        .collect::<Vec<_>>();
    store.appendOperations(&history).await.unwrap();
    let mut policy = operationFromOrigin("peer", 5001, "command", "policy", "apply", json!({}));
    policy.domain = "network_control".into();
    store.appendOperation(&policy).await.unwrap();
    let domains = vec!["network_control".to_string()];
    assert_eq!(store.operationsSince(&SyncClock::empty(), &domains, usize::MAX).await.unwrap(), vec![policy.clone()]);
    let reads = storage.readCount.load(Ordering::SeqCst);
    let bytes = storage.rangeBytes.load(Ordering::SeqCst);
    for _ in 0..100 {
        assert_eq!(store.operationsSince(&SyncClock::empty(), &domains, usize::MAX).await.unwrap(), vec![policy.clone()]);
    }
    assert_eq!(storage.readCount.load(Ordering::SeqCst), reads);
    assert_eq!(storage.rangeBytes.load(Ordering::SeqCst), bytes);

}

/// Paging reads each retained payload once instead of rescanning the remaining business history.
#[tokio::test]
async fn filtered_pages_read_payload_bytes_linearly() {
    for (domain, semantics, encrypted) in [
        ("preferences", SyncOperationSemantics::EntityState, false),
        ("preferences", SyncOperationSemantics::EntityState, true),
        ("chat", SyncOperationSemantics::EntityState, false),
        ("plugin_storage", SyncOperationSemantics::Transaction, false),
    ] {
        let host = Arc::new(MemoryStorageHost::default());
        let store = SyncOperationStore::new(host.clone(), "linear-export");
        let operations = (1..=512).map(|sequence| {
            let mut entry = operation(sequence, "entry", &format!("entry-{sequence}"), "set",
                semantics, json!({"storagePath":"runtime/data/probe.json","content":"x".repeat(4096),"encrypted":encrypted}));
            entry.domain = domain.into();
            if encrypted {
                entry.payload["contractVersion"] = json!(1);
                entry.payload["logicalTime"] = json!(sequence);
                entry.createdAt = 10_000 - sequence;
            }
            entry
        }).collect::<Vec<_>>();
        store.appendOperations(&operations).await.unwrap();
        drop(store);
        let store = SyncOperationStore::new(host.clone(), "linear-export");
        store.receipt().await.unwrap();
        let bytes = host.rangeBytes.load(Ordering::SeqCst);
        let mut receipt = SyncReceipt::default();
        for (index, expected) in operations.chunks(16).enumerate() {
            let mut inventory = BTreeSet::new();
            let page = store.operationsSinceWithInventory(&receipt, &[domain.into()], 16, usize::MAX,
                (index == 0).then_some(&mut inventory), Some(&|entry| entry.payload["content"].is_string())).await.unwrap();
            if index == 0 { assert_eq!(inventory.len(), operations.len()); }
            assert_eq!(page, expected);
            for entry in page { receipt.observe(&entry.originDeviceId, entry.sequence); }
        }
        let readBytes = host.rangeBytes.load(Ordering::SeqCst) - bytes;
        let journalBytes = host.files.lock().unwrap().iter().filter(|(path, _)| path.ends_with(".jsonl"))
            .map(|(_, bytes)| bytes.len()).sum::<usize>();
        // The first inventory scans once; encrypted headers resolve once after reopening.
        let allowance = if encrypted { 3 } else { 2 };
        assert!(readBytes <= journalBytes * allowance,
            "{domain} encrypted={encrypted}: read {readBytes} bytes for a {journalBytes}-byte journal");
        eprintln!("{domain} encrypted={encrypted}: payload reads={readBytes} journal={journalBytes}");
    }
}

/// Resolves filtered revisions only for entities reached by the current page.
#[tokio::test]
async fn filtered_compaction_does_not_open_later_entities() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host.clone(), "lazy-compaction");
    let operations = (1..=192).map(|sequence| operation(sequence, "message",
        &format!("message-{}", (sequence - 1) / 3), "upsert", SyncOperationSemantics::EntityState,
        json!({"export":sequence % 3 != 0,"content":"x".repeat(4096)}))).collect::<Vec<_>>();
    store.appendOperations(&operations).await.unwrap();
    let bytes = host.rangeBytes.load(Ordering::SeqCst);
    let page = store.operationsSinceWithBudget(&SyncClock::empty(), &[], 8, usize::MAX,
        |entry| entry.payload["export"] == true).await.unwrap();
    assert_eq!(sequences(&page), vec![2, 5, 8, 11, 14, 17, 20, 23]);
    let readBytes = host.rangeBytes.load(Ordering::SeqCst) - bytes;
    assert!(readBytes < 32 * 5000, "small page opened later entity payloads: {readBytes} bytes");
    let mut inventory = BTreeSet::new();
    assert_eq!(store.operationsSinceWithInventory(&SyncClock::empty(), &[], 8, usize::MAX,
        Some(&mut inventory), Some(&|entry| entry.payload["export"] == true)).await.unwrap(), page);
    assert_eq!(inventory.len(), 64);
}

/// Verifies a synchronization clock includes every required origin sequence.
#[test]
fn sync_clock_requires_every_origin_sequence() {
    let mut current = SyncClock::empty();
    current.setSequence("node-a", 8);
    current.setSequence("node-b", 3);

    let mut included = SyncClock::empty();
    included.setSequence("node-a", 8);
    included.setSequence("node-b", 2);
    assert!(current.includes(&included));

    let mut missing = included.clone();
    missing.setSequence("node-c", 1);
    assert!(!current.includes(&missing));

    let mut ahead = included;
    ahead.setSequence("node-b", 4);
    assert!(!current.includes(&ahead));
}

#[test]
fn compact_keeps_latest_upsert_for_each_entity() {
    let compacted = compactSyncOperations(vec![
        operation(
            1,
            "message",
            "chat-1:1",
            "upsert",
            SyncOperationSemantics::EntityState,
            json!({"content": "a"}),
        ),
        operation(
            2,
            "message",
            "chat-1:1",
            "upsert",
            SyncOperationSemantics::EntityState,
            json!({"content": "ab"}),
        ),
        operation(
            3,
            "message",
            "chat-1:2",
            "upsert",
            SyncOperationSemantics::EntityState,
            json!({"content": "other"}),
        ),
        operation(
            4,
            "chat",
            "chat-1",
            "upsert",
            SyncOperationSemantics::EntityState,
            json!({"title": "New Chat"}),
        ),
    ]);

    assert_eq!(sequences(&compacted), vec![2, 3, 4]);
    assert_eq!(compacted[0].payload["content"], "ab");
}

#[test]
fn compact_keeps_delete_transactions_between_upserts() {
    let compacted = compactSyncOperations(vec![
        operation(
            1,
            "message",
            "chat-1:1",
            "upsert",
            SyncOperationSemantics::EntityState,
            json!({"content": "old"}),
        ),
        operation(
            2,
            "message",
            "chat-1:1",
            "delete",
            SyncOperationSemantics::Transaction,
            json!({"deleted": true}),
        ),
        operation(
            3,
            "message",
            "chat-1:1",
            "upsert",
            SyncOperationSemantics::EntityState,
            json!({"content": "new"}),
        ),
    ]);

    assert_eq!(sequences(&compacted), vec![2, 3]);
    assert_eq!(compacted[0].operation, "delete");
    assert_eq!(compacted[1].payload["content"], "new");
}

#[tokio::test]
async fn append_and_export_compact_repeated_stream_snapshots() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host.clone(), "sync-test");
    let operations = vec![
        operation(
            1,
            "message",
            "chat-1:1",
            "upsert",
            SyncOperationSemantics::EntityState,
            json!({"content": "h"}),
        ),
        operation(
            2,
            "message",
            "chat-1:1",
            "upsert",
            SyncOperationSemantics::EntityState,
            json!({"content": "he"}),
        ),
        operation(
            3,
            "message",
            "chat-1:1",
            "upsert",
            SyncOperationSemantics::EntityState,
            json!({"content": "hello"}),
        ),
    ];
    store.appendOperations(&operations).await.unwrap();
    let mut sql = host.openTransactionDatabase("sync-test/transactions.sqlite").unwrap();
    assert_eq!(sql.query("SELECT COUNT(*) FROM originals",vec![]).unwrap()[0].valueAt(0).unwrap().asI64().unwrap(),3);

    let operations = store
        .operationsSince(&SyncClock::empty(), &["chat".to_string()], 100).await
        .unwrap();

    assert_eq!(operations.len(), 1);
    assert_eq!(operations[0].sequence, 3);
    assert_eq!(operations[0].payload["content"], "hello");
}

#[tokio::test]
async fn stress_compacts_many_stream_snapshots_to_one_exported_upsert() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host, "sync-stress");

    for sequence in 1..=2_000 {
        store
            .appendOperation(&operation(
                sequence,
                "message",
                "chat-1:1",
                "upsert",
                SyncOperationSemantics::EntityState,
                json!({"content": format!("token-{sequence}")}),
            )).await
            .unwrap();
    }

    let operations = store
        .operationsSince(&SyncClock::empty(), &["chat".to_string()], 100).await
        .unwrap();

    assert_eq!(operations.len(), 1);
    assert_eq!(operations[0].sequence, 2_000);
    assert_eq!(operations[0].payload["content"], "token-2000");
}

#[test]
fn stress_compacts_many_entities_without_cross_entity_loss() {
    let mut operations = Vec::new();
    let mut sequence = 1;
    for deviceIndex in 0..4 {
        let deviceId = format!("device-{deviceIndex}");
        for round in 0..80 {
            for entityIndex in 0..30 {
                let entityId = format!("chat-{deviceIndex}:{entityIndex}");
                operations.push(operationFromOrigin(
                    &deviceId,
                    sequence,
                    "message",
                    &entityId,
                    "upsert",
                    json!({"round": round, "entity": entityId}),
                ));
                sequence += 1;
            }
        }
        operations.push(operationFromOrigin(
            &deviceId,
            sequence,
            "message",
            &format!("chat-{deviceIndex}:deleted"),
            "delete",
            json!({"deleted": true}),
        ));
        sequence += 1;
    }

    let compacted = compactSyncOperations(operations);
    let expectedUpserts = 4 * 30;
    let expectedDeletes = 4;

    assert_eq!(compacted.len(), expectedUpserts + expectedDeletes);
    assert_eq!(
        compacted
            .iter()
            .filter(|operation| operation.operation == "delete")
            .count(),
        expectedDeletes
    );
    assert!(compacted
        .iter()
        .filter(|operation| operation.operation == "upsert")
        .all(|operation| operation.payload["round"] == 79));
}

/// Verifies an entity-state tombstone replaces older state for the same entity.
#[test]
fn compact_keeps_only_latest_replaceable_entity_state() {
    let compacted = compactSyncOperations(vec![
        operation(
            1,
            "preference",
            "settings:theme",
            "set",
            SyncOperationSemantics::EntityState,
            json!({"value": "light"}),
        ),
        operation(
            2,
            "preference",
            "settings:theme",
            "delete",
            SyncOperationSemantics::EntityState,
            Value::Null,
        ),
    ]);

    assert_eq!(sequences(&compacted), vec![2]);
    assert_eq!(compacted[0].operation, "delete");
}

/// Verifies entity conflict order remains deterministic across store instances.
#[tokio::test]
async fn entity_conflict_order_is_persisted_and_total() {
    let backend = MemoryStorageHost::default();
    let host = Arc::new(backend.clone());
    let store = SyncOperationStore::new(host.clone(), "sync-order");
    let older = SyncOperation {
        opId: "device-z:8".to_string(),
        originDeviceId: "device-z".to_string(),
        sequence: 8,
        domain: "preferences".to_string(),
        entityType: "settings".to_string(),
        entityId: format!("{CONFIG_PREFERENCES_DIR_PATH}/settings.json"),
        operation: "upsert".to_string(),
        semantics: SyncOperationSemantics::EntityState,
        payload: json!({"value": "older"}),
        createdAt: 100,
        schemaVersion: 1,
    };
    let newer = SyncOperation {
        opId: "device-a:1".to_string(),
        originDeviceId: "device-a".to_string(),
        sequence: 1,
        domain: older.domain.clone(),
        entityType: older.entityType.clone(),
        entityId: older.entityId.clone(),
        operation: "upsert".to_string(),
        semantics: SyncOperationSemantics::EntityState,
        payload: json!({"value": "newer"}),
        createdAt: 101,
        schemaVersion: 1,
    };

    assert!(store.shouldApplyOperation(&newer).await.unwrap());
    store.recordAppliedOperation(&newer).await.unwrap();
    assert!(!store.shouldApplyOperation(&older).await.unwrap());

    let reopened = SyncOperationStore::new(Arc::new(backend), "sync-order");
    assert!(!reopened.shouldApplyOperation(&older).await.unwrap());
    assert!(!reopened.shouldApplyOperation(&newer).await.unwrap());
}

/// Torn tails must not hide retained versions or acknowledge pending work.
#[tokio::test]
async fn entity_version_migration_recovers_after_power_loss() {
    let host = Arc::new(MemoryStorageHost::default());
    let root = "version-upgrade";
    let store = SyncOperationStore::new(host.clone(), root);
    let make = |seq, id: &str| {
        let mut op = operation(seq, "record", id, "upsert", SyncOperationSemantics::EntityState, json!({}));
        op.domain = "usage".into();
        op
    };
    let retained = make(1, "retained");
    let archived = make(2, "archived");
    let pending = make(3, "pending");
    store.appendUnobservedOperation(&archived).await.unwrap();
    store.receiveOperations(std::slice::from_ref(&pending)).await.unwrap();
    drop(store);
    let mut sql = host.openTransactionDatabase("version-upgrade/transactions.sqlite").unwrap();
    sql.executeBatch("DELETE FROM journal_meta WHERE key='entity_versions_imported'; DROP TABLE entity_versions;").unwrap();
    let mut bytes = serde_json::to_vec(&StoredSyncEntityVersion {
        entityKey: syncEntityVersionKey(&retained).unwrap(), order: SyncOperationOrder::fromOperation(&retained),
    }).unwrap();
    bytes.push(b'\n');
    bytes.extend([0; 1780]);
    let path = "version-upgrade/entity_versions.jsonl";
    host.writeBytes(path, &bytes).unwrap();
    let store = SyncOperationStore::new(host.clone(), root);
    assert_eq!(store.shouldApplyOperations(&[retained, archived, pending.clone()]).await.unwrap(), [false, true, true]);
    store.recordAppliedOperation(&pending).await.unwrap();
    drop(store);
    assert_eq!(host.readBytes(path).unwrap(), bytes);
    let reopened = SyncOperationStore::new(host.clone(), root);
    assert!(!reopened.shouldApplyOperation(&pending).await.unwrap());
    assert_eq!(host.readBytes(path).unwrap(), bytes);
}

/// Version migration failures leave independent operations usable and the import retryable.
#[tokio::test]
async fn entity_version_import_is_isolated_and_retryable() {
    let host = Arc::new(MemoryStorageHost::default());
    let old = operation(1, "record", "old", "upsert", SyncOperationSemantics::EntityState, json!({}));
    let bytes = serde_json::to_vec(&StoredSyncEntityVersion {
        entityKey: syncEntityVersionKey(&old).unwrap(), order: SyncOperationOrder::fromOperation(&old),
    }).unwrap();
    host.writeBytes("isolated/entity_versions.jsonl", &bytes).unwrap();
    host.forbidControlHistoryReads.store(true, Ordering::SeqCst);
    let store = SyncOperationStore::new(host.clone(), "isolated");
    assert_eq!(store.pendingOperationCount().await.unwrap(), 0);
    assert!(store.shouldApplyOperation(&old).await.is_err());
    let local = store.appendLocalOperation("local", NewSyncOperation {
        domain: "usage".into(), entityType: "record".into(), entityId: "new".into(),
        operation: "upsert".into(), semantics: SyncOperationSemantics::EntityState, payload: json!({}),
    }).await.unwrap();
    host.forbidControlHistoryReads.store(false, Ordering::SeqCst);
    let mut sql = host.openTransactionDatabase("isolated/transactions.sqlite").unwrap();
    sql.executeBatch("CREATE TRIGGER reject_import BEFORE INSERT ON entity_versions BEGIN SELECT RAISE(ABORT,'failed'); END").unwrap();
    assert!(store.shouldApplyOperation(&old).await.is_err());
    assert!(store.receipt().await.unwrap().containsSequence("local", local.sequence));
    assert_eq!(host.readBytes("isolated/entity_versions.jsonl").unwrap(), bytes);
    sql.executeBatch("DROP TRIGGER reject_import").unwrap();
    assert_eq!(store.shouldApplyOperations(&[old, local]).await.unwrap(), [false, false]);
    assert!(!host.exists("isolated/entity_versions.jsonl").unwrap());
}

/// A failed deletion must not block use or cause the legacy file to be imported again.
#[tokio::test]
async fn entity_version_cleanup_retries_on_journal_reopen() {
    let host = Arc::new(MemoryStorageHost::default());
    let path = "retry/entity_versions.jsonl";
    let op = operation(1, "record", "a", "upsert", SyncOperationSemantics::EntityState, json!({}));
    host.writeBytes(path, &serde_json::to_vec(&StoredSyncEntityVersion {
        entityKey: syncEntityVersionKey(&op).unwrap(), order: SyncOperationOrder::fromOperation(&op),
    }).unwrap()).unwrap();
    let store = SyncOperationStore::new(host.clone(), "retry");
    assert_eq!(store.pendingOperationCount().await.unwrap(), 0);
    assert!(host.exists(path).unwrap());
    host.failDelete.store(1, Ordering::SeqCst);
    assert!(!store.shouldApplyOperation(&op).await.unwrap());
    assert!(host.exists(path).unwrap());
    drop(store);
    host.forbidControlHistoryReads.store(true, Ordering::SeqCst);
    let reopened = SyncOperationStore::new(host.clone(), "retry");
    assert_eq!(reopened.pendingOperationCount().await.unwrap(), 0);
    assert!(!host.exists(path).unwrap());
    assert!(!reopened.shouldApplyOperation(&op).await.unwrap());
}

/// A failed version write must roll back its local original and allow retry.
#[tokio::test]
async fn entity_version_and_local_original_commit_together() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host.clone(), "version-atomic");
    assert_eq!(store.pendingOperationCount().await.unwrap(), 0);
    let mut sql = host.openTransactionDatabase("version-atomic/transactions.sqlite").unwrap();
    sql.executeBatch("CREATE TRIGGER reject_version BEFORE INSERT ON entity_versions BEGIN SELECT RAISE(ABORT,'failed'); END").unwrap();
    let append = || store.appendLocalOperation("local", NewSyncOperation {
        domain: "usage".into(), entityType: "record".into(), entityId: "a".into(),
        operation: "upsert".into(), semantics: SyncOperationSemantics::EntityState, payload: json!({}),
    });
    assert!(append().await.is_err());
    assert!(!store.receipt().await.unwrap().containsSequence("local", 1));
    sql.executeBatch("DROP TRIGGER reject_version").unwrap();
    let op = append().await.unwrap();
    assert_eq!(op.sequence, 1);
    assert!(!store.shouldApplyOperation(&op).await.unwrap());
    assert!(!host.exists("version-atomic/entity_versions.jsonl").unwrap());
}

/// Verifies a local operation immediately becomes the applied entity version.
#[tokio::test]
async fn local_operation_records_its_entity_version() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host, "sync-local-version");
    let operation = store
        .appendLocalOperation(
            "device-local",
            NewSyncOperation {
                domain: "runtime_file".to_string(),
                entityType: "file".to_string(),
                entityId: RUNTIME_WEBSESSION_BROWSER_BOOKMARKS_PATH.to_string(),
                operation: "upsert".to_string(),
                semantics: SyncOperationSemantics::EntityState,
                payload: json!({"contentBase64": "e30="}),
            },
        ).await
        .unwrap();

    assert!(!store.shouldApplyOperation(&operation).await.unwrap());
}

/// Verifies pre-join local operations are excluded from later Space exports.
#[tokio::test]
async fn pre_join_operations_are_excluded_from_space_exports() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host, "sync-pre-join-export");
    let deviceId = store.localDeviceId().await.unwrap();
    store
        .appendLocalOperation(
            &deviceId,
            NewSyncOperation {
                domain: "preferences".to_string(),
                entityType: "settings".to_string(),
                entityId: "before".to_string(),
                operation: "set".to_string(),
                semantics: SyncOperationSemantics::EntityState,
                payload: json!({"value": "before"}),
            },
        ).await
        .unwrap();
    store.markLocalOperationsUnexportable().await.unwrap();
    store
        .appendLocalOperation(
            &deviceId,
            NewSyncOperation {
                domain: "preferences".to_string(),
                entityType: "settings".to_string(),
                entityId: "after".to_string(),
                operation: "set".to_string(),
                semantics: SyncOperationSemantics::EntityState,
                payload: json!({"value": "after"}),
            },
        ).await
        .unwrap();

    let operations = store.operationsSince(&SyncClock::empty(), &[], 10).await.unwrap();
    assert_eq!(operations.len(), 1);
    assert_eq!(operations[0].entityId, "after");
}

/// Verifies concurrent stores allocate unique sequences and recover from a lagging clock.
#[tokio::test]
async fn concurrent_store_instances_append_unique_local_sequences() {
    const WORKER_COUNT: usize = 8;
    const OPERATIONS_PER_WORKER: usize = 32;

    let backend = MemoryStorageHost::default();
    let host: Arc<dyn RuntimeStorageHost> = Arc::new(backend.clone());
    /// Runs one worker's asynchronous appends on its own thread.
    #[tokio::main(flavor = "current_thread")]
    async fn append_on_worker(
        host: Arc<dyn RuntimeStorageHost>,
        barrier: Arc<Barrier>,
        workerIndex: usize,
        operationCount: usize,
    ) {
        let store = SyncOperationStore::new(host, "sync-concurrent");
        barrier.wait().await;
        for operationIndex in 0..operationCount {
            store
                .appendLocalOperation(
                    "device-local",
                    NewSyncOperation {
                        domain: "preferences".to_string(),
                        entityType: "concurrency".to_string(),
                        entityId: format!("{workerIndex}:{operationIndex}"),
                        operation: "set".to_string(),
                        semantics: SyncOperationSemantics::Transaction,
                        payload: json!({
                            "workerIndex": workerIndex,
                            "operationIndex": operationIndex,
                        }),
                    },
                ).await
                .unwrap();
        }
    }

    let barrier = Arc::new(Barrier::new(WORKER_COUNT));
    let mut workers = Vec::new();
    for workerIndex in 0..WORKER_COUNT {
        let host = Arc::clone(&host);
        let barrier = Arc::clone(&barrier);
        workers.push(tokio::task::spawn_blocking(move || {
            append_on_worker(host, barrier, workerIndex, OPERATIONS_PER_WORKER)
        }));
    }
    for worker in workers {
        worker.await.unwrap();
    }

    let store = SyncOperationStore::new(host, "sync-concurrent");
    let expectedCount = WORKER_COUNT * OPERATIONS_PER_WORKER;
    assert_eq!(
        store.localClock().await.unwrap().sequenceFor("device-local"),
        expectedCount as i64
    );
    let operations = store
        .operationsSince(&SyncClock::empty(), &[], expectedCount + 1).await
        .unwrap();
    assert_eq!(operations.len(), expectedCount);
    assert_eq!(
        operations
            .iter()
            .map(|operation| operation.sequence)
            .collect::<BTreeSet<_>>(),
        (1..=expectedCount as i64).collect::<BTreeSet<_>>()
    );

    let mut laggingClock = SyncClock::empty();
    laggingClock.setSequence("device-local", expectedCount as i64 - 1);
    store.writeLocalClock(&laggingClock).await.unwrap();
    drop(store);

    let reopenedHost: Arc<dyn RuntimeStorageHost> = Arc::new(backend);
    let reopened = SyncOperationStore::new(reopenedHost, "sync-concurrent");
    let recovered = reopened
        .appendLocalOperation(
            "device-local",
            NewSyncOperation {
                domain: "preferences".to_string(),
                entityType: "concurrency".to_string(),
                entityId: "after-restart".to_string(),
                operation: "set".to_string(),
                semantics: SyncOperationSemantics::Transaction,
                payload: json!({"recovered": true}),
            },
        ).await
        .unwrap();
    assert_eq!(recovered.sequence, expectedCount as i64 + 1);
}

#[tokio::test]
#[ignore]
async fn stress_ultra_compacts_many_entities_without_cross_entity_loss() {
    let deviceCount = 4;
    let entityCount = 30;
    let updateRounds = 8_000;
    let mut operations = Vec::new();
    let mut sequence = 1;
    for deviceIndex in 0..deviceCount {
        let deviceId = format!("device-{deviceIndex}");
        for round in 0..updateRounds {
            for entityIndex in 0..entityCount {
                let entityId = format!("chat-{deviceIndex}:{entityIndex}");
                operations.push(operationFromOrigin(
                    &deviceId,
                    sequence,
                    "message",
                    &entityId,
                    "upsert",
                    json!({"round": round, "entity": entityId}),
                ));
                sequence += 1;
            }
        }
        operations.push(operationFromOrigin(
            &deviceId,
            sequence,
            "message",
            &format!("chat-{deviceIndex}:deleted"),
            "delete",
            json!({"deleted": true}),
        ));
        sequence += 1;
    }

    let rawCount = operations.len();
    let compacted = compactSyncOperations(operations);
    let expectedUpserts = deviceCount * entityCount;
    let expectedDeletes = deviceCount;

    eprintln!(
        "sync operation ultra stress: raw_operations={rawCount}, compacted_operations={}",
        compacted.len()
    );
    assert_eq!(
        rawCount,
        deviceCount * entityCount * updateRounds + deviceCount
    );
    assert_eq!(compacted.len(), expectedUpserts + expectedDeletes);
    assert_eq!(
        compacted
            .iter()
            .filter(|operation| operation.operation == "delete")
            .count(),
        expectedDeletes
    );
    assert!(compacted
        .iter()
        .filter(|operation| operation.operation == "upsert")
        .all(|operation| operation.payload["round"] == updateRounds - 1));
}

/// Builds canonical structured preference identities, independent of plaintext payloads.
fn preferenceOperation(origin: &str, sequence: i64, path: Value) -> SyncOperation {
    let entityId = if path.as_array().unwrap().is_empty() {
        json!([
            "runtime/config/preferences/model_configs.preferences.json",
            "provider_DEEPSEEK"
        ])
    } else {
        json!([
            "runtime/config/preferences/model_configs.preferences.json",
            "provider_DEEPSEEK",
            path
        ])
    };
    let mut op = operationFromOrigin(
        origin,
        sequence,
        "model_configs",
        &entityId.to_string(),
        "set",
        Value::Null,
    );
    op.domain = "preferences".to_string();
    op
}

/// Keeps earlier entity versions needed to reconstruct durable identity equivalences.
#[test]
fn compact_preferences_preserves_identity_replay_history() {
    let parent =
        json!([{"kind": "field", "value": "models"}, {"kind": "item", "value": "old-model"}]);
    let child = json!([{"kind": "field", "value": "models"}, {"kind": "item", "value": "old-model"}, {"kind": "field", "value": "capabilitiesOverride"}]);
    let sibling = json!([{"kind": "field", "value": "apiKey"}]);
    let compacted = compactSyncOperations(vec![
        preferenceOperation("android", 1, parent.clone()),
        preferenceOperation("android", 2, child.clone()),
        preferenceOperation("android", 3, sibling),
        preferenceOperation("android", 4, parent),
        preferenceOperation("android", 5, child),
    ]);
    assert_eq!(sequences(&compacted), vec![1, 2, 3, 4, 5]);
}

/// Retains independent origin histories and their complete chronological replacements.
#[test]
fn compact_preferences_preserves_other_origins_and_edits_after_entry_replacement() {
    let child = json!([{"kind": "field", "value": "apiKey"}]);
    let compacted = compactSyncOperations(vec![
        preferenceOperation("android", 1, child.clone()),
        preferenceOperation("windows", 2, child.clone()),
        preferenceOperation("android", 3, json!([])),
        preferenceOperation("android", 4, child),
    ]);
    assert_eq!(
        compacted
            .iter()
            .map(|op| (op.originDeviceId.as_str(), op.sequence))
            .collect::<Vec<_>>(),
        vec![
            ("android", 1),
            ("windows", 2),
            ("android", 3),
            ("android", 4)
        ]
    );
}

/// Removes legacy preference history once a later native migration snapshot
/// covers the same keys, keeping paged synchronization applicable to migrated peers.
#[test]
fn compact_preferences_retains_originals_across_storage_migrations() {
    let path = "runtime/config/preferences/user_preferences.preferences.json";
    let mut legacy = preferenceOperation("device-a", 1, json!([]));
    legacy.payload = json!({
        "storagePath": path,
        "key": "theme_mode",
        "value": "dark",
        "encrypted": false,
    });
    let native = SyncOperation {
        opId: "device-a:2".into(),
        originDeviceId: "device-a".into(),
        sequence: 2,
        domain: "preferences".into(),
        entityType: "user_preferences".into(),
        entityId: "migration".into(),
        operation: "transaction".into(),
        semantics: SyncOperationSemantics::Transaction,
        payload: json!({
            "storagePath": path,
            "encrypted": false,
            "formatVersion": 2,
            "schemaVersion": 3,
            "migrationSnapshot": true,
            "entries": [{"key": "theme_mode", "operation": "set", "value": "light"}],
        }),
        createdAt: 2,
        schemaVersion: 3,
    };

    let original = vec![legacy, native];
    assert_eq!(compactSyncOperations(original.clone()), original);
}

/// Does not treat an ordinary native edit as an old migration boundary when
/// another legacy key still needs to be covered by the later full snapshot.
#[test]
fn compaction_does_not_infer_coverage_from_matching_key_sets() {
    let path = "runtime/config/preferences/user_preferences.preferences.json";
    let mut legacyTheme = preferenceOperation("device-a", 1, json!([]));
    legacyTheme.payload = json!({
        "storagePath": path,
        "key": "theme_mode",
        "value": "dark",
        "encrypted": false,
    });
    let mut legacyFont = preferenceOperation("device-a", 2, json!([]));
    legacyFont.payload = json!({
        "storagePath": path,
        "key": "font_type",
        "value": "system",
        "encrypted": false,
    });

    let mut ordinaryNativeEdit = preferenceOperation("device-a", 3, json!([]));
    ordinaryNativeEdit.payload = json!({
        "storagePath": path,
        "key": "theme_mode",
        "value": "light",
        "encrypted": false,
        "formatVersion": 2,
        "schemaVersion": 2,
    });

    let mut migration = preferenceOperation("device-a", 4, json!([]));
    migration.operation = "transaction".into();
    migration.semantics = SyncOperationSemantics::Transaction;
    migration.payload = json!({
        "storagePath": path,
        "encrypted": false,
        "formatVersion": 2,
        "schemaVersion": 2,
        "entries": [
            {"key": "theme_mode", "operation": "set", "value": "light"},
            {"key": "font_type", "operation": "set", "value": "system"},
        ],
    });

    let original = vec![legacyTheme, legacyFont, ordinaryNativeEdit, migration];
    assert_eq!(compactSyncOperations(original.clone()), original);
}


/// Raw diagnostics work before opening; a committed reset removes retired inputs.
#[tokio::test]
async fn corrupt_legacy_ledger_is_diagnosable_before_committed_reset_cleanup() {
    let storage = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(storage.clone(), "corrupt-journal");
    // Legacy files are compatibility input; current writes use SQLite.
    let path = "corrupt-journal/operations/device-a.jsonl";
    let raw = (1..=3).map(|sequence| serde_json::to_string(&operation(sequence, "message", &format!("m{sequence}"), "upsert", SyncOperationSemantics::EntityState, json!({"text":"x"}))).unwrap() + "\n").collect::<String>();
    storage.writeBytes(path, raw.as_bytes()).unwrap();
    storage.writeBytes("corrupt-journal/devices.json", br#"["device-a"]"#).unwrap();
    let original = storage.readBytes(path).unwrap();
    let lines: Vec<&[u8]> = original.split_inclusive(|byte| *byte == b'\n').collect();
    assert_eq!(lines.len(), 3);
    let mut corrupted = Vec::new();
    corrupted.extend_from_slice(lines[0]);
    corrupted.extend_from_slice(b"{ this is not json\n");
    corrupted.extend_from_slice(lines[2]);
    storage.writeBytes(path, &corrupted).unwrap();

    // The raw scan classifies every line instead of failing on the bad one.
    let scan = store.scanOperationLog("device-a").await.unwrap();
    assert!(scan.exists);
    assert_eq!(scan.totalLines, 3);
    assert_eq!(scan.decodedLines, 2);
    assert_eq!(scan.highestSequence, 3);
    assert_eq!(scan.findings.len(), 1);
    assert_eq!(scan.findings[0].lineNumber, 2);
    assert_eq!(scan.findings[0].byteOffset, lines[0].len() as u64);
    assert_eq!(scan.findings[0].byteLength, "{ this is not json\n".len() as u64);

    drop(store);
    let reopened = SyncOperationStore::new(storage.clone(), "corrupt-journal");
    assert!(reopened.operationsSince(&SyncClock::empty(), &[], 100).await.unwrap().is_empty());
    assert!(!reopened.scanOperationLog("device-a").await.unwrap().exists);
    assert!(reopened.quarantineOperationLines("device-a", &[scan.findings[0].byteOffset]).await.unwrap().is_empty());
    assert!(reopened.operationsSince(&SyncClock::empty(), &["chat".into()], 100).await.unwrap().is_empty());
}

/// A missing journal scans as absent rather than as an error.
#[tokio::test]
async fn missing_journal_scans_as_absent() {
    let storage = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(storage, "empty-journal");
    let scan = store.scanOperationLog("nobody").await.unwrap();
    assert!(!scan.exists);
    assert_eq!(scan.totalLines, 0);
    assert!(scan.findings.is_empty());
}

/// Quarantine removes exactly the damaged lines, keeps them reversible and
/// leaves raw diagnostics readable without repopulating the SQL journal.
#[tokio::test]
async fn quarantine_moves_damaged_lines_to_a_reversible_sidecar() {
    let storage = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(storage.clone(), "quarantine-journal");
    // Legacy files are compatibility input; current writes use SQLite.
    let path = "quarantine-journal/operations/device-a.jsonl";
    let raw = (1..=2).map(|sequence| serde_json::to_string(&operation(sequence, "message", &format!("m{sequence}"), "upsert", SyncOperationSemantics::EntityState, json!({"text":"x"}))).unwrap() + "\n").collect::<String>();
    storage.writeBytes(path, raw.as_bytes()).unwrap();
    storage.writeBytes("quarantine-journal/devices.json", br#"["device-a"]"#).unwrap();
    let original = storage.readBytes(path).unwrap();
    let lines: Vec<&[u8]> = original.split_inclusive(|byte| *byte == b'\n').collect();
    let badOffset = lines[0].len() as u64;
    let mut corrupted = Vec::new();
    corrupted.extend_from_slice(lines[0]);
    corrupted.extend_from_slice(b"not json at all\n");
    corrupted.extend_from_slice(lines[1]);
    storage.writeBytes(path, &corrupted).unwrap();

    let scan = store.scanOperationLog("device-a").await.unwrap();
    assert_eq!(scan.findings.len(), 1);
    let offsets: Vec<u64> = scan.findings.iter().map(|finding| finding.byteOffset).collect();
    assert_eq!(offsets, vec![badOffset]);

    storage.failAtomic.store(4, Ordering::SeqCst);
    assert!(store.quarantineOperationLines("device-a", &offsets).await.is_err());
    assert_eq!(storage.readBytes(path).unwrap(), corrupted);
    storage.failAtomic.store(0, Ordering::SeqCst);
    let moved = store.quarantineOperationLines("device-a", &offsets).await.unwrap();
    assert_eq!(moved.len(), 1);
    assert_eq!(moved[0].byteOffset, badOffset);
    assert_eq!(moved[0].line, "not json at all");
    assert!(!moved[0].lineHash.is_empty());

    // The journal is clean again for both the same instance and a fresh one.
    let rescan = store.scanOperationLog("device-a").await.unwrap();
    assert!(rescan.findings.is_empty());
    assert_eq!(rescan.decodedLines, 2);
    assert_eq!(rescan.highestSequence, 2);
    // The repair preserves valid lines until committed migration cleanup.
    assert_eq!(storage.readBytes(path).unwrap(), original);

    // The sidecar preserves the removed bytes verbatim for manual recovery.
    let sidecar = storage.readBytes("quarantine-journal/operations/device-a.jsonl.quarantine").unwrap();
    let sidecarLine = String::from_utf8(sidecar).unwrap();
    let entry: serde_json::Value = serde_json::from_str(sidecarLine.trim_end_matches('\n')).unwrap();
    assert_eq!(entry["line"].as_str().unwrap(), "not json at all");
    assert_eq!(entry["byteOffset"].as_u64().unwrap(), badOffset);

    // Quarantining offsets that no longer match any line is a no-op.
    let empty = store.quarantineOperationLines("device-a", &[999_999]).await.unwrap();
    assert!(empty.is_empty());
    let reopened = SyncOperationStore::new(storage.clone(), "quarantine-journal");
    assert!(reopened.operationsSince(&SyncClock::empty(), &[], 100).await.unwrap().is_empty());
    assert!(!storage.exists(path).unwrap());
    assert!(!storage.exists("quarantine-journal/operations/device-a.jsonl.quarantine").unwrap());
}

/// Independent devices sharing a relative sync root must never deduplicate
/// each other's operations, including when they initialize in the same tick.
#[tokio::test]
async fn sync_origins_are_unique_and_remain_stable_after_reopening() {
    let mut identities = BTreeSet::new();
    for _ in 0..32 {
        let host = Arc::new(MemoryStorageHost::default());
        let store = SyncOperationStore::new(host.clone(), "runtime/sync");
        let identity = store.localDeviceId().await.unwrap();
        assert!(
            identities.insert(identity.clone()),
            "two devices share an operation origin"
        );
        assert_eq!(
            SyncOperationStore::new(Arc::new((*host).clone()), "runtime/sync")
                .localDeviceId().await
                .unwrap(),
            identity
        );
    }
    let host = Arc::new(MemoryStorageHost::default());
    host.writeBytes("runtime/sync/local_device_id", b"existing-origin")
        .unwrap();
    assert_eq!(
        SyncOperationStore::new(host, "runtime/sync")
            .localDeviceId().await
            .unwrap(),
        "existing-origin"
    );
}

/// Merges exact intervals without claiming missing predecessors or overflowing their bounds.
#[test]
fn receipt_ranges_preserve_gaps_and_merge_adjacent_intervals() {
    let mut receipt = SyncReceipt::default();
    receipt.observeRange("device-a", 102, 104);
    receipt.observeRange("device-a", 1, 100);
    assert_eq!(receipt.sequenceFor("device-a"), 100);
    assert!(!receipt.containsSequence("device-a", 101));
    assert!(receipt.containsSequence("device-a", 103));
    receipt.observe("device-a", 101);
    assert_eq!(receipt.ranges["device-a"], vec![[1, 104]]);
    receipt.observe("device-a", i64::MAX);
    receipt.observe("device-a", i64::MAX - 1);
    assert_eq!(
        receipt.ranges["device-a"],
        vec![[1, 104], [i64::MAX - 1, i64::MAX]]
    );
    receipt.validate().unwrap();
    receipt.ranges.insert("invalid".into(), vec![[4, 3]]);
    assert!(receipt.validate().is_err());
}

/// A long WAL read must allow an unrelated commit without changing its snapshot.
#[tokio::test]
async fn private_history_snapshot_does_not_reserve_the_journal_writer() {
    let store = SyncOperationStore::new(Arc::new(MemoryStorageHost::default()), "reader-test");
    let mut reader = store.journalReader().await.unwrap();
    let sql = "SELECT value FROM journal_meta WHERE key='foreground'";
    store.withJournal(|writer| {
        reader.read_snapshot(|snapshot| {
            assert!(snapshot.query(sql, vec![])?.is_empty());
            writer.transaction(|tx| {
                tx.execute("INSERT INTO journal_meta VALUES('foreground','1')", vec![])?;
                Ok(())
            })?;
            assert!(snapshot.query(sql, vec![])?.is_empty());
            Ok(())
        })?;
        Ok(())
    }).await.unwrap();
    assert_eq!(reader.read_snapshot(|tx| Ok(tx.query(sql, vec![])?.len())).unwrap(), 1);
}

/// Keeps failed work durable while later completed work retains its receipt after native compaction.
#[tokio::test]
async fn received_work_survives_restart_and_completion_keeps_sparse_receipts() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host.clone(), "receive-test");
    let mut earlier = operation(
        101,
        "message",
        "first",
        "upsert",
        SyncOperationSemantics::EntityState,
        json!(1),
    );
    let mut later = operation(
        102,
        "message",
        "second",
        "upsert",
        SyncOperationSemantics::EntityState,
        json!(2),
    );
    earlier.domain = "journal_test".into();
    later.domain = "journal_test".into();
    store
        .receiveOperations(&[earlier.clone(), later.clone()]).await
        .unwrap();
    assert!(store.preferenceHistory().await.unwrap().is_empty());
    assert_eq!(store.operationsSince(&SyncClock::empty(), &[], 10).await.unwrap(), vec![earlier.clone(), later.clone()]);
    store
        .completeOperations(std::slice::from_ref(&later)).await
        .unwrap();
    // A new host identity bypasses the process-local cache while preserving its files.
    let reopened = SyncOperationStore::new(Arc::new((*host).clone()), "receive-test");
    assert_eq!(reopened.pendingOperations().await.unwrap(), vec![earlier.clone()]);
    let receipt = reopened.receipt().await.unwrap();
    assert!(receipt.containsSequence("device-a", 101));
    assert!(receipt.containsSequence("device-a", 102));
    assert!(!receipt.containsSequence("device-a", 100));
    assert_eq!(receipt.sequenceFor("device-a"), 0);
    reopened.receiveOperations(&[later]).await.unwrap();
    assert_eq!(reopened.pendingOperations().await.unwrap(), vec![earlier.clone()]);
    reopened.completeOperations(&[earlier]).await.unwrap();
    assert!(reopened.pendingOperations().await.unwrap().is_empty());
    assert_eq!(reopened.receipt().await.unwrap(), receipt);
}

/// A preference initializer may cover originals that were never received in this journal.
#[tokio::test]
async fn sealed_journal_receipts_keep_sparse_remote_history() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host.clone(), "sealed-history");
    let seal = async |ids: &[&str]| store.withJournal(|journal| journal.transaction(|tx| {
        let covered = ids.iter().map(|id| id.to_string()).collect();
        crate::Transaction::Journal::retire_covered(tx, &[], &covered)
    })).await.unwrap();
    seal(&["peer:edit:1", "peer:edit:3", "legacy-id", "other:5"]).await;
    assert_eq!(store.receipt().await.unwrap().ranges["peer:edit"], [[1, 1], [3, 3]]);
    seal(&["peer:edit:2", "peer:edit:3"]).await;
    let reopened = SyncOperationStore::new(Arc::new((*host).clone()), "sealed-history");
    assert_eq!(reopened.receipt().await.unwrap().ranges["peer:edit"], [[1, 3]]);
    assert_eq!(reopened.receipt().await.unwrap().ranges["other"], [[5, 5]]);
}

/// Requests an unseen older sequence even after a later sequence advanced the local clock.
#[tokio::test]
async fn sparse_receipt_exports_missing_predecessor_before_page_limit() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host, "sparse-export");
    let earlier = operation(
        101,
        "message",
        "first",
        "upsert",
        SyncOperationSemantics::EntityState,
        json!(1),
    );
    let later = operation(
        102,
        "message",
        "second",
        "upsert",
        SyncOperationSemantics::EntityState,
        json!(2),
    );
    store.appendOperation(&later).await.unwrap();
    store.appendOperation(&earlier).await.unwrap();
    assert_eq!(store.localClock().await.unwrap().sequenceFor("device-a"), 102);
    let mut receipt = SyncReceipt::default();
    receipt.observe("device-a", 102);
    for domains in [vec![], vec!["chat".to_owned()]] {
        assert_eq!(
            store.operationsSince(&receipt, &domains, 1).await.unwrap(),
            vec![earlier.clone()]
        );
    }
    receipt.observe("device-a", 101);
    store.withJournal(|journal| journal.transaction(|tx| {
        tx.execute("UPDATE originals SET header='not JSON'", vec![])?;
        Ok(())
    })).await.unwrap();
    assert!(store.operationsSince(&receipt, &[], 1).await.unwrap().is_empty());
    assert!(store.preferenceMergeHistory().await.unwrap().is_empty());
}

/// Combines independent control acknowledgements with sparse receipts and out-of-order journal offsets.
#[tokio::test]
async fn control_acknowledgements_and_sparse_receipts_share_export_filtering() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host, "mixed-control-receipt-export");
    let earlier = operation(
        101,
        "message",
        "earlier",
        "upsert",
        SyncOperationSemantics::EntityState,
        json!(1),
    );
    let mut control = operation(
        102,
        "command",
        "policy",
        "apply",
        SyncOperationSemantics::EntityState,
        json!(2),
    );
    control.domain = NETWORK_CONTROL_SYNC_DOMAIN.to_owned();
    let later = operation(
        103,
        "message",
        "later",
        "upsert",
        SyncOperationSemantics::EntityState,
        json!(3),
    );
    for entry in [&later, &earlier, &control] {
        store.appendUnobservedOperation(entry).await.unwrap();
    }
    for domains in [
        vec![],
        vec!["chat".to_owned(), NETWORK_CONTROL_SYNC_DOMAIN.to_owned()],
    ] {
        let mut receipt = SyncReceipt::default();
        receipt.observeRange(&networkControlClockKey("device-a"), 1, 102);
        assert_eq!(
            store
                .operationsSince(&receipt, &domains, usize::MAX).await
                .unwrap(),
            vec![earlier.clone(), later.clone()]
        );
        let mut sparse = receipt.clone();
        sparse.observe("device-a", 103);
        assert_eq!(
            store.operationsSince(&sparse, &domains, 1).await.unwrap(),
            vec![earlier.clone()]
        );
        receipt.observeRange("device-a", 1, 101);
        assert_eq!(
            store.operationsSince(&receipt, &domains, 1).await.unwrap(),
            vec![later.clone()]
        );
    }
}

/// Rejects conflicting immutable deliveries atomically and never acknowledges a partial receive batch.
#[tokio::test]
async fn conflicting_received_operation_does_not_commit_other_batch_entries() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host, "conflicting-receive");
    let mut first = operation(
        1,
        "message",
        "first",
        "upsert",
        SyncOperationSemantics::EntityState,
        json!(1),
    );
    first.domain = "binding".into();
    let second = operation(
        2,
        "message",
        "second",
        "upsert",
        SyncOperationSemantics::EntityState,
        json!(2),
    );
    store
        .receiveOperations(std::slice::from_ref(&first)).await
        .unwrap();
    let mut conflicting = first.clone();
    conflicting.payload = json!("changed");
    assert!(store.receiveOperations(&[second, conflicting]).await.is_err());
    assert_eq!(store.pendingOperations().await.unwrap(), vec![first]);
    assert!(!store.receipt().await.unwrap().containsSequence("device-a", 2));
}

/// Uses the existing encrypted preference encoding for durable receive intent.
#[tokio::test]
async fn pending_preferences_are_encrypted_at_rest() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host.clone(), "encrypted-receive");
    let mut incoming = operation(
        1,
        "entry",
        "secret",
        "set",
        SyncOperationSemantics::EntityState,
        json!({"storagePath":"runtime/config/preferences/secret.preferences.json", "encrypted":true, "key":"token", "value":"pending-secret-token"}),
    );
    incoming.domain = "preferences".into();
    store
        .receiveOperations(std::slice::from_ref(&incoming)).await
        .unwrap();
    let mut sql = host.openTransactionDatabase("encrypted-receive/transactions.sqlite").unwrap();
    let rows = sql.query("SELECT original FROM originals", vec![]).unwrap();
    let pending = rows[0].valueAt(0).unwrap().asString().unwrap();
    let encoded: Value = serde_json::from_str(&pending).unwrap();
    assert_eq!(encoded["payload"]["format"], ENCRYPTED_SYNC_PAYLOAD_FORMAT);
    assert!(!pending.contains("pending-secret-token"));
    assert!(!host.exists("encrypted-receive/receive_state.json").unwrap());
    let reopened = SyncOperationStore::new(Arc::new((*host).clone()), "encrypted-receive");
    assert_eq!(reopened.pendingOperations().await.unwrap(), vec![incoming]);
}

/// Legacy identity verification hashes authenticated plaintext bytes without exposing them in SQL.
#[tokio::test]
async fn encrypted_legacy_fingerprints_preserve_payload_order_during_upgrade() {
    let store = SyncOperationStore::new(Arc::new(MemoryStorageHost::default()), "encrypted-identity-upgrade");
    let mut original = operation(1,"entry","secret","set",SyncOperationSemantics::Transaction,json!({}));
    original.domain = "preferences".into();
    let payload = serde_json::value::RawValue::from_string(
        r#"{"storagePath":"runtime/config/preferences/secret.preferences.json","encrypted":true,"key":"token","value":{"z":2,"a":1}}"#.into()).unwrap();
    let legacy = crate::Transaction::digest(&original.with_payload(&payload)).unwrap();
    let encryption = PreferencesEncryption::load_or_create(store.storageHost.as_ref()).await.unwrap();
    let encrypted = encryption.encrypt(&encryptedPreferenceSyncPayloadAad(&original),payload.get().as_bytes()).unwrap();
    let stored = original.with_payload(serde_json::to_value(StoredEncryptedSyncPayload {
        format: ENCRYPTED_SYNC_PAYLOAD_FORMAT.into(), envelope: serde_json::from_slice(&encrypted).unwrap(),
    }).unwrap());
    original.payload = serde_json::from_str(payload.get()).unwrap();
    original.payload.sort_all_objects();
    let content = serde_json::to_string(&stored).unwrap();
    assert_eq!(store.canonicalStoredFingerprint(&content,&legacy).unwrap(),crate::Transaction::operation_digest(&original).unwrap());
    assert!(store.canonicalStoredFingerprint(&content,"corrupt").is_err());
}

/// Retired history cannot consume a page and hide later theme and role preferences.
#[tokio::test]
async fn retained_preferences_advance_past_retired_history_with_count_and_byte_limits() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host, "retained-preference-export");
    let retiredPath = "runtime/config/preferences/character_cards.preferences.json";
    let mut history = (1..=520)
        .map(|sequence| {
            let mut entry = operation(
                sequence,
                "entry",
                &format!("retired-{sequence}"),
                "set",
                SyncOperationSemantics::EntityState,
                json!({
                    "storagePath": retiredPath, "formatVersion": 2,
                    "key": format!("record_{sequence}"), "value": "retired",
                }),
            );
            entry.domain = "preferences".into();
            entry
        })
        .collect::<Vec<_>>();
    let mut theme = operation(
        521,
        "entry",
        "saved-theme",
        "set",
        SyncOperationSemantics::EntityState,
        json!({
            "storagePath": "runtime/config/preferences/user_preferences.preferences.json",
            "formatVersion": 2, "key": "theme_config_saved", "value": {"id":"saved"},
        }),
    );
    theme.domain = "preferences".into();
    let mut card = theme.clone();
    card.opId = "device-a:522".into();
    card.sequence = 522;
    card.createdAt = 522;
    card.entityId = "saved-card".into();
    card.payload = json!({
        "storagePath": "runtime/plugin_data/space/com.operit.character_cards/cards.preferences.json",
        "formatVersion": 2, "key": "record_saved", "value": {"id":"saved"},
    });
    history.extend([theme.clone(), card.clone()]);
    store.appendOperations(&history).await.unwrap();
    let byteBudget = serde_json::to_vec(&theme).unwrap().len();
    for domains in [vec![], vec!["preferences".to_owned()]] {
        for (limit, maxBytes) in [(1, usize::MAX), (usize::MAX, byteBudget)] {
            let mut receipt = SyncReceipt::default();
            for expected in [&theme, &card] {
                let page = store
                    .operationsSinceWithBudget(&receipt, &domains, limit, maxBytes, |operation| {
                        operation.payload["storagePath"] != retiredPath
                    }).await
                    .unwrap();
                assert_eq!(page, vec![expected.clone()]);
                receipt.observe(&expected.originDeviceId, expected.sequence);
            }
            let page = store
                .operationsSinceWithBudget(&receipt, &domains, limit, maxBytes, |operation| {
                    operation.payload["storagePath"] != retiredPath
                }).await
                .unwrap();
            assert!(page.is_empty());
            assert!(!receipt.containsSequence("device-a", 1));
        }
    }
}

/// Non-chat operations retain immutable content verification after completion and restart.
#[tokio::test]
async fn completed_receipt_rejects_changed_original_payload_after_restart() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host.clone(), "receipt-content");
    let mut original = operation(1, "message", "id", "upsert", SyncOperationSemantics::Transaction, json!({"content":"original"}));
    original.domain = "binding".into();
    store.receiveOperations(&[original.clone()]).await.unwrap();
    store.completeOperations(&[original.clone()]).await.unwrap();
    let restarted = SyncOperationStore::new(Arc::new((*host).clone()), "receipt-content");
    restarted.receiveOperations(&[original.clone()]).await.unwrap();
    let mut changed = original; changed.payload = json!({"content":"changed"});
    assert!(restarted.receiveOperations(&[changed]).await.is_err());
    assert!(restarted.pendingOperations().await.unwrap().is_empty());
}

/// A journal/projection duplicate has one replay effect; conflicting immutable
/// payloads must still fail before any policy state is returned.
#[tokio::test]
async fn control_replay_merges_projection_duplicates_and_rejects_conflicts() {
    for constrained in [false, true] {
    use crate::NetworkControlStore::NetworkControlStore;
    use crate::PreferencesDataStore::stringPreferencesKey;
    let storage = Arc::new(MemoryStorageHost { releasePreferencesCache: constrained, ..Default::default() });
    CoreNodeIdentityStore::new(storage.clone()).initialize().await.unwrap();
    let store = NetworkControlStore::new(storage.clone()).unwrap();
    store.bootstrapCurrentSpace().await.unwrap();
    store.admitMember("peer".into()).await.unwrap();
    let before = store.currentSpaceOperations().unwrap();
    let state = store.currentState().unwrap();
    let projection = NetworkControlStore::projectionStore(storage);
    projection.edit(|prefs| {
        for operation in before.iter().rev() {
            prefs.set(&stringPreferencesKey(&operation.opId), serde_json::to_value(operation).unwrap());
        }
    }).await.unwrap();
    assert_eq!(store.currentSpaceOperations().unwrap(), before);
    assert_eq!(store.currentState().unwrap(), state);
    let mut conflict = before.last().unwrap().clone();
    conflict.payload["command"]["admit_member"]["nodeId"] = json!("other");
    projection.edit(|prefs| prefs.set(&stringPreferencesKey(&conflict.opId), serde_json::to_value(&conflict).unwrap())).await.unwrap();
    assert!(store.currentState().unwrap_err().contains("Conflicting immutable"));
    }
}


/// Compact replay must accept the string-encoded unit command as well as
/// object-encoded commands and retain its membership effect after reopening.
#[tokio::test]
async fn bounded_control_replay_accepts_leave_space_unit_commands() {
    use crate::NetworkControlStore::NetworkControlStore;
    let storage = Arc::new(MemoryStorageHost { releasePreferencesCache: true, ..Default::default() });
    CoreNodeIdentityStore::new(storage.clone()).initialize().await.unwrap();
    let store = NetworkControlStore::newNodeLocal(storage.clone()).unwrap();
    let initial = store.bootstrapCurrentSpace().await.unwrap();
    assert!(store.leaveCurrentSpace().await.unwrap().is_some());
    let reopened = NetworkControlStore::newNodeLocal(storage).unwrap();
    let state = reopened.currentState().unwrap();
    assert_eq!(state.spaceId, initial.spaceId);
    assert!(state.memberNodeIds.is_empty());
}


/// A constrained endpoint can relay an existing root through an ordinary member,
/// but cannot accept a changed immutable payload under that root's identity.
#[tokio::test]
async fn bounded_peer_control_repeats_exact_known_authority_and_applies_a_signed_exit() {
    use crate::NetworkControlStore::NetworkControlStore;
    let storage = Arc::new(MemoryStorageHost { releasePreferencesCache: true, ..Default::default() });
    CoreNodeIdentityStore::new(storage.clone()).initialize().await.unwrap();
    let store = NetworkControlStore::newNodeLocal(storage.clone()).unwrap();
    store.bootstrapCurrentSpace().await.unwrap();
    let bootstrap = store.currentSpaceOperations().unwrap().remove(0);
    store.admitMember("peer".into()).await.unwrap();
    let before = store.currentState().unwrap();
    // Legacy caches need not use the operation ID as their physical map key.
    let projection = NetworkControlStore::projectionStore(storage.clone());
    projection.setTypedEntry("legacy-root-key", &bootstrap).await.unwrap();
    projection.removeEntry(&bootstrap.opId).await.unwrap();
    store.projectPeerControlOperations("peer", std::slice::from_ref(&bootstrap)).await.unwrap();
    assert_eq!(store.currentState().unwrap(), before);
    let files = storage.files.lock().unwrap().clone();
    let mut changed = bootstrap.clone();
    changed.payload["unknownSignedField"] = json!({"changed":true});
    assert!(store.projectPeerControlOperations("peer", &[changed]).await.is_err());
    assert_eq!(*storage.files.lock().unwrap(), files);
    let mut leave = bootstrap;
    leave.opId = "peer-leave".into();
    leave.entityId = leave.opId.clone();
    leave.originDeviceId = "peer".into();
    leave.sequence = 1;
    leave.createdAt = store.currentSpaceOperations().unwrap().iter().map(|operation| operation.createdAt).max().unwrap() + 1;
    leave.payload = json!({"commandId":leave.entityId, "spaceId":before.spaceId,
        "issuerNodeId":"peer", "command":"leave_space"});
    store.projectPeerControlOperations("peer", &[leave]).await.unwrap();
    assert!(!store.currentState().unwrap().memberNodeIds.contains("peer"));
}

/// Export preserves unknown payloads, rejects changed revisions and never writes.
#[tokio::test]
async fn endpoint_control_export_pages_complete_immutable_authority_without_mutation() {
    use crate::NetworkControlStore::NetworkControlStore;
    let storage = Arc::new(MemoryStorageHost { releasePreferencesCache: true, ..Default::default() });
    CoreNodeIdentityStore::new(storage.clone()).initialize().await.unwrap();
    let store = NetworkControlStore::newNodeLocal(storage.clone()).unwrap();
    let state = store.bootstrapCurrentSpace().await.unwrap();
    store.admitMember("peer-a".into()).await.unwrap();
    store.admitMember("peer-b".into()).await.unwrap();
    let mut expected = store.currentSpaceOperations().unwrap();
    let projection = NetworkControlStore::projectionStore(storage.clone());
    expected[0].payload["futureField"] = json!({"keep": ["设备", null, 7]});
    projection.setTypedEntry(&expected[0].opId, &expected[0]).await.unwrap();
    // A legacy physical key and a semantically equal duplicate must not drop or
    // duplicate authority. Other Spaces do not leak into this export.
    projection.setTypedEntry("legacy-alias", &expected[0]).await.unwrap();
    let mut archived = expected[0].clone();
    archived.opId = "archived".into();
    archived.payload["spaceId"] = json!("old-space");
    projection.setTypedEntry(&archived.opId, &archived).await.unwrap();
    let writes = storage.writeCount();
    let manifest = store.spaceControlManifest(&state.spaceId).await.unwrap();
    let first = store.spaceControlExport(&state.spaceId, None, None).await.unwrap();
    let revision = first.revision.clone();
    assert_eq!(manifest.revision, revision);
    assert_eq!(manifest.count, expected.len());
    assert_eq!(first.count, expected.len());
    let mut after = None;
    let mut actual = Vec::new();
    loop {
        let page = store.spaceControlExport(&state.spaceId, Some(&revision), after.as_deref()).await.unwrap();
        assert_eq!(page.count, expected.len());
        let Some(operation) = page.operation else { break; };
        after = Some(operation.opId.clone());
        actual.push(operation);
    }
    expected.sort_by(|left, right| left.opId.cmp(&right.opId));
    assert_eq!(actual, expected);
    assert_eq!(storage.writeCount(), writes);
    assert!(store.spaceControlExport(&state.spaceId, Some(&revision), Some("missing")).await.unwrap_err().contains("CURSOR_INVALID"));
    store.admitMember("peer-c".into()).await.unwrap();
    assert!(store.spaceControlExport(&state.spaceId, Some(&revision), after.as_deref()).await.unwrap_err().contains("EXPORT_CHANGED"));
    let mut conflict = expected[0].clone();
    conflict.payload["futureField"] = json!(false);
    projection.setTypedEntry("conflicting-alias", &conflict).await.unwrap();
    assert!(store.spaceControlExport(&state.spaceId, None, None).await.unwrap_err().contains("Conflicting immutable"));
}

/// An endpoint must migrate its legacy journal before advertising a complete export.
#[tokio::test]
async fn endpoint_control_export_refuses_to_omit_unmigrated_journal_authority() {
    use crate::NetworkControlStore::NetworkControlStore;
    let storage = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(storage.clone()).initialize().await.unwrap();
    let legacy = NetworkControlStore::new(storage.clone()).unwrap();
    let state = legacy.bootstrapCurrentSpace().await.unwrap();
    let expected = legacy.currentSpaceOperations().unwrap();
    let endpoint = NetworkControlStore::newNodeLocal(storage.clone()).unwrap();
    assert!(endpoint.spaceControlExport(&state.spaceId, None, None).await.unwrap_err().contains("MIGRATION_REQUIRED"));
    let journal = SyncOperationStore::new(storage.clone(), operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH);
    journal.recordAppliedOperation(&expected[0]).await.unwrap();
    assert!(!journal.shouldApplyOperation(&expected[0]).await.unwrap());
    endpoint.migrateNodeLocalProjection(storage.as_ref()).await.unwrap();
    assert!(journal.shouldApplyOperation(&expected[0]).await.unwrap());
    let page = endpoint.spaceControlExport(&state.spaceId, None, None).await.unwrap();
    assert_eq!(page.count, expected.len());
    assert_eq!(page.operation, Some(expected[0].clone()));
    let full = legacy.spaceControlExport(&state.spaceId, None, None).await.unwrap();
    assert_eq!(full.count, page.count);
    assert_eq!(full.operation, page.operation);
}

/// Cold receipt/index construction and every query intent use the same bounded reader.
#[tokio::test]
async fn journal_queries_use_bounded_ranges_after_reopen() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host.clone(), "bounded");
    let operations = (1..=40).map(|sequence| operation(sequence, "message", &format!("m{sequence}"),
        "upsert", SyncOperationSemantics::EntityState, json!({"text":"x".repeat(8192)}))).collect::<Vec<_>>();
    store.appendOperations(&operations).await.unwrap();
    drop(store);
    host.forbidWholeJournalReads.store(true, Ordering::SeqCst);
    let reopened = SyncOperationStore::new(host.clone(), "bounded");
    assert!(reopened.receipt().await.unwrap().containsSequence("device-a", 40));
    for domains in [vec![], vec![operations[0].domain.clone()]] {
        assert_eq!(reopened.operationsSinceWithBudget(&SyncClock::empty(), &domains, 1, 1024, |_|true).await.unwrap(),
            vec![operations[0].clone()]);
    }
    assert!(reopened.preferenceMergeHistory().await.unwrap().is_empty());
    assert!(!reopened.scanOperationLog("device-a").await.unwrap().exists);
}

/// Shared handles serialize writes; the registry owns neither the state nor its Host.
#[test]
fn journal_registry_releases_state_after_last_handle() {
    let host = Arc::new(MemoryStorageHost::default());
    let first = SyncOperationStore::new(host.clone(), "lifecycle");
    let second = SyncOperationStore::new(host.clone(), "lifecycle");
    assert!(Arc::ptr_eq(&first.sharedState, &second.sharedState));
    let state = Arc::downgrade(&first.sharedState);
    drop(first);
    assert!(state.upgrade().is_some());
    drop(second);
    assert!(state.upgrade().is_none());
    let weak_host = Arc::downgrade(&host);
    drop(host);
    assert!(weak_host.upgrade().is_none());
}

/// Pending originals are planned with archived states before compaction and paging.
#[tokio::test]
async fn relay_pages_compact_archived_and_pending_records_together() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host, "combined-export");
    let mut first = operation(1, "message", "same", "upsert", SyncOperationSemantics::EntityState, json!(1));
    let mut newer = operation(2, "message", "same", "upsert", SyncOperationSemantics::EntityState, json!(2));
    let mut other = operation(3, "message", "other", "upsert", SyncOperationSemantics::EntityState, json!(3));
    first.domain = "journal_test".into();
    newer.domain = "journal_test".into();
    other.domain = "journal_test".into();
    store.appendOperation(&first).await.unwrap();
    store.receiveOperations(&[newer.clone(), other]).await.unwrap();
    let mut inventory = BTreeSet::new();
    let page = store.operationsSinceWithInventory(&SyncClock::empty(), &[], 1, 1024, Some(&mut inventory), Some(&|_| true)).await.unwrap();
    assert_eq!(page, vec![newer.clone()]);
    assert_eq!(inventory.len(), 2, "total must include later pages but exclude compacted old states");
    assert!(!inventory.contains(&first.opId));
    assert_eq!(store.operationsSinceWithBudget(&SyncClock::empty(), &[], 1, 1024, |_|true).await.unwrap(), vec![newer.clone()]);
    // A caller's retention rule still runs before state compaction.
    assert_eq!(store.operationsSinceWithBudget(&SyncClock::empty(), &[], 1, 1024, |op|op.sequence != 2).await.unwrap(), vec![first]);
    assert_eq!(store.pendingOperationCount().await.unwrap(), 2);
    store.completeOperations(&[newer]).await.unwrap();
    assert_eq!(store.pendingOperationCount().await.unwrap(), 1);
}

/// A receipt never acknowledges a payload whose durable file failed, and completion
/// never removes a file before its metadata commit succeeds.
#[tokio::test]
async fn receive_and_completion_keep_payloads_and_receipts_atomic() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host.clone(), "receive-atomic");
    assert_eq!(store.pendingOperationCount().await.unwrap(),0);
    let mut sql = host.openTransactionDatabase("receive-atomic/transactions.sqlite").unwrap();
    let mut incoming = operation(1,"message","one","upsert",SyncOperationSemantics::EntityState,json!("data"));
    incoming.domain = "journal_test".into();
    sql.executeBatch("CREATE TRIGGER reject_receive BEFORE INSERT ON originals BEGIN SELECT RAISE(ABORT,'receive failed'); END").unwrap();
    assert!(store.receiveOperations(&[incoming.clone()]).await.is_err());
    assert!(!store.receipt().await.unwrap().containsSequence("device-a",1));
    assert_eq!(store.pendingOperationCount().await.unwrap(),0);
    sql.executeBatch("DROP TRIGGER reject_receive").unwrap();
    store.receiveOperations(&[incoming.clone()]).await.unwrap();
    sql.executeBatch("CREATE TRIGGER reject_completion BEFORE DELETE ON journal_work BEGIN SELECT RAISE(ABORT,'completion failed'); END").unwrap();
    assert!(store.completeOperations(&[incoming.clone()]).await.is_err());
    assert_eq!(store.pendingOperations().await.unwrap(),vec![incoming.clone()]);
    sql.executeBatch("DROP TRIGGER reject_completion").unwrap();
    store.completeOperations(&[incoming]).await.unwrap();
    assert_eq!(store.pendingOperationCount().await.unwrap(),0);
    assert!(store.receipt().await.unwrap().containsSequence("device-a",1));
}

/// The adapted authority reader keeps the bounded journal path without publishing
/// unrelated preference outboxes, and retains archived/pending export semantics.
#[tokio::test]
async fn archived_control_replay_is_bounded_and_does_not_publish_preference_outboxes() {
    use crate::PreferencesDataStore::{PreferencesDataStore, stringPreferencesKey};
    use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;

    let host = Arc::new(MemoryStorageHost::default());
    let path = "runtime/config/preferences/control-replay.preferences.json";
    let preferences = PreferencesDataStore::newWithStorage(host.clone(), path);
    preferences.edit(|data| data.set(&stringPreferencesKey("theme"), json!("dark"))).await.unwrap();
    let committed: Value = serde_json::from_slice(&host.readBytes(path).unwrap()).unwrap();
    assert!(committed.get("__operit_transaction_commit").is_none());

    let store = SyncOperationStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
    let mut archived = operation(1, "command", "archived", "apply",
        SyncOperationSemantics::Transaction, json!({"permission":"archived"}));
    archived.domain = NETWORK_CONTROL_SYNC_DOMAIN.to_owned();
    let business = operation(2, "message", "unrelated", "upsert",
        SyncOperationSemantics::EntityState, json!({"text":"x".repeat(8192)}));
    let mut pending = operation(3, "command", "pending", "apply",
        SyncOperationSemantics::Transaction, json!({"permission":"pending"}));
    pending.domain = NETWORK_CONTROL_SYNC_DOMAIN.to_owned();
    store.appendOperations(&[archived.clone(), business]).await.unwrap();
    store.receiveOperations(std::slice::from_ref(&pending)).await.unwrap();
    drop(store);

    host.forbidWholeJournalReads.store(true, Ordering::SeqCst);
    let reopened = SyncOperationStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
    let before = host.readBytes(path).unwrap();
    assert_eq!(reopened.archivedControlOperations(false).await.unwrap(), vec![archived, pending.clone()]);
    assert_eq!(host.readBytes(path).unwrap(), before);

    reopened.setExportFloor("device-a", 1).await.unwrap();
    assert_eq!(reopened.archivedControlOperations(false).await.unwrap(), vec![pending]);
    assert_eq!(host.readBytes(path).unwrap(), before);
    // The fixture has a real pending outbox: an explicit export still publishes it.
    assert!(reopened.publishPreferenceOutboxes().await.unwrap().is_empty());
    let published: Value = serde_json::from_slice(&host.readBytes(path).unwrap()).unwrap();
    assert!(published.get("__operit_transaction_commit").is_none());
}

/// Receipt lookup validates immutable conflicts even when the matching receipt
/// sorts before the conflicting alias, and cannot append another admission.
#[tokio::test]
async fn bounded_review_receipts_validate_complete_history_and_local_sequences() {
    use crate::NetworkControlStore::NetworkControlStore;
    let storage = Arc::new(MemoryStorageHost { releasePreferencesCache: true, ..Default::default() });
    CoreNodeIdentityStore::new(storage.clone()).initialize().await.unwrap();
    let store = NetworkControlStore::newNodeLocal(storage.clone()).unwrap();
    let initial = store.bootstrapCurrentSpace().await.unwrap();
    let issuer = initial.memberNodeIds.iter().next().unwrap();
    for index in 0..20 { store.updatePolicy(format!("history-{index}"), "unchanged".into()).await.unwrap(); }
    let identities = BTreeMap::from([("esp".into(), "edge".into())]);
    let receipt = store.admitSpaceForReview("source".into(), identities.clone(), "bounded").await.unwrap();
    assert_eq!(receipt.sequence, 22);
    assert_eq!(store.spaceControlOperation(&initial.spaceId, &receipt.entityId, issuer).await.unwrap(), Some(receipt.clone()));
    assert!(store.spaceControlOperation(&initial.spaceId, &receipt.entityId, "other").await.unwrap().is_none());
    assert_eq!(store.admitSpaceForReview("source".into(), identities.clone(), "bounded").await.unwrap(), receipt);
    let next = store.updatePolicy("after-review".into(), "kept".into()).await.unwrap();
    assert_eq!(next.sequence, receipt.sequence + 1);
    let projection = NetworkControlStore::projectionStore(storage.clone());
    let mut alias = receipt.clone();
    alias.payload["futureField"] = json!({"immutable": true});
    projection.setTypedEntry("zz-conflicting-alias", &alias).await.unwrap();
    let writes = storage.writeCount();
    assert!(store.spaceControlOperation(&initial.spaceId, &receipt.entityId, issuer).await
        .unwrap_err().contains("Conflicting immutable"));
    assert!(store.admitSpaceForReview("source".into(), identities, "bounded").await.is_err());
    assert_eq!(storage.writeCount(), writes);
}

/// Paged authority must never allocate a whole expanded policy on current
/// endpoint files. Its digest and all unknown payload bytes stay compatible.
#[tokio::test]
async fn endpoint_control_export_streams_ranges_with_identical_digest_for_all_key_orders() {
    use crate::NetworkControlStore::NetworkControlStore;
    use sha2::{Digest, Sha256};
    let storage = Arc::new(MemoryStorageHost { releasePreferencesCache: true, ..Default::default() });
    CoreNodeIdentityStore::new(storage.clone()).initialize().await.unwrap();
    let store = NetworkControlStore::newNodeLocal(storage.clone()).unwrap();
    let state = store.bootstrapCurrentSpace().await.unwrap();
    for index in 0..12 { store.admitMember(format!("peer-{index}-range-boundary")).await.unwrap(); }
    let projection = NetworkControlStore::projectionStore(storage.clone());
    let mut expected = store.currentSpaceOperations().unwrap();
    expected[0].payload["futureField"] = json!({"text":"设备  \n \"".repeat(100),"unknown":[null,9]});
    projection.setTypedEntry(&expected[0].opId, &expected[0]).await.unwrap();
    expected.sort_by(|a,b| a.opId.cmp(&b.opId));
    // The range parser must hash legacy structural whitespace verbatim too.
    let path = "runtime/link_access/space_policy.preferences.json";
    let pretty: Value = serde_json::from_slice(&storage.readBytes(path).unwrap()).unwrap();
    storage.writeBytes(path, &serde_json::to_vec_pretty(&pretty).unwrap()).unwrap();
    let revision = projection.withEncodedEntries(|entries| {
        let mut hash = Sha256::new();
        hash.update(b"operit.endpoint-control-export.v1\0");
        hash.update((state.spaceId.len() as u64).to_be_bytes()); hash.update(state.spaceId.as_bytes());
        for (key, raw) in entries {
            for bytes in [key.as_bytes(), raw.get().as_bytes()] {
                hash.update((bytes.len() as u64).to_be_bytes()); hash.update(bytes);
            }
        }
        format!("{:x}", hash.finalize())
    }).unwrap();
    let original = storage.readBytes(path).unwrap();
    let writes = storage.writeCount();
    storage.forbidWholePolicyReads.store(true, Ordering::SeqCst);
    let manifest = store.spaceControlManifest(&state.spaceId).await.unwrap();
    assert_eq!(manifest.revision, revision);
    assert_eq!(manifest.count, expected.len());
    let mut after = None;
    let mut actual = Vec::new();
    loop {
        let page = store.spaceControlExport(&state.spaceId, Some(&revision), after.as_deref()).await.unwrap();
        assert_eq!(page.revision, revision);
        assert_eq!(page.count, expected.len());
        let Some(operation) = page.operation else { break; };
        after = Some(operation.opId.clone()); actual.push(operation);
    }
    assert_eq!(actual, expected);
    assert_eq!(storage.writeCount(), writes);
    storage.forbidWholePolicyReads.store(false, Ordering::SeqCst);
    assert_eq!(storage.readBytes(path).unwrap(), original);
    // Unordered legacy maps retain the old sorted export and exact digest.
    let entries: BTreeMap<String, Box<serde_json::value::RawValue>> = serde_json::from_slice(&original).unwrap();
    let reversed = format!("{{{}}}", entries.iter().rev().map(|(key, raw)|
        format!("{}:{}", serde_json::to_string(key).unwrap(), raw.get())).collect::<Vec<_>>().join(","));
    storage.writeBytes(path, reversed.as_bytes()).unwrap();
    let legacy = store.spaceControlExport(&state.spaceId, Some(&revision), None).await.unwrap();
    assert_eq!(legacy.operation, expected.first().cloned());
    assert_eq!(storage.readBytes(path).unwrap(), reversed.as_bytes());
}

/// Reopened query handles share the live projection without reading or retaining its history.
#[tokio::test]
async fn control_queries_share_projection_and_observe_revocation() {
    use crate::NetworkControlStore::NetworkControlStore;
    for constrained in [false, true] {
        let host = Arc::new(MemoryStorageHost { releasePreferencesCache: constrained, ..Default::default() });
        CoreNodeIdentityStore::new(host.clone()).initialize().await.unwrap();
        let owner = NetworkControlStore::newNodeLocal(host.clone()).unwrap();
        owner.bootstrapCurrentSpace().await.unwrap();
        owner.admitMember("peer".into()).await.unwrap();
        for index in 0..32 { owner.updatePolicy("display".into(), index.to_string()).await.unwrap(); }
        owner.currentState().unwrap();
        let reads = host.policyReads.load(Ordering::SeqCst);
        for _ in 0..32 {
            let reader = NetworkControlStore::newNodeLocal(host.clone()).unwrap();
            assert!(reader.nodeHasCapability("peer", "runtime.execute", None).unwrap());
            assert!(!reader.nodeIsDisconnected("peer").unwrap());
        }
        assert_eq!(host.policyReads.load(Ordering::SeqCst), reads, "read-only admission checks reread history");
        let reader = NetworkControlStore::newNodeLocal(host.clone()).unwrap();
        owner.disconnectNode("peer".into()).await.unwrap();
        assert!(reader.nodeIsDisconnected("peer").unwrap());
        owner.removeMember("peer".into()).await.unwrap();
        assert!(!reader.nodeHasCapability("peer", "runtime.execute", None).unwrap());
        owner.admitMember("peer".into()).await.unwrap();
        assert!(!reader.nodeIsDisconnected("peer").unwrap());
    }
}

/// Direct journal publication invalidates the same projection as node-local imports.
#[tokio::test]
async fn control_projection_observes_independent_journal_appends() {
    use crate::NetworkControlStore::{NetworkControlStore, NetworkControlCommand, NetworkControlCommandRecord};
    let host = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(host.clone()).initialize().await.unwrap();
    let owner = NetworkControlStore::new(host.clone()).unwrap();
    let before = owner.bootstrapCurrentSpace().await.unwrap();
    let issuer = before.memberNodeIds.iter().next().unwrap().clone();
    let journal = SyncOperationStore::new(host.clone(), "runtime/sync");
    let mutation = journal.appendLocalOperation(&issuer, NewSyncOperation {
        domain: "network_control".into(), entityType: "command".into(), entityId: "external-policy".into(),
        operation: "apply".into(), semantics: SyncOperationSemantics::Transaction,
        payload: serde_json::to_value(NetworkControlCommandRecord {
            commandId: "external-policy".into(), spaceId: before.spaceId.clone(), issuerNodeId: issuer.clone(),
            command: NetworkControlCommand::PolicyUpdate { policyId: "external".into(), value: "committed".into() },
        }).unwrap(),
    }).await.unwrap();
    assert_eq!(mutation.domain, "network_control");
    assert_eq!(owner.currentState().unwrap().policies.get("external").map(String::as_str), Some("committed"));
}

/// Verifies change summaries drop progress this device only learned from peers.
#[test]
fn authored_clock_retains_only_local_origins() {
    let mut clock = SyncClock::empty();
    clock.setSequence("core-local", 3);
    clock.setSequence("core-local:sql", 7);
    clock.setSequence("core-local:preferences:abcd", 2);
    clock.setSequence("node-local", 9);
    clock.setSequence("core-remote:sql", 4);
    clock.retainAuthoredBy("core-local", "node-local");
    assert_eq!(
        clock.sequences.keys().cloned().collect::<Vec<_>>(),
        vec!["core-local", "core-local:preferences:abcd", "core-local:sql", "node-local"]
    );
}

/// Queries, including newly opened store handles, must never reopen authority
/// history after initialization. Unrelated chat writes must not invalidate it.
#[tokio::test]
async fn control_state_reads_skip_history_after_business_writes_and_handle_reopen() {
    use crate::NetworkControlStore::NetworkControlStore;
    use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
    let host = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(host.clone()).initialize().await.unwrap();
    let control = NetworkControlStore::new(host.clone()).unwrap();
    control.bootstrapCurrentSpace().await.unwrap();
    control.admitMember("phone".into()).await.unwrap();
    let expected = control.currentState().unwrap();
    drop(control);

    let journal = SyncOperationStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
    let history = (1..=1000)
        .map(|sequence| {
            operationFromOrigin(
                "chat-peer",
                sequence,
                "message",
                &sequence.to_string(),
                "upsert",
                json!({"text": "x".repeat(1024)}),
            )
        })
        .collect::<Vec<_>>();
    journal.appendOperations(&history).await.unwrap();
    drop(journal);
    host.forbidControlHistoryReads.store(true, Ordering::SeqCst);
    for _ in 0..10 {
        let reopened = NetworkControlStore::new(host.clone()).unwrap();
        for _ in 0..100 {
            assert_eq!(reopened.currentState().unwrap(), expected);
            assert!(reopened
                .nodeHasCapability("phone", "runtime.execute", None)
                .unwrap());
            assert!(!reopened.nodeIsDisconnected("phone").unwrap());
        }
        assert_eq!(reopened.currentSpaceOperations().unwrap().len(), 2);
    }
}

fn controlTestCommand(
    template: &SyncOperation,
    sequence: i64,
    createdAt: i64,
    command: crate::NetworkControlStore::NetworkControlCommand,
) -> SyncOperation {
    use crate::NetworkControlStore::NetworkControlCommandRecord;
    let mut operation = template.clone();
    operation.opId = format!("{}:{sequence}", operation.originDeviceId);
    operation.sequence = sequence;
    operation.createdAt = createdAt;
    operation.entityId = format!("test-control-{sequence}");
    let mut record: NetworkControlCommandRecord =
        serde_json::from_value(template.payload.clone()).unwrap();
    record.commandId = operation.entityId.clone();
    record.command = command;
    operation.payload = serde_json::to_value(record).unwrap();
    operation
}

/// Replays legacy Spaces with the default and preserves unrelated policy values.
#[tokio::test]
async fn transaction_retention_policy_defaults_and_replays_valid_updates() {
    use crate::NetworkControlStore::NetworkControlStore;

    let policy = "sync.transactionRetentionDays";
    let host = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(host.clone()).initialize().await.unwrap();
    let store = NetworkControlStore::new(host).unwrap();
    let initial = store.bootstrapCurrentSpace().await.unwrap();
    assert_eq!(initial.transactionRetentionDays(), 7);
    let week = 604_800_000;
    assert_eq!(store.transaction_retention(2 * week - 1).unwrap(), Some((-1, true)));
    assert_eq!(store.transaction_retention(2 * week).unwrap(), Some((week - 1, true)));
    assert_eq!(store.transaction_retention(3 * week - 1).unwrap(), Some((week - 1, true)));
    assert_eq!(initial.policies[policy], "7");

    store.updatePolicy("display".into(), "off".into()).await.unwrap();
    let operations = store.currentSpaceOperations().unwrap();
    let legacy = store
        .validateSpacePolicy(&initial.spaceId, &operations)
        .unwrap();
    assert_eq!(legacy.transactionRetentionDays(), 7);
    assert_eq!(legacy.policies[policy], "7");
    assert_eq!(legacy.policies["display"], "off");

    store.updatePolicy(policy.into(), "14".into()).await.unwrap();
    let state = store.currentState().unwrap();
    assert_eq!(state.transactionRetentionDays(), 14);
    assert_eq!(store.transaction_retention(4 * week + 18).unwrap(), Some((2 * week - 1, true)));
    assert_eq!(state.policies[policy], "14");
    assert_eq!(state.policies["display"], "off");
    let operations = store.currentSpaceOperations().unwrap();
    assert_eq!(
        store.validateSpacePolicy(&state.spaceId, &operations).unwrap(),
        state
    );
}

/// Rejects invalid retention updates before append and during audited replay.
#[tokio::test]
async fn transaction_retention_policy_rejects_invalid_updates_locally_and_on_replay() {
    use crate::CoreSpaceStore::CoreSpaceStore;
    use crate::NetworkControlStore::{
        replayControlCommands, NetworkControlCommand, NetworkControlStore,
    };

    let policy = "sync.transactionRetentionDays";
    let host = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(host.clone()).initialize().await.unwrap();
    let store = NetworkControlStore::new(host.clone()).unwrap();
    store.bootstrapCurrentSpace().await.unwrap();
    let profile = CoreSpaceStore::new(host)
        .writeLocalDeviceProfile(
            "Test admin".into(),
            "test".into(),
            "test".into(),
            "test".into(),
            None,
        ).await
        .unwrap();
    let profiles = BTreeMap::from([(profile.nodeId.clone(), profile)]);
    let template = store.updatePolicy(policy.into(), "14".into()).await.unwrap();
    let operations = store.currentSpaceOperations().unwrap();
    let mut history = operations.clone();
    for (index, value) in ["0", "-1", "1.5", "days", "4294967296", " 2", "+2"]
        .into_iter()
        .enumerate()
    {
        let error = store.updatePolicy(policy.into(), value.into()).await.unwrap_err();
        assert!(error.starts_with(policy), "{value:?}: {error}");
        let offset = index as i64 + 1;
        history.push(controlTestCommand(
            &template,
            template.sequence + offset,
            template.createdAt + offset,
            NetworkControlCommand::PolicyUpdate {
                policyId: policy.into(),
                value: value.into(),
            },
        ));
    }
    assert_eq!(store.currentSpaceOperations().unwrap(), operations);
    let state = store.currentState().unwrap();
    let (replayed, audit) = replayControlCommands(&state.spaceId, &history, Some(&profiles)).unwrap();
    assert_eq!(replayed, state);
    assert_eq!(replayed.transactionRetentionDays(), 14);
    assert_eq!(audit.len(), history.len());
    assert!(audit[..operations.len()].iter().all(|record| record.accepted));
    assert!(audit[operations.len()..]
        .iter()
        .all(|record| !record.accepted && record.reason.starts_with(policy)));
}

/// State follows deterministic command order, including commands delivered late,
/// and is already maintained before the next query or duplicate delivery.
#[tokio::test]
async fn control_state_write_path_reorders_late_commands_and_survives_cold_reopen() {
    use crate::NetworkControlStore::{NetworkControlCommand, NetworkControlStore};
    use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
    let host = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(host.clone()).initialize().await.unwrap();
    let control = NetworkControlStore::new(host.clone()).unwrap();
    control.bootstrapCurrentSpace().await.unwrap();
    let template = control.admitMember("phone".into()).await.unwrap();
    let journal = SyncOperationStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
    let disconnect = controlTestCommand(
        &template,
        template.sequence + 1,
        template.createdAt + 100,
        NetworkControlCommand::DisconnectNode {
            nodeId: "phone".into(),
        },
    );
    journal.appendUnobservedOperation(&disconnect).await.unwrap();
    assert!(control.nodeIsDisconnected("phone").unwrap());
    let late = controlTestCommand(
        &template,
        template.sequence + 2,
        template.createdAt + 50,
        NetworkControlCommand::AdmitMember {
            nodeId: "phone".into(),
        },
    );
    journal.appendOperations(&[late.clone()]).await.unwrap();
    journal.appendUnobservedOperation(&late).await.unwrap();
    assert!(
        control.nodeIsDisconnected("phone").unwrap(),
        "late reconnect precedes the disconnect"
    );
    let reconnect = controlTestCommand(
        &template,
        template.sequence + 3,
        template.createdAt + 200,
        NetworkControlCommand::AdmitMember {
            nodeId: "phone".into(),
        },
    );
    journal.appendOperation(&reconnect).await.unwrap();
    let expected = control.currentState().unwrap();
    assert!(!expected.disconnectedNodeIds.contains("phone"));
    let operations = control.currentSpaceOperations().unwrap();
    assert_eq!(
        control
            .validateSpacePolicy(&expected.spaceId, &operations)
            .unwrap(),
        expected
    );

    // A different host identity over the durable bytes forces startup recovery,
    // rather than reusing the process-local state maintained above.
    let cold_host = Arc::new(host.as_ref().clone());
    let cold = NetworkControlStore::new(cold_host).unwrap();
    assert_eq!(cold.currentState().unwrap(), expected);
}

/// A failed receipt commit must not publish authority. Completing a pending-only
/// command removes it, while completing an archived command preserves its state.
#[tokio::test]
async fn control_state_tracks_atomic_receipts_and_pending_completion() {
    use crate::NetworkControlStore::{NetworkControlCommand, NetworkControlStore};
    use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
    let host = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(host.clone()).initialize().await.unwrap();
    let control = NetworkControlStore::new(host.clone()).unwrap();
    control.bootstrapCurrentSpace().await.unwrap();
    let template = control.admitMember("phone".into()).await.unwrap();
    let journal = SyncOperationStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
    let disconnect = controlTestCommand(
        &template,
        template.sequence + 1,
        template.createdAt + 1,
        NetworkControlCommand::DisconnectNode {
            nodeId: "phone".into(),
        },
    );
    let mut sql = host.openTransactionDatabase(&format!("{RUNTIME_SYNC_DIR_PATH}/transactions.sqlite")).unwrap();
    sql.executeBatch("CREATE TRIGGER reject_control_receive BEFORE INSERT ON originals BEGIN SELECT RAISE(ABORT,'receive failed'); END").unwrap();
    assert!(journal.receiveOperations(&[disconnect.clone()]).await.is_err());
    assert!(!control.nodeIsDisconnected("phone").unwrap());
    sql.executeBatch("DROP TRIGGER reject_control_receive").unwrap();
    journal.receiveOperations(&[disconnect.clone()]).await.unwrap();
    assert!(control.nodeIsDisconnected("phone").unwrap());
    journal.completeOperations(&[disconnect.clone()]).await.unwrap();
    assert!(!control.nodeIsDisconnected("phone").unwrap());

    let later = controlTestCommand(
        &template,
        template.sequence + 2,
        template.createdAt + 2,
        NetworkControlCommand::DisconnectNode {
            nodeId: "phone".into(),
        },
    );
    journal.receiveOperations(&[later.clone()]).await.unwrap();
    journal.appendUnobservedOperation(&later).await.unwrap();
    journal.completeOperations(&[later]).await.unwrap();
    assert!(control.nodeIsDisconnected("phone").unwrap());
}

/// Repair is a mutation too: removing a journal command must immediately update
/// the existing readers instead of leaving their authorization snapshot stale.
#[tokio::test]
async fn quarantining_legacy_files_preserves_committed_sql_authority() {
    use crate::NetworkControlStore::NetworkControlStore;
    use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
    let host = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(host.clone()).initialize().await.unwrap();
    let control = NetworkControlStore::new(host.clone()).unwrap();
    control.bootstrapCurrentSpace().await.unwrap();
    control.admitMember("phone".into()).await.unwrap();
    let disconnect = control.disconnectNode("phone".into()).await.unwrap();
    let journal = SyncOperationStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
    let path = journal.operationsPath(&disconnect.originDeviceId);
    host.writeBytes(&path, (serde_json::to_string(&disconnect).unwrap() + "\n").as_bytes()).unwrap();
    journal.quarantineOperationLines(&disconnect.originDeviceId, &[0]).await.unwrap();
    assert!(control.nodeIsDisconnected("phone").unwrap());
    assert!(control.currentSpaceOperations().unwrap().contains(&disconnect));
    journal.reloadNetworkControlState().unwrap();
    assert!(control.nodeIsDisconnected("phone").unwrap());
}

/// Shared read models must stay scoped to the host, even when both use the same
/// canonical paths, and the registry must never keep a storage host alive.
#[tokio::test]
async fn control_state_is_storage_scoped_without_retaining_hosts() {
    use crate::NetworkControlStore::NetworkControlStore;
    let first = Arc::new(MemoryStorageHost::default());
    let second = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(first.clone()).initialize().await.unwrap();
    let a = NetworkControlStore::new(first.clone()).unwrap();
    CoreNodeIdentityStore::new(second.clone()).initialize().await.unwrap();
    let b = NetworkControlStore::new(second.clone()).unwrap();
    a.bootstrapCurrentSpace().await.unwrap();
    b.bootstrapCurrentSpace().await.unwrap();
    a.admitMember("only-first".into()).await.unwrap();
    assert!(a
        .currentState()
        .unwrap()
        .memberNodeIds
        .contains("only-first"));
    assert!(!b
        .currentState()
        .unwrap()
        .memberNodeIds
        .contains("only-first"));
    // Verify the control registry's ownership independently of other store
    // registries: it must retain the model but only weakly reference its host.
    use crate::NetworkControlReadModel::{ControlReadModels, NetworkControlReadModel};
    let registryHost: Arc<dyn RuntimeStorageHost> = Arc::new(MemoryStorageHost::default());
    let weak = Arc::downgrade(&registryHost);
    let mut registry = ControlReadModels::default();
    registry.insert(
        &registryHost,
        "control",
        Arc::new(arc_swap::ArcSwap::from_pointee(NetworkControlReadModel::default())),
    );
    drop(registryHost);
    assert!(weak.upgrade().is_none());
}

/// The journal append can commit before a later metadata write fails. Readers
/// must follow the durable command rather than retain the pre-write authority.
#[tokio::test]
async fn control_state_follows_durable_append_when_clock_commit_fails() {
    use crate::NetworkControlStore::NetworkControlStore;
    let host = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(host.clone()).initialize().await.unwrap();
    let control = NetworkControlStore::new(host.clone()).unwrap();
    control.bootstrapCurrentSpace().await.unwrap();
    control.admitMember("phone".into()).await.unwrap();
    host.failAtomic.store(3, Ordering::SeqCst);
    assert!(control.disconnectNode("phone".into()).await.is_err());
    assert!(control.nodeIsDisconnected("phone").unwrap());
    host.failAtomic.store(0, Ordering::SeqCst);
    let cold = NetworkControlStore::new(Arc::new(host.as_ref().clone())).unwrap();
    assert_eq!(
        control.currentState().unwrap(),
        cold.currentState().unwrap()
    );
}

/// Concurrent durable arrivals and new query handles share one publication,
/// independently of arrival order or the lifetime of temporary stores.
#[tokio::test]
async fn concurrent_control_writes_publish_one_shared_state() {
    use crate::NetworkControlStore::NetworkControlStore;
    use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
    let host = Arc::new(MemoryStorageHost::default());
    CoreNodeIdentityStore::new(host.clone()).initialize().await.unwrap();
    let control = NetworkControlStore::new(host.clone()).unwrap();
    control.bootstrapCurrentSpace().await.unwrap();
    let template = control.admitMember("phone".into()).await.unwrap();
    /// Publishes and queries control commands on one worker thread.
    #[tokio::main(flavor = "current_thread")]
    async fn publish_on_worker(
        host: Arc<MemoryStorageHost>,
        template: SyncOperation,
        start: Arc<Barrier>,
        worker: i64,
    ) {
        let journal = SyncOperationStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
        start.wait().await;
        for index in 0..10 {
            let ordinal = worker * 10 + index + 1;
            let operation = controlTestCommand(
                &template,
                template.sequence + ordinal,
                template.createdAt + ordinal,
                crate::NetworkControlStore::NetworkControlCommand::PolicyUpdate {
                    policyId: "test.concurrent".into(),
                    value: ordinal.to_string(),
                },
            );
            journal.appendUnobservedOperation(&operation).await.unwrap();
            let query = NetworkControlStore::new(host.clone()).unwrap();
            assert!(query.currentState().unwrap().initialized);
        }
    }

    let start = Arc::new(Barrier::new(5));
    let mut writers = Vec::new();
    for worker in 0..4 {
        let host = host.clone();
        let template = template.clone();
        let start = start.clone();
        writers.push(tokio::task::spawn_blocking(move || {
            publish_on_worker(host, template, start, worker)
        }));
    }
    start.wait().await;
    for writer in writers {
        writer.await.unwrap();
    }
    let state = control.currentState().unwrap();
    assert_eq!(state.policies["test.concurrent"], "40");
    let commands = control.currentSpaceOperations().unwrap();
    assert_eq!(
        control
            .validateSpacePolicy(&state.spaceId, &commands)
            .unwrap(),
        state
    );
}

#[tokio::test]
async fn repeated_preference_snapshots_do_not_rewrite_prepared_files() {
    use crate::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore};
    let storage = Arc::new(MemoryStorageHost::default());
    let mut stores = Vec::with_capacity(20);
    for index in 0..20 {
        let path = format!("runtime/plugin_data/space/com.operit.test/{index}.preferences.json");
        let store = PreferencesDataStore::newWithStorage(storage.clone(), &path)
            .withSchema(1, |_, _| Ok(()));
        store.edit(|values| values.set(&stringPreferencesKey("value"), json!(index))).await.unwrap();
        stores.push(store);
    }
    let mut snapshots = Vec::with_capacity(stores.len());
    for store in &stores {
        snapshots.push(store.syncSnapshot().await.unwrap());
    }
    let writes = storage.writeCount();
    for _ in 0..5 {
        for (store, expected) in stores.iter().zip(&snapshots) {
            assert_eq!(store.syncSnapshot().await.unwrap(), *expected);
        }
    }
    assert_eq!(storage.writeCount(), writes, "100 unchanged snapshots must perform zero file writes");
    let upgraded = stores[0].clone().withSchema(2, |_, values| {
        values.set(&stringPreferencesKey("upgraded"), json!(true));
        Ok(())
    });
    assert!(!upgraded.isSyncPrepared().await.unwrap());
    assert_eq!(upgraded.syncSnapshot().await.unwrap().data.values["upgraded"], json!(true));
    assert!(upgraded.isSyncPrepared().await.unwrap());
    assert!(storage.writeCount() > writes, "a real format migration must still be persisted");
}

#[tokio::test]
async fn preference_replay_reads_only_its_completed_sql_target() {
    let storage = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(storage, "runtime/sync");
    let path = "runtime/plugin_data/space/com.operit.test/selected.preferences.json";
    let make = |sequence, path: &str| {
        let mut op = operationFromOrigin("peer", sequence, "preference", &serde_json::to_string(&(path, "value")).unwrap(),
            "set", json!({"storagePath":path,"key":"value","value":sequence,"encrypted":false,"formatVersion":1}));
        op.domain = "preferences".into();
        op
    };
    let selected = make(1, path);
    let mut completed = vec![selected.clone()];
    completed.extend((2..1002).map(|sequence| make(sequence, "runtime/plugin_data/space/com.operit.test/other.preferences.json")));
    store.appendOperations(&completed).await.unwrap();
    let pending = make(1002, path);
    store.receiveOperations(std::slice::from_ref(&pending)).await.unwrap();
    // The merge index requires JSON. A scalar still fails immutable header decoding
    // if replay scans any of the unrelated owners.
    store.withJournal(|journal| journal.transaction(|tx| {
        tx.execute("UPDATE originals SET header='false' WHERE target<>?1", vec![operit_host_api::SqliteValue::Text(path.into())])?;
        Ok(())
    })).await.unwrap();
    assert!(store.withJournal(|journal| journal.headers(None)).await.is_err());
    for _ in 0..3 {
        assert_eq!(store.archivedPreferenceHistory(path).await.unwrap(), vec![selected.clone()]);
    }
    store.completeOperations(std::slice::from_ref(&pending)).await.unwrap();
    assert_eq!(store.archivedPreferenceHistory(path).await.unwrap(), vec![selected, pending]);
}

#[tokio::test]
async fn empty_preference_preparation_only_initializes_requested_owners() {
    use crate::{PreferenceMerge::{self, PreferenceMergeSchema, PreferenceMergeStore},
        PreferencesDataStore::{stringPreferencesKey, CoreNodeStateStore, PreferencesDataStore}};
    let storage = Arc::new(MemoryStorageHost::default());
    let other = "runtime/plugin_data/space/com.operit.test/existing.preferences.json";
    CoreNodeStateStore::newWithStorage(storage.clone(), other)
        .edit(|values| values.set(&stringPreferencesKey("value"), json!("existing"))).await.unwrap();
    let path = "runtime/config/preferences/requested.preferences.json";
    CoreNodeStateStore::newWithStorage(storage.clone(), path)
        .edit(|values| values.set(&stringPreferencesKey("value"), json!("requested"))).await.unwrap();
    let schema = PreferenceMergeSchema { stores: vec![PreferenceMergeStore::values(path, false,
        |storage, path| PreferencesDataStore::newWithStorage(storage, path))] };
    let outcomes = PreferenceMerge::applyIndependentOperations(storage.clone(), &schema, &[], &[], |_, _| true).await;
    assert!(outcomes.iter().all(|o| o.paths == BTreeSet::from([path.into()]) && o.result.is_ok()));
    assert!(PreferencesDataStore::newWithStorage(storage.clone(), path).isSyncPrepared().await.unwrap());
    assert!(!PreferencesDataStore::newWithStorage(storage.clone(), other).isSyncPrepared().await.unwrap());
    let history = SyncOperationStore::new(storage.clone(), "runtime/sync").preferenceHistory().await.unwrap();
    assert!(!history.is_empty());
    assert!(history.iter().all(|op| crate::PreferencesDataStore::PreferencesSyncedEntry::operationPath(op).unwrap() == path));
    let writes = storage.writeCount();
    assert!(PreferenceMerge::applyIndependentOperations(storage.clone(), &schema, &[], &[], |_, _| true).await.is_empty());
    assert_eq!(storage.writeCount(), writes);
}

/// Run explicitly to compare the previous all-header scan with indexed owner replay.
#[tokio::test]
#[ignore = "manual history query benchmark"]
async fn benchmark_preference_owner_history_queries() {
    let store = SyncOperationStore::new(Arc::new(MemoryStorageHost::default()), "runtime/sync");
    let paths: Vec<_> = (0..45).map(|i| format!("runtime/plugin_data/space/com.operit.test/{i}.preferences.json")).collect();
    let operations: Vec<_> = (1..=15_389).map(|sequence| {
        let path = &paths[sequence as usize % paths.len()];
        let mut op = operationFromOrigin("peer", sequence, "preference", &serde_json::to_string(&(path, "value")).unwrap(),
            "set", json!({"storagePath":path,"key":"value","value":"x".repeat(256),"encrypted":false,"formatVersion":1}));
        op.domain = "preferences".into();
        op
    }).collect();
    store.appendOperations(&operations).await.unwrap();
    let start = std::time::Instant::now();
    let mut previous: Vec<Vec<SyncOperation>> = Vec::with_capacity(paths.len());
    for path in &paths {
        let headers = store.withJournal(|journal| journal.headers(Some(false))).await.unwrap();
        previous.push(headers.into_iter()
            .filter(|header| header.route.storage_path.as_deref() == Some(path))
            .map(|header| store.original(&header.op_id).unwrap()).collect());
    }
    let before = start.elapsed();
    let start = std::time::Instant::now();
    let mut indexed = Vec::with_capacity(paths.len());
    for path in &paths {
        indexed.push(store.archivedPreferenceHistory(path).await.unwrap());
    }
    let after = start.elapsed();
    assert_eq!(indexed, previous);
    eprintln!("history replay: {} originals / {} owners; all-header scan={before:?}, indexed={after:?}, speedup={:.2}x",
        operations.len(), paths.len(), before.as_secs_f64() / after.as_secs_f64());
}

#[tokio::test]
async fn empty_preference_preparation_replays_explicit_history_for_a_prepared_dynamic_owner() {
    use crate::{PreferenceMerge::{self, PreferenceMergeSchema},
        PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore}};
    let source = Arc::new(MemoryStorageHost::default());
    let target = Arc::new(MemoryStorageHost::default());
    let path = "runtime/plugin_data/space/com.operit.test/history.preferences.json";
    let remote = PreferencesDataStore::newWithStorage(source.clone(), path);
    remote.edit(|values| values.set(&stringPreferencesKey("remote"), json!(true))).await.unwrap();
    let history = SyncOperationStore::new(source, "runtime/sync").preferenceHistory().await.unwrap();
    let local = PreferencesDataStore::newWithStorage(target.clone(), path);
    local.prepareSync().await.unwrap();
    // A caller explicitly supplying history still requests replay, even without incoming work.
    let outcomes = PreferenceMerge::applyIndependentOperations(target, &PreferenceMergeSchema::default(), &history, &[], |_, _| true).await;
    assert_eq!(outcomes.len(), 1);
    assert!(outcomes[0].result.is_ok(), "{:?}", outcomes[0].result);
    assert_eq!(local.data().await.unwrap().get(&stringPreferencesKey("remote")), Some(&json!(true)));
}

/// A recoverable file intent owns its ID before publication in the journal.
#[tokio::test]
async fn direct_allocator_skips_reserved_preference_id() {
    let host = Arc::new(MemoryStorageHost::default());
    let journal = SyncOperationStore::new(host, "runtime/sync");
    let mutation = || NewSyncOperation {
        domain: "preferences".into(), entityType: "allocator-test".into(), entityId: "allocator-test".into(),
        operation: "set".into(), semantics: SyncOperationSemantics::EntityState, payload: json!({}),
    };
    let reserved = journal.withJournal(|j|j.reserve("allocator-test:preferences", mutation())).await.unwrap();
    let direct = journal.appendLocalOperation("allocator-test:preferences", mutation()).await.unwrap();
    assert_eq!(reserved.sequence, 1);
    assert_eq!(direct.sequence, 2);
    let next = journal.withJournal(|j|j.reserve("allocator-test:preferences", mutation())).await.unwrap();
    assert_eq!(next.sequence, 3);
}

/// Blob fingerprints and header checks must also work in builds without SQL owner features.
#[tokio::test]
async fn initialization_blob_identity_and_header_checks_are_shared_by_lightweight_builds() {
    let host=Arc::new(MemoryStorageHost::default());
    let store=SyncOperationStore::new(host.clone(),"blob-compat");
    let mut original=operation(1,"initialization","runtime/config/test.json","initialize",SyncOperationSemantics::Transaction,json!({"data":"中文\\\""}));
    original.domain = "journal_test".into();
    let bytes=serde_json::to_vec(&original).unwrap();
    let hash=crate::Transaction::digest(&original).unwrap();
    host.writeBytes(&format!("blob-compat/blobs/{hash}"),&bytes).unwrap();
    let wire=original.with_payload(json!({"transactionBlob":{"contentHash":hash,"size":bytes.len()}}));
    assert_eq!(crate::Transaction::operation_digest(&original).unwrap(),crate::Transaction::operation_digest(&wire).unwrap());
    let mut forged=wire.clone();forged.entityId="runtime/other.json".into();
    assert!(store.receiveOperations(&[forged]).await.is_err());
    store.receiveOperations(&[wire.clone()]).await.unwrap();
    assert_eq!(store.pendingOperations().await.unwrap(),vec![wire]);
}

/// A failed unlink does not roll back an imported ledger; the next open retries cleanup.
#[tokio::test]
async fn legacy_cleanup_retries_after_a_committed_import() {
    let host = Arc::new(MemoryStorageHost::default());
    let root = "legacy-cleanup-retry";
    let path = format!("{root}/operations/old.jsonl");
    let operation = SyncOperation { opId: "old:1".into(), originDeviceId: "old".into(), sequence: 1,
        domain: "preferences".into(), entityType: "preference".into(), entityId: "test".into(),
        operation: "set".into(), semantics: SyncOperationSemantics::Transaction,
        payload: json!({}), createdAt: 1, schemaVersion: 1 };
    host.writeBytes(&path, &serde_json::to_vec(&operation).unwrap()).unwrap();
    host.failDelete.store(1, Ordering::SeqCst);
    {
        let store = SyncOperationStore::new(host.clone(), root);
        assert_eq!(store.operationsSince(&SyncClock::empty(), &[], 10).await.unwrap(), vec![operation.clone()]);
        assert!(host.exists(&path).unwrap());
    }
    let store = SyncOperationStore::new(host.clone(), root);
    assert_eq!(store.operationsSince(&SyncClock::empty(), &[], 10).await.unwrap(), vec![operation]);
    assert!(!host.exists(&path).unwrap());
}

/// Upgrade cleanup also runs when an older release already committed the SQL import.
#[tokio::test]
async fn already_migrated_journal_deletes_leftovers_without_reimporting() {
    let host = Arc::new(MemoryStorageHost::default());
    let root = "already-migrated";
    SyncOperationStore::new(host.clone(), root).receipt().await.unwrap();
    let paths = ["operations/old.jsonl", "operations/old.jsonl.quarantine", "pending/old.json", "receive_state.json", "devices.json", "preference_outboxes.json"];
    for path in paths { host.writeBytes(&format!("{root}/{path}"), b"obsolete bytes must not be decoded").unwrap(); }
    let store = SyncOperationStore::new(host.clone(), root);
    assert!(store.operationsSince(&SyncClock::empty(), &[], 10).await.unwrap().is_empty());
    assert!(paths.iter().all(|path| !host.exists(&format!("{root}/{path}")).unwrap()));
}


#[test]
fn owned_wire_envelope_preserves_fields_and_moves_large_payloads() {
    let original = operation(1, "chat", "probe", "upsert", SyncOperationSemantics::Transaction,
        json!({"text":"x".repeat(1024 * 1024),"nested":[null,true,1,-2,1.5]}));
    let expected = serde_json::to_value(&original).unwrap();
    let pointer = original.payload["text"].as_str().unwrap().as_ptr();
    let moved = original.intoValue().unwrap();
    assert_eq!(moved, expected);
    assert_eq!(moved["payload"]["text"].as_str().unwrap().as_ptr(), pointer);
}

#[cfg(not(feature = "sqlite-journal"))]
#[tokio::test]
async fn endpoint_build_refuses_sql_journals_without_opening_or_mutating_storage() {
    let storage = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(storage.clone(), "runtime/sync");
    assert!(store.receipt().await.unwrap_err().to_string().contains("sqlite-journal feature"));
    let mut item = operation(1, "preferences", "probe", "set", SyncOperationSemantics::Transaction, json!({}));
    item.payload = json!({"encrypted": true, "value": "invalid ciphertext"});
    assert!(store.appendUnobservedOperations(&[item.clone()]).await.unwrap_err().to_string().contains("sqlite-journal feature"));
    assert!(store.receiveOperations(&[item.clone()]).await.unwrap_err().to_string().contains("sqlite-journal feature"));
    assert!(store.recoverAppendedOperation(&item).await.unwrap_err().to_string().contains("sqlite-journal feature"));
    assert_eq!(storage.writeCount(), 0);
}


/// Cross-source prerequisites and sparse acknowledgements determine each batched journal page.
#[tokio::test]
async fn journal_export_merges_sparse_pages_in_global_order() {
    let store = SyncOperationStore::new(Arc::new(MemoryStorageHost::default()), "runtime/cached-export");
    let make = |origin: &str, sequence, time| {
        let mut op = operation(sequence, "transaction", "test", "commit", SyncOperationSemantics::Transaction, json!(sequence));
        op.opId = format!("{origin}:{sequence}");
        op.originDeviceId = origin.into();
        op.createdAt = time;
        op.domain = "usage_statistics".into();
        op
    };
    let first = make("a", 1, 100);
    let known = make("a", 2, 1);
    let last = make("a", 3, 2);
    let other = make("b", 1, 50);
    let originals = vec![last.clone(), known, other.clone(), first.clone()];
    store.appendUnobservedOperations(&originals).await.unwrap();
    let mut receipt = SyncReceipt::default();
    receipt.observe("a", 2);
    let mut initialization = make("sql", 1, 200);
    initialization.domain = "chat".into();
    initialization.entityType = "initialization".into();
    initialization.operation = "initialize".into();
    let mut plan = store.planOperationsSinceWithInventory(&receipt, &["usage_statistics".into()], 2, None).await.unwrap();
    plan.push(PlannedSyncOperation::ready(initialization.clone()));
    let (page, errors) = readPlannedSyncOperations(plan, 2, usize::MAX, async |op| Ok(op)).await.unwrap();
    assert!(errors.is_empty());
    assert_eq!(page, vec![initialization, other]);

    receipt.observe("b", 1);
    assert_eq!(store.operationsSince(&receipt, &["usage_statistics".into()], 2).await.unwrap(), vec![first.clone(), last]);
    let inserted = make("c", 1, 40);
    store.appendUnobservedOperations(std::slice::from_ref(&inserted)).await.unwrap();
    let page = store.operationsSinceWithInventory(&receipt, &["usage_statistics".into()], 2, 1, None, None).await.unwrap();
    assert_eq!(page, vec![inserted]);
}

/// A complete binding inventory includes every durable identity, including superseded revisions.
#[tokio::test]
async fn binding_inventory_does_not_peel_one_revision_per_sync_pass() {
    let store = SyncOperationStore::new(Arc::new(MemoryStorageHost::default()), "runtime/binding-inventory");
    let history = (1..=6).map(|sequence| {
        let mut op = operation(sequence, "binding", "same", "upsert", SyncOperationSemantics::EntityState, json!(sequence));
        op.domain = "binding".into();
        op
    }).collect::<Vec<_>>();
    store.appendUnobservedOperations(&history).await.unwrap();
    let mut receipt = SyncReceipt::default();
    receipt.observe(&history[1].originDeviceId, 2);
    let mut inventory = BTreeSet::new();
    let plan = store.planOperationsSinceWithInventory(&receipt, &["binding".into()], 10, Some(&mut inventory)).await.unwrap();
    let (page, errors) = readPlannedSyncOperations(plan, 10, usize::MAX, async |op| Ok(op)).await.unwrap();
    assert!(errors.is_empty());
    assert_eq!(inventory.len(), 5);
    assert_eq!(page.iter().map(|op| op.sequence).collect::<Vec<_>>(), [1, 3, 4, 5, 6]);
}

/// Queued writers yield, merge different origins and never lower a durable floor.
#[tokio::test]
async fn queued_export_floors_preserve_every_origin() {
    let host = Arc::new(MemoryStorageHost::default());
    let store = SyncOperationStore::new(host.clone(), "queued-floors");
    {
        let guard = store.sharedState.exportWrite.lock().await;
        let first = store.setExportFloor("first", 9);
        tokio::pin!(first);
        tokio::select! {
            biased;
            result = &mut first => panic!("writer bypassed the queue: {result:?}"),
            _ = std::future::ready(()) => {}
        }
        drop(guard);
        let (a, b) = tokio::join!(first, store.setExportFloor("second", 7));
        a.unwrap();
        b.unwrap();
    }
    store.setExportFloor("first", 3).await.unwrap();
    drop(store);
    let reopened = SyncOperationStore::new(host, "queued-floors");
    assert_eq!(reopened.exportFloorFor("first").unwrap(), 9);
    assert_eq!(reopened.exportFloorFor("second").unwrap(), 7);
}

/// Control projection may check journal presence while the connection is in use.
#[tokio::test]
async fn journal_presence_during_transaction_does_not_reacquire_connection() {
    let store = SyncOperationStore::new(Arc::new(MemoryStorageHost::default()), "journal-presence");
    assert!(!store.hasTransactionJournal().unwrap());
    store.withJournal(|_| {
        assert!(store.hasTransactionJournal()?);
        Ok(())
    }).await.unwrap();
}

/// A blocked delivery yields before SQL publication. Cancellation cannot consume a turn.
#[tokio::test]
async fn delivery_waits_asynchronously_for_journal_writer() {
    let store = SyncOperationStore::new(Arc::new(MemoryStorageHost::default()), "journal-wait");
    let mut page = [operation(101, "message", "first", "upsert", SyncOperationSemantics::EntityState, json!(1))];
    page[0].domain = "journal_test".into();
    let mut receive = Box::pin(store.receiveOperations(&page));
    store.withJournal(|journal| {
        let mut cancelled = Box::pin(store.receiveOperations(&page));
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        use std::future::Future;
        assert!(cancelled.as_mut().poll(&mut cx).is_pending());
        drop(cancelled);
        assert!(receive.as_mut().poll(&mut cx).is_pending());
        assert!(journal.pending_ids()?.is_empty());
        Ok(())
    }).await.unwrap();
    let pending = receive.await.unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].opId, page[0].opId);
    let mut complete = Box::pin(store.completeOperations(&pending));
    store.withJournal(|_| {
        use std::future::Future;
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(complete.as_mut().poll(&mut cx).is_pending());
        Ok(())
    }).await.unwrap();
    complete.await.unwrap();
    assert!(store.pendingOperationIds().await.unwrap().is_empty());
}
