use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use operit_host_api::RuntimeStorageHost;
use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
use serde::{Deserialize, Serialize};

use crate::CoreNodeIdentityStore::CoreNodeIdentityStore;
use crate::SyncOperationStore::{
    NewSyncOperation, SyncOperation, SyncOperationOrder, SyncOperationSemantics,
    SyncOperationStore, syncEntityVersionKey,
};

/// Synchronization domain containing opaque CoreNode Binding records.
pub const BINDING_SYNC_DOMAIN: &str = "binding";
const BINDING_SYNC_ENTITY_TYPE: &str = "binding";

static CORE_NODE_BINDING_SHARED_STATES: arc_swap::ArcSwapOption<
    HashMap<CoreNodeBindingRegistryKey, Arc<CoreNodeBindingSharedState>>,
> = arc_swap::ArcSwapOption::const_empty();

/// Holds one Binding cache shared by every store over the same storage host.
struct CoreNodeBindingSharedState {
    records: arc_swap::ArcSwapOption<BTreeMap<String, Arc<CoreNodeBindingCommit>>>,
}

/// Identifies one process-local Binding cache by storage host and sync root.
#[derive(Clone)]
struct CoreNodeBindingRegistryKey {
    storageHost: Arc<dyn RuntimeStorageHost>,
    rootPath: String,
}

impl PartialEq for CoreNodeBindingRegistryKey {
    /// Compares registry keys by host identity and synchronization root.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.storageHost, &other.storageHost) && self.rootPath == other.rootPath
    }
}

impl Eq for CoreNodeBindingRegistryKey {}

impl Hash for CoreNodeBindingRegistryKey {
    /// Hashes registry keys by host identity and synchronization root.
    fn hash<H: Hasher>(&self, state: &mut H) {
        (Arc::as_ptr(&self.storageHost) as *const () as usize).hash(state);
        self.rootPath.hash(state);
    }
}

/// Returns the cache shared by stores over one storage host and synchronization root.
#[allow(non_snake_case)]
fn coreNodeBindingSharedState(
    storageHost: &Arc<dyn RuntimeStorageHost>,
) -> Arc<CoreNodeBindingSharedState> {
    let key = CoreNodeBindingRegistryKey {
        storageHost: Arc::clone(storageHost),
        rootPath: RUNTIME_SYNC_DIR_PATH.to_string(),
    };
    let current = CORE_NODE_BINDING_SHARED_STATES.load();
    if let Some(state) = current.as_deref().and_then(|states| states.get(&key)) {
        return state.clone();
    }
    drop(current);
    let state = Arc::new(CoreNodeBindingSharedState {
        records: arc_swap::ArcSwapOption::const_empty(),
    });
    let previous = CORE_NODE_BINDING_SHARED_STATES.rcu(|current| {
        if current.as_deref().is_some_and(|states| states.contains_key(&key)) {
            return current.clone();
        }
        let mut states = current.as_deref().cloned().unwrap_or_default();
        states.insert(key.clone(), state.clone());
        Some(Arc::new(states))
    });
    match previous.as_deref().and_then(|states| states.get(&key)) {
        Some(existing) => existing.clone(),
        None => state,
    }
}

/// Stores the CoreNode selected by one opaque Binding key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoreNodeBindingRecord {
    pub key: String,
    pub nodeId: String,
    pub generation: i64,
}

/// Reports one committed Binding change and the operation that persists it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CoreNodeBindingCommit {
    pub binding: CoreNodeBindingRecord,
    pub operation: SyncOperation,
}

/// Provides persistent opaque Binding records backed by the common Space operation log.
#[derive(Clone)]
pub struct CoreNodeBindingStore {
    syncOperationStore: SyncOperationStore,
    localNodeId: String,
    sharedState: Arc<CoreNodeBindingSharedState>,
}

impl CoreNodeBindingStore {
    /// Opens the Binding store over one CoreNode runtime storage capability.
    pub async fn new(storageHost: Arc<dyn RuntimeStorageHost>) -> Result<Self, String> {
        let localNodeId = CoreNodeIdentityStore::new(storageHost.clone())
            .initialize().await?
            .nodeId;
        let sharedState = coreNodeBindingSharedState(&storageHost);
        let store = Self {
            syncOperationStore: SyncOperationStore::new(storageHost, RUNTIME_SYNC_DIR_PATH),
            localNodeId,
            sharedState,
        };
        store.prepareRouting().await?;
        Ok(store)
    }

