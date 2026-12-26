use std::collections::{BTreeMap, HashMap};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};

use operit_host_api::RuntimeStorageHost;
use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
use serde::{Deserialize, Serialize};

use crate::CoreNodeIdentityStore::CoreNodeIdentityStore;
use crate::SyncOperationStore::{
    NewSyncOperation, SyncOperation, SyncOperationOrder, SyncOperationSemantics,
    SyncOperationStore,
};

/// Synchronization domain containing opaque CoreNode Binding records.
pub const BINDING_SYNC_DOMAIN: &str = "binding";
const BINDING_SYNC_ENTITY_TYPE: &str = "binding";

static CORE_NODE_BINDING_MUTATION_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
static CORE_NODE_BINDING_SHARED_STATES: OnceLock<
    Mutex<HashMap<CoreNodeBindingRegistryKey, Arc<CoreNodeBindingSharedState>>>,
> = OnceLock::new();

/// Holds one Binding cache shared by every store over the same storage host.
struct CoreNodeBindingSharedState {
    records: arc_swap::ArcSwapOption<BTreeMap<String, CoreNodeBindingRecord>>,
}

/// Identifies one process-local Binding cache by storage host and sync root.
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

/// Returns the mutation lock used to preserve local compare-and-set semantics.
#[allow(non_snake_case)]
fn coreNodeBindingMutationLock() -> &'static Mutex<()> {
    CORE_NODE_BINDING_MUTATION_LOCK.get_or_init(|| Mutex::new(()))
}