    /// Reads the current CoreNode selection for one opaque Binding key.
    pub fn binding(&self, key: &str) -> Result<CoreNodeBindingRecord, String> {
        self.bindingOptional(key)?
            .ok_or_else(|| format!("Binding does not exist: {key}"))
    }

    /// Initializes the routing snapshot from the journal.
    pub async fn prepareRouting(&self) -> Result<(), String> {
        self.ensureRecords().await
    }

    /// Reads the latest published commit without waiting for an in-progress journal write.
    pub fn bindingOptional(&self, key: &str) -> Result<Option<CoreNodeBindingRecord>, String> {
        self.bindingRecord(key)
    }

    /// Reports whether one opaque Binding key has a persisted current record.
    pub fn contains(&self, key: &str) -> Result<bool, String> {
        Ok(self.bindingOptional(key)?.is_some())
    }

    /// Creates the initial Binding for one newly created business key.
    pub async fn create(&self, key: &str, nodeId: &str) -> Result<CoreNodeBindingCommit, String> {
        let commit = self.prepareCreation(key, nodeId).await?;
        self.publishSelection(commit).await
    }

    /// Reserve the binding and its journal sequence without publishing before the last batch.
    pub(crate) async fn prepareLocalCreation<'a>(&'a self, key: &'a str)
        -> Result<Box<dyn FnOnce() -> Result<CoreNodeBindingCommit, String> + Send>, String> {
        self.prepareCreation(key, &self.localNodeId).await
    }

    /// Recheck uniqueness under the same writer that publishes the new selection.
    async fn prepareCreation<'a>(&'a self, key: &'a str, nodeId: &'a str)
        -> Result<Box<dyn FnOnce() -> Result<CoreNodeBindingCommit, String> + Send>, String> {
        validateBindingKey(key)?;
        validateBindingNodeId(nodeId)?;
        self.prepareSelection(move || {
            if self.bindingRecord(key)?.is_some() {
                return Err(format!("Binding already exists: {key}"));
            }
            Ok(CoreNodeBindingRecord { key: key.into(), nodeId: nodeId.into(), generation: 1 })
        }).await
    }

    /// Creates one Binding that selects the local CoreNode as its initial target.
    #[allow(non_snake_case)]
    pub async fn createLocal(&self, key: &str) -> Result<CoreNodeBindingCommit, String> {
        self.create(key, &self.localNodeId).await
    }

    /// Moves bindings owned by a replaced local identity to this node during startup.
    pub async fn replaceLocalIdentity(&self, previousNodeId: &str) -> Result<(), String> {
        self.ensureRecords().await?;
        let snapshot = self.sharedState.records.load_full().ok_or("Binding snapshot not initialized")?;
        for entry in snapshot.values().filter(|entry| entry.binding.nodeId == previousNodeId) {
            self.compareAndSet(&entry.binding.key, previousNodeId, &self.localNodeId).await?;
        }
        Ok(())
    }

    /// Retires a key even when its Binding has not arrived, without requiring its execution node.
    pub async fn delete(&self, key: &str) -> Result<(), String> {
        validateBindingKey(key)?;
        self.ensureRecords().await?;
        let store = self.clone();
        let deleted = key.to_owned();
        self.syncOperationStore.commitLocalOperation(&self.localNodeId, false,
            || Ok((bindingChange(key, "delete", serde_json::Value::Null), ())),
            move |_, ()| store.updateRecords(|records| { records.remove(&deleted); }),
        ).await.map_err(|error| error.to_string())?;
        Ok(())
    }

    /// Atomically changes one Binding when the expected node remains selected.
    #[allow(non_snake_case)]
    pub async fn compareAndSet(
        &self,
        key: &str,
        expectedNodeId: &str,
        targetNodeId: &str,
    ) -> Result<CoreNodeBindingCommit, String> {
        validateBindingKey(key)?;
        validateBindingNodeId(expectedNodeId)?;
        validateBindingNodeId(targetNodeId)?;
        self.ensureRecords().await?;
        let checked = || {
            let current = self.sharedState.records.load().as_ref().and_then(|records| records.get(key)).cloned()
                .ok_or_else(|| format!("Binding does not exist: {key}"))?;
            if current.binding.nodeId != expectedNodeId {
                return Err(format!("Binding conflict for {key}: expected {expectedNodeId}, actual {}", current.binding.nodeId));
            }
            Ok(current)
        };
        if expectedNodeId == targetNodeId { return Ok((*checked()?).clone()); }
        let commit = self.prepareSelection(|| Ok(CoreNodeBindingRecord {
            key: key.into(), nodeId: targetNodeId.into(), generation: checked()?.binding.generation.checked_add(1).ok_or("Binding generation overflow")?,
        })).await?;
        self.publishSelection(commit).await
    }

    /// Submit a standalone binding commit with the same writer reservation as a streamed import.
    async fn publishSelection(&self, commit: impl FnOnce() -> Result<CoreNodeBindingCommit, String> + Send + 'static) -> Result<CoreNodeBindingCommit, String> {
        crate::RuntimeStorageHost::storageOperation(self.syncOperationStore.storageHost.as_ref(), "sync.binding.commit", commit).await.map_err(|e| e.to_string())?
    }

    /// Observes a received Binding batch without acknowledging owner application.
    /// The journal retains originals and pending flags; per-owner replay reuses this clock.
    /// Invalid records remain pending so their own owner reports the validation error.
    #[allow(non_snake_case)]
    pub async fn prepareSyncedOperations(&self, operations: &[SyncOperation]) -> Result<(), String> {
        self.syncOperationStore.observeOperations(operations.iter()
            .filter(|operation| validateBindingOperation(operation).is_ok())).await.map_err(|error|error.to_string())
    }

    /// Applies the valid prefix of each ordered Binding owner using its durably received originals.
    /// The transaction kernel acknowledges successful owners after the version commit.
    #[allow(non_snake_case)]
    pub async fn applyReceivedOperations(
        &self,
        owners: BTreeMap<String, Vec<SyncOperation>>,
    ) -> Result<BTreeMap<String, Result<(), String>>, String> {
        let mut outcomes = BTreeMap::new();
        let mut operations = Vec::new();
        let mut bindings = Vec::new();
        for (owner, batch) in owners {
            let outcome = batch.into_iter().try_for_each(|operation| {
                bindings.push(validateBindingOperation(&operation)?);
                operations.push(operation);
                Ok(())
            });
            outcomes.insert(owner, outcome);
        }
        if operations.is_empty() {
            return Ok(outcomes);
        }

        self.ensureRecords().await?;
        self.syncOperationStore.ensureEntityVersions().await.map_err(|error| error.to_string())?;
        self.syncOperationStore.observeOperations(&operations).await.map_err(|error| error.to_string())?;
        self.commitReceived(operations, bindings, false, false).await?;
        Ok(outcomes)
    }

    /// Applies one synchronized Binding operation without creating another local operation.
    #[allow(non_snake_case)]
    pub async fn applySyncedOperation(&self, operation: &SyncOperation) -> Result<(), String> {
        self.applyOperation(operation, false, true).await
    }

    /// Applies one Space bootstrap Binding operation without local conflict filtering.
    #[allow(non_snake_case)]
    pub async fn applyBootstrapOperation(&self, operation: &SyncOperation) -> Result<(), String> {
        self.applyOperation(operation, true, true).await
    }

    /// Applies one directly transported operation without advancing persistence clocks.
    pub async fn applyImmediateOperation(&self, operation: &SyncOperation) -> Result<(), String> {
        self.applyOperation(operation, false, false).await
    }

    /// Commit the original and its conflict decision together before notifying listeners.
    async fn applyOperation(&self, operation: &SyncOperation, bootstrap: bool, observe: bool) -> Result<(), String> {
        let binding = validateBindingOperation(operation)?;
        self.ensureRecords().await?;
        self.syncOperationStore.ensureEntityVersions().await.map_err(|error| error.to_string())?;
        let operations = std::slice::from_ref(operation);
        self.commitReceived(vec![operation.clone()], vec![binding], true, bootstrap).await?;
        if observe { self.syncOperationStore.observeOperations(operations).await.map_err(|error| error.to_string())?; }
        crate::SyncOperationStore::publishSyncMutation();
        Ok(())
    }

    /// Received batches already have pending originals. Direct transport must insert its own.
    async fn commitReceived(&self, operations: Vec<SyncOperation>, bindings: Vec<Option<CoreNodeBindingRecord>>,
        insertOriginal: bool, bootstrap: bool) -> Result<(), String> {
        use crate::Transaction::Journal;
        let store = self.clone();
        self.syncOperationStore.writeJournal(move |journal| {
            let accepted = journal.transaction(|tx| {
                let mut accepted = Vec::new();
                for (op, binding) in operations.into_iter().zip(bindings) {
                    if insertOriginal {
                        Journal::put(tx, &op, &op, false, |content, fingerprint| {
                            store.syncOperationStore.canonicalStoredFingerprint(content, fingerprint)
                        })?;
                    }
                    if Journal::advance_entity_version(tx, &syncEntityVersionKey(&op)?, &bindingOperationOrder(&op), bootstrap)? {
                        accepted.push((op, binding));
                    }
                }
                Ok(accepted)
            })?;
            if !accepted.is_empty() {
                store.updateRecords(|records| {
                    for (op, binding) in accepted {
                        updateBindingRecords(records, op, binding);
                    }
                });
            }
            Ok(())
        }).await.map_err(|error| error.to_string())
    }

    /// Publishes the initial snapshot only if no reader or writer already installed one.
    async fn ensureRecords(&self) -> Result<(), String> {
        if self.sharedState.records.load().is_none() {
            let records = Arc::new(self.materializeBindingRecords().await?);
            let _ = self.sharedState.records.compare_and_swap(&None::<Arc<_>>, Some(records));
        }
        Ok(())
    }

    /// Looks up one record in the immutable routing snapshot.
    fn bindingRecord(&self, key: &str) -> Result<Option<CoreNodeBindingRecord>, String> {
        let snapshot = self.sharedState.records.load();
        let records = snapshot.as_ref().ok_or("Binding snapshot not initialized")?;
        Ok(records.get(key).map(|entry| entry.binding.clone()))
    }

    /// Enumerate live owners without exposing retired records or chat identifiers.
    pub async fn bindingOwners(&self) -> Result<std::collections::BTreeSet<String>, String> {
        Ok(self.materializeBindingRecords().await?.into_values().map(|record| record.binding.nodeId.clone()).collect())
    }

    /// Materializes every current Binding from the common synchronization log.
    async fn materializeBindingRecords(&self) -> Result<BTreeMap<String, Arc<CoreNodeBindingCommit>>, String> {
        let mut latest = BTreeMap::<String, SyncOperation>::new();
        for operation in self.bindingOperations().await? {
            if latest.get(&operation.entityId).is_none_or(|old| bindingOperationOrder(&operation) > bindingOperationOrder(old)) {
                latest.insert(operation.entityId.clone(), operation);
            }
        }
        let mut records = BTreeMap::new();
        for operation in latest.into_values() {
            let binding = validateBindingOperation(&operation)?;
            updateBindingRecords(&mut records, operation, binding);
        }
        Ok(records)
    }

    /// Reads originals and entity versions in one writer turn before kernel acknowledgment can change them.
    async fn bindingOperations(&self) -> Result<Vec<SyncOperation>, String> {
        let mut applied = self.syncOperationStore.writeJournal(move |journal| {
            let mut applied = journal.operations_with_status(0, Some(BINDING_SYNC_DOMAIN))?;
            let pending = journal.operations_with_status(1, Some(BINDING_SYNC_DOMAIN))?;
            if pending.is_empty() {
                return Ok(applied);
            }
            // Entity versions use the same JSON tuple key as SyncOperationStore.
            let keys = pending.iter().map(|operation| serde_json::to_string(&(
                &operation.domain, &operation.entityType, &operation.entityId,
            ))).collect::<Result<Vec<_>, _>>()?;
            let versions = journal.entity_versions(&keys)?;
            applied.extend(pending.into_iter().zip(keys).filter_map(|(operation, key)| {
                (versions.get(&key) == Some(&bindingOperationOrder(&operation))).then_some(operation)
            }));
            Ok(applied)
        }).await.map_err(|error| error.to_string())?;
        let mut floors = BTreeMap::new();
        for operation in &applied {
            if let std::collections::btree_map::Entry::Vacant(floor) = floors.entry(operation.originDeviceId.clone()) {
                floor.insert(self.syncOperationStore.exportFloorFor(&operation.originDeviceId)
                    .map_err(|error| error.to_string())?);
            }
        }
        applied.retain(|operation| operation.sequence > floors[&operation.originDeviceId]);
        Ok(applied)
    }

    /// Check the selection and generate the payload once inside the journal writer.
    async fn prepareSelection<'a>(&'a self, select: impl FnOnce() -> Result<CoreNodeBindingRecord, String>)
        -> Result<Box<dyn FnOnce() -> Result<CoreNodeBindingCommit, String> + Send>, String> {
        self.ensureRecords().await?;
        let commit = self.syncOperationStore.prepareLocalCommit(&self.localNodeId, false, || {
            let binding = select()?;
            let payload = serde_json::to_value(&binding).map_err(|error| error.to_string())?;
            Ok((bindingChange(&binding.key, "upsert", payload), binding))
        }).await.map_err(|error| error.to_string())?;
        let store = self.clone();
        Ok(Box::new(move || {
            let (operation, binding) = commit(move |op: &SyncOperation, binding: CoreNodeBindingRecord| {
                store.updateRecords(|records| updateBindingRecords(records, op.clone(), Some(binding.clone())));
                binding
            }).map_err(|error| error.to_string())?;
            crate::SyncOperationStore::publishSyncMutation();
            Ok(CoreNodeBindingCommit { binding, operation })
        }))
    }

    /// Only the journal writer publishes a new routing snapshot after a successful transaction.
    fn updateRecords(&self, update: impl FnOnce(&mut BTreeMap<String, Arc<CoreNodeBindingCommit>>)) {
        let mut next = (*self.sharedState.records.load_full().expect("initialized binding snapshot")).clone();
        update(&mut next);
        self.sharedState.records.store(Some(Arc::new(next)));
    }
}