/// Returns the cache shared by stores over one storage host and synchronization root.
#[allow(non_snake_case)]
fn coreNodeBindingSharedState(
    storageHost: &Arc<dyn RuntimeStorageHost>,
) -> Arc<CoreNodeBindingSharedState> {
    let states = CORE_NODE_BINDING_SHARED_STATES.get_or_init(|| Mutex::new(HashMap::new()));
    let key = CoreNodeBindingRegistryKey {
        storageHost: Arc::clone(storageHost),
        rootPath: RUNTIME_SYNC_DIR_PATH.to_string(),
    };
    let mut states = states
        .lock()
        .expect("CoreNode Binding shared state registry mutex must not be poisoned");
    if let Some(state) = states.get(&key) {
        return Arc::clone(state);
    }
    let state = Arc::new(CoreNodeBindingSharedState {
        records: arc_swap::ArcSwapOption::empty(),
    });
    states.insert(key, Arc::clone(&state));
    state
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
    pub fn new(storageHost: Arc<dyn RuntimeStorageHost>) -> Result<Self, String> {
        let localNodeId = CoreNodeIdentityStore::new(storageHost.clone())
            .initialize()?
            .nodeId;
        let sharedState = coreNodeBindingSharedState(&storageHost);
        Ok(Self {
            syncOperationStore: SyncOperationStore::new(storageHost, RUNTIME_SYNC_DIR_PATH),
            localNodeId,
            sharedState,
        })
    }

    /// Reads the current CoreNode selection for one opaque Binding key.
    pub fn binding(&self, key: &str) -> Result<CoreNodeBindingRecord, String> {
        self.bindingOptional(key)?
            .ok_or_else(|| format!("Binding does not exist: {key}"))
    }

    /// Initializes the shared snapshot once before the router accepts calls.
    pub fn prepareRouting(&self) -> Result<(), String> {
        if self.sharedState.records.load().is_some() { return Ok(()); }
        let _mutation = coreNodeBindingMutationLock().lock()
            .map_err(|error| format!("Binding mutation lock poisoned: {error}"))?;
        self.ensureRecords()
    }

    /// Reads the latest published commit without waiting for an in-progress journal write.
    pub fn bindingOptional(&self, key: &str) -> Result<Option<CoreNodeBindingRecord>, String> {
        self.prepareRouting()?;
        self.bindingRecord(key)
    }

    /// Reports whether one opaque Binding key has a persisted current record.
    pub fn contains(&self, key: &str) -> Result<bool, String> {
        Ok(self.bindingOptional(key)?.is_some())
    }

    /// Creates the initial Binding for one newly created business key.
    pub fn create(&self, key: &str, nodeId: &str) -> Result<CoreNodeBindingCommit, String> {
        let _lock = coreNodeBindingMutationLock()
            .lock()
            .map_err(|error| format!("Binding mutation lock poisoned: {error}"))?;
        validateBindingKey(key)?;
        validateBindingNodeId(nodeId)?;
        self.ensureRecords()?;
        if self.bindingRecord(key)?.is_some() {
            return Err(format!("Binding already exists: {key}"));
        }
        let commit = self.appendBindingRecord(CoreNodeBindingRecord {
            key: key.to_string(),
            nodeId: nodeId.to_string(),
            generation: 1,
        })?;
        drop(_lock);
        crate::SyncOperationStore::publishSyncMutation();
        Ok(commit)
    }

    /// Creates one Binding that selects the local CoreNode as its initial target.
    #[allow(non_snake_case)]
    pub fn createLocal(&self, key: &str) -> Result<CoreNodeBindingCommit, String> {
        self.create(key, &self.localNodeId)
    }

    /// Moves bindings owned by a replaced local identity to this node during startup.
    pub fn replaceLocalIdentity(&self, previousNodeId: &str) -> Result<(), String> {
        let _mutation = coreNodeBindingMutationLock().try_lock().map_err(|error| error.to_string())?;
        let mut changed = false;
        for binding in self.materializeBindingRecords()?.into_values().filter(|binding| binding.nodeId == previousNodeId) {
            self.appendBindingRecord(CoreNodeBindingRecord {
                nodeId: self.localNodeId.clone(), generation: binding.generation + 1, ..binding
            })?;
            changed = true;
        }
        drop(_mutation);
        if changed { crate::SyncOperationStore::publishSyncMutation(); }
        Ok(())
    }

    /// Retires a key even when its Binding has not arrived, without requiring its execution node.
    pub fn delete(&self, key: &str) -> Result<(), String> {
        let _lock = coreNodeBindingMutationLock()
            .lock()
            .map_err(|error| format!("Binding mutation lock poisoned: {error}"))?;
        validateBindingKey(key)?;
        self.appendBindingOperation(key, "delete", serde_json::Value::Null)?;
        self.applyOperationToCache(key, None);
        drop(_lock);
        crate::SyncOperationStore::publishSyncMutation();
        Ok(())
    }

    /// Atomically changes one Binding when the expected node remains selected.
    #[allow(non_snake_case)]
    pub fn compareAndSet(
        &self,
        key: &str,
        expectedNodeId: &str,
        targetNodeId: &str,
    ) -> Result<CoreNodeBindingCommit, String> {
        let _lock = coreNodeBindingMutationLock()
            .lock()
            .map_err(|error| format!("Binding mutation lock poisoned: {error}"))?;
        validateBindingKey(key)?;
        validateBindingNodeId(expectedNodeId)?;
        validateBindingNodeId(targetNodeId)?;
        self.ensureRecords()?;
        let current = self.bindingRecord(key)?
            .ok_or_else(|| format!("Binding does not exist: {key}"))?;
        if current.nodeId != expectedNodeId {
            return Err(format!(
                "Binding conflict for {key}: expected {expectedNodeId}, actual {}",
                current.nodeId
            ));
        }
        if current.nodeId == targetNodeId {
            return Ok(CoreNodeBindingCommit {
                binding: current,
                operation: self.latestBindingOperation(key)?,
            });
        }
        let commit = self.appendBindingRecord(CoreNodeBindingRecord {
            key: key.to_string(),
            nodeId: targetNodeId.to_string(),
            generation: current.generation + 1,
        })?;
        drop(_lock);
        crate::SyncOperationStore::publishSyncMutation();
        Ok(commit)
    }

    /// Observes a received Binding batch without acknowledging owner application.
    /// The journal retains originals and pending flags; per-owner replay reuses this clock.
    /// Invalid records remain pending so their own owner reports the validation error.
    #[allow(non_snake_case)]
    pub fn prepareSyncedOperations(&self, operations: &[SyncOperation]) -> Result<(), String> {
        self.syncOperationStore.observeOperations(operations.iter()
            .filter(|operation| validateBindingOperation(operation).is_ok())).map_err(|error|error.to_string())
    }

    /// Applies the valid prefix of each ordered Binding owner using its durably received originals.
    /// The transaction kernel acknowledges successful owners after the version commit.
    #[allow(non_snake_case)]
    pub fn applyReceivedOperations(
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

        let _lock = coreNodeBindingMutationLock()
            .lock()
            .map_err(|error| format!("Binding mutation lock poisoned: {error}"))?;
        let decisions = self.syncOperationStore.shouldApplyOperations(&operations)
            .map_err(|error| error.to_string())?;
        self.syncOperationStore.observeOperations(&operations)
            .map_err(|error| error.to_string())?;
        let (accepted, bindings): (Vec<_>, Vec<_>) = operations.into_iter().zip(bindings)
            .zip(decisions).filter_map(|(entry, apply)| apply.then_some(entry)).unzip();
        self.syncOperationStore.recordAppliedOperations(&accepted)
            .map_err(|error| error.to_string())?;
        if !accepted.is_empty() {
            self.updateRecords(|records| {
                for (operation, binding) in accepted.into_iter().zip(bindings) {
                    updateBindingRecords(records, &operation.entityId, binding);
                }
            });
        }
        Ok(outcomes)
    }

    /// Applies one synchronized Binding operation without creating another local operation.
    #[allow(non_snake_case)]
    pub fn applySyncedOperation(&self, operation: &SyncOperation) -> Result<(), String> {
        self.applyOperation(operation, false)
    }

    /// Applies one Space bootstrap Binding operation without local conflict filtering.
    #[allow(non_snake_case)]
    pub fn applyBootstrapOperation(&self, operation: &SyncOperation) -> Result<(), String> {
        self.applyOperation(operation, true)
    }

    /// Applies one Binding operation with the selected conflict policy.
    #[allow(non_snake_case)]
    fn applyOperation(
        &self,
        operation: &SyncOperation,
        ignoreConflict: bool,
    ) -> Result<(), String> {
        let _lock = coreNodeBindingMutationLock()
            .lock()
            .map_err(|error| format!("Binding mutation lock poisoned: {error}"))?;
        let binding = validateBindingOperation(operation)?;
        let shouldApply = ignoreConflict
            || self
                .syncOperationStore
                .shouldApplyOperation(operation)
                .map_err(|error| error.to_string())?;
        self.syncOperationStore
            .commitOperations(std::slice::from_ref(operation))
            .map_err(|error| error.to_string())?;
        if !shouldApply {
            drop(_lock);
            crate::SyncOperationStore::publishSyncMutation();
            return Ok(());
        }
        if ignoreConflict {
            self.syncOperationStore
                .recordBootstrapAppliedOperations(std::slice::from_ref(operation))
                .map_err(|error| error.to_string())?;
        } else {
            self.syncOperationStore
                .recordAppliedOperation(operation)
                .map_err(|error| error.to_string())?;
        }
        self.applyOperationToCache(&operation.entityId, binding);
        drop(_lock);
        crate::SyncOperationStore::publishSyncMutation();
        Ok(())
    }
    /// Applies one directly transported Binding operation without advancing persistence clocks.
    #[allow(non_snake_case)]
    pub fn applyImmediateOperation(&self, operation: &SyncOperation) -> Result<(), String> {
        let _lock = coreNodeBindingMutationLock()
            .lock()
            .map_err(|error| format!("Binding mutation lock poisoned: {error}"))?;
        let binding = validateBindingOperation(operation)?;
        let shouldApply = self
            .syncOperationStore
            .shouldApplyOperation(operation)
            .map_err(|error| error.to_string())?;
        self.syncOperationStore
            .commitUnobservedOperations(std::slice::from_ref(operation))
            .map_err(|error| error.to_string())?;
        if !shouldApply {
            drop(_lock);
            crate::SyncOperationStore::publishSyncMutation();
            return Ok(());
        }
        self.syncOperationStore
            .recordAppliedOperation(operation)
            .map_err(|error| error.to_string())?;
        self.applyOperationToCache(&operation.entityId, binding);
        drop(_lock);
        crate::SyncOperationStore::publishSyncMutation();
        Ok(())
    }

    /// Materializes the initial snapshot under writer ownership only.
    fn ensureRecords(&self) -> Result<(), String> {
        if self.sharedState.records.load().is_none() {
            self.sharedState.records.store(Some(Arc::new(self.materializeBindingRecords()?)));
        }
        Ok(())
    }

    /// Looks up one record in the immutable routing snapshot.
    fn bindingRecord(&self, key: &str) -> Result<Option<CoreNodeBindingRecord>, String> {
        let snapshot = self.sharedState.records.load();
        let records = snapshot.as_ref().ok_or("Binding snapshot not initialized")?;
        Ok(records.get(key).cloned())
    }

    /// Enumerate live owners without exposing retired records or chat identifiers.
    pub fn bindingOwners(&self) -> Result<std::collections::BTreeSet<String>, String> {
        Ok(self.materializeBindingRecords()?.into_values().map(|record| record.nodeId).collect())
    }

    /// Materializes every current Binding from the common synchronization log.
    fn materializeBindingRecords(&self) -> Result<BTreeMap<String, CoreNodeBindingRecord>, String> {
        let mut latest = BTreeMap::<String, (SyncOperationOrder, Option<CoreNodeBindingRecord>)>::new();
        for operation in self.bindingOperations()? {
            let binding = validateBindingOperation(&operation)?;
            let order = bindingOperationOrder(&operation);
            if latest.get(&operation.entityId).is_none_or(|(current, _)| order > *current) {
                latest.insert(operation.entityId, (order, binding));
            }
        }
        Ok(latest.into_iter().filter_map(|(key, (_, binding))| {
            binding.map(|binding| (key, binding))
        }).collect())
    }

    /// Returns the newest materialized operation for one Binding key.
    fn latestBindingOperation(&self, key: &str) -> Result<SyncOperation, String> {
        self.bindingOperations()?
            .into_iter()
            .filter(|operation| operation.entityId == key)
            .max_by(|left, right| bindingOperationOrder(left).cmp(&bindingOperationOrder(right)))
            .ok_or_else(|| format!("Binding operation does not exist: {key}"))
    }

    /// Lists materialized originals, including versions committed before kernel acknowledgment.
    fn bindingOperations(&self) -> Result<Vec<SyncOperation>, String> {
        let mut applied = self.syncOperationStore.withJournal(|journal| {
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
        }).map_err(|error| error.to_string())?;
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

    /// Appends one authoritative Binding entity-state operation and updates the local cache.
    fn appendBindingRecord(
        &self,
        binding: CoreNodeBindingRecord,
    ) -> Result<CoreNodeBindingCommit, String> {
        let operation = self.appendBindingOperation(
            &binding.key,
            "upsert",
            serde_json::to_value(&binding).map_err(|error| error.to_string())?,
        )?;
        self.applyOperationToCache(&binding.key, Some(binding.clone()));
        Ok(CoreNodeBindingCommit { binding, operation })
    }

    /// Publishes a committed batch atomically; journal writers already serialize mutations.
    fn updateRecords(&self, update: impl FnOnce(&mut BTreeMap<String, CoreNodeBindingRecord>)) {
        if let Some(current) = self.sharedState.records.load_full() {
            let mut next = (*current).clone();
            update(&mut next);
            self.sharedState.records.store(Some(Arc::new(next)));
        }
    }

    /// Publishes one committed change, including tombstones.
    fn applyOperationToCache(&self, key: &str, binding: Option<CoreNodeBindingRecord>) {
        self.updateRecords(|records| updateBindingRecords(records, key, binding));
    }

    /// Appends one local Binding entity-state operation to the shared Space log.
    fn appendBindingOperation(
        &self,
        key: &str,
        operation: &str,
        payload: serde_json::Value,
    ) -> Result<SyncOperation, String> {
        self.syncOperationStore
            .commitLocalOperation(
                &self.localNodeId,
                NewSyncOperation {
                    domain: BINDING_SYNC_DOMAIN.to_string(),
                    entityType: BINDING_SYNC_ENTITY_TYPE.to_string(),
                    entityId: key.to_string(),
                    operation: operation.to_string(),
                    semantics: SyncOperationSemantics::EntityState,
                    payload,
                },
            )
            .map_err(|error| error.to_string())
    }
}

/// Returns the deterministic conflict-resolution order for one Binding operation.
fn bindingOperationOrder(operation: &SyncOperation) -> SyncOperationOrder {
    SyncOperationOrder::fromOperation(operation)
}

/// Applies one validated upsert or tombstone to the in-memory Binding records.
fn updateBindingRecords(
    records: &mut BTreeMap<String, CoreNodeBindingRecord>,
    key: &str,
    binding: Option<CoreNodeBindingRecord>,
) {
    match binding {
        Some(binding) => { records.insert(binding.key.clone(), binding); }
        None => { records.remove(key); }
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