/// Build the entity-state payload for a local selection or deletion.
fn bindingChange(key: &str, operation: &str, payload: serde_json::Value) -> NewSyncOperation {
    NewSyncOperation {
        domain: BINDING_SYNC_DOMAIN.into(), entityType: BINDING_SYNC_ENTITY_TYPE.into(),
        entityId: key.into(), operation: operation.into(), semantics: SyncOperationSemantics::EntityState, payload,
    }
}

/// Returns the deterministic conflict-resolution order for one Binding operation.
fn bindingOperationOrder(operation: &SyncOperation) -> SyncOperationOrder {
    SyncOperationOrder::fromOperation(operation)
}

/// Applies one validated upsert or tombstone to the in-memory Binding records.
fn updateBindingRecords(
    records: &mut BTreeMap<String, Arc<CoreNodeBindingCommit>>,
    operation: SyncOperation,
    binding: Option<CoreNodeBindingRecord>,
) {
    match binding {
        Some(binding) => { records.insert(binding.key.clone(), Arc::new(CoreNodeBindingCommit { binding, operation })); }
        None => { records.remove(&operation.entityId); }
    }
}

/// Validates a Binding operation and returns the decoded record for an upsert.
fn validateBindingOperation(operation: &SyncOperation) -> Result<Option<CoreNodeBindingRecord>, String> {
    if operation.domain != BINDING_SYNC_DOMAIN
        || operation.entityType != BINDING_SYNC_ENTITY_TYPE
        || !matches!(operation.operation.as_str(), "upsert" | "delete")
        || operation.semantics != SyncOperationSemantics::EntityState
    {
        return Err("operation is not a Binding entity-state update".to_string());
    }
    validateBindingKey(&operation.entityId)?;
    if operation.operation == "delete" {
        if !operation.payload.is_null() {
            return Err("Binding delete operation must carry a null payload".to_string());
        }
        return Ok(None);
    }
    let binding: CoreNodeBindingRecord =
        serde_json::from_value(operation.payload.clone()).map_err(|error| error.to_string())?;
    if binding.key != operation.entityId {
        return Err("Binding operation key does not match its payload".to_string());
    }
    validateBindingNodeId(&binding.nodeId)?;
    if binding.generation <= 0 {
        return Err("Binding generation must be positive".to_string());
    }
    Ok(Some(binding))
}

/// Validates one opaque Binding key.
fn validateBindingKey(key: &str) -> Result<(), String> {
    if key.trim().is_empty() {
        return Err("Binding key must not be empty".to_string());
    }
    Ok(())
}

/// Validates one CoreNode id recorded by a Binding operation.
fn validateBindingNodeId(nodeId: &str) -> Result<(), String> {
    if nodeId.trim().is_empty() {
        return Err("Binding CoreNode id must not be empty".to_string());
    }
    Ok(())
}
