//! Current control state, maintained when authority changes rather than on reads.
//!
//! The registry retains only control records and states, never a storage host or
//! the business journal. Reopening a short-lived store reuses the same state;
//! dropping the host makes its entry eligible for removal.

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use arc_swap::ArcSwap;
use operit_host_api::RuntimeStorageHost;

use crate::NetworkControlStore::{
    decodeControlOperation, emptyControlState, replayControlCommands, NetworkControlState,
    NETWORK_CONTROL_SYNC_DOMAIN,
};
use crate::SyncOperationStore::{SyncOperation, SyncOperationOrder, SyncOperationStoreError};

pub(crate) type SharedControlReadModel = Arc<ArcSwap<NetworkControlReadModel>>;

#[derive(Clone, Default)]
pub(crate) struct NetworkControlReadModel {
    journal: BTreeMap<String, SyncOperation>,
    received: BTreeMap<String, SyncOperation>,
    projected: BTreeMap<String, SyncOperation>,
    commands: BTreeMap<String, Vec<SyncOperation>>,
    states: BTreeMap<String, Arc<NetworkControlState>>,
    errors: BTreeMap<String, String>,
    pub(crate) loaded: bool,
    pub(crate) projection_revision: u64,
    pub(crate) node_local_only: bool,
}

impl NetworkControlReadModel {
    pub(crate) fn new(
        journal: Vec<SyncOperation>,
        received: Vec<SyncOperation>,
        projected: Vec<SyncOperation>,
    ) -> Self {
        let mut model = Self {
            journal: journal
                .into_iter()
                .map(|op| (op.opId.clone(), op))
                .collect(),
            received: received
                .into_iter()
                .map(|op| (op.opId.clone(), op))
                .collect(),
            projected: projected
                .into_iter()
                .map(|op| (op.opId.clone(), op))
                .collect(),
            ..Self::default()
        };
        model.rebuild();
        model
    }

    pub(crate) fn state(&self, space_id: &str) -> Result<Arc<NetworkControlState>, String> {
        self.check(space_id)?;
        match self.states.get(space_id) {
            Some(state) => Ok(state.clone()),
            None => Ok(Arc::new(emptyControlState(space_id))),
        }
    }

    /// The first valid bootstrap in replay order defines a single SQL checkpoint lineage.
    pub(crate) fn bootstrap_node(&self, space_id: &str) -> Result<Option<String>, String> {
        self.check(space_id)?;
        for operation in self.commands.get(space_id).into_iter().flatten() {
            let record = decodeControlOperation(operation)?;
            if let crate::NetworkControlStore::NetworkControlCommand::Bootstrap { initialAdminNodeId } = record.command {
                if initialAdminNodeId == record.issuerNodeId && record.issuerNodeId == operation.originDeviceId {
                    return Ok(Some(initialAdminNodeId));
                }
            }
        }
        Ok(None)
    }

    pub(crate) fn commands(&self, space_id: &str) -> Result<Vec<SyncOperation>, String> {
        self.check(space_id)?;
        Ok(self.commands.get(space_id).cloned().unwrap_or_default())
    }

    /// Invalidates the projection without changing its storage scope.
    pub(crate) fn invalidated(&self) -> Self {
        Self { node_local_only: self.node_local_only, ..Default::default() }
    }

    fn check(&self, space_id: &str) -> Result<(), String> {
        match self.errors.get(space_id) {
            Some(error) => Err(error.clone()),
            None => Ok(()),
        }
    }

    pub(crate) fn append_journal<'a>(
        &mut self,
        operations: impl IntoIterator<Item = &'a SyncOperation>,
    ) {
        let mut changed = false;
        for operation in operations {
            if operation.domain != NETWORK_CONTROL_SYNC_DOMAIN {
                continue;
            }
            if self.journal.get(&operation.opId) != Some(operation) {
                self.journal
                    .insert(operation.opId.clone(), operation.clone());
                changed = true;
            }
        }
        if changed {
            self.rebuild();
        }
    }

    pub(crate) fn receive<'a>(&mut self, operations: impl IntoIterator<Item = &'a SyncOperation>) {
        let mut changed = false;
        for operation in operations {
            if operation.domain != NETWORK_CONTROL_SYNC_DOMAIN {
                continue;
            }
            if self.received.get(&operation.opId) != Some(operation) {
                self.received
                    .insert(operation.opId.clone(), operation.clone());
                changed = true;
            }
        }
        if changed {
            self.rebuild();
        }
    }

    pub(crate) fn complete(&mut self, operations: &[SyncOperation]) {
        let mut changed = false;
        for operation in operations {
            changed |= self.received.remove(&operation.opId).is_some();
        }
        if changed {
            self.rebuild();
        }
    }

    pub(crate) fn replace_projected(&mut self, operations: Vec<SyncOperation>) {
        self.projected = operations
            .into_iter()
            .map(|op| (op.opId.clone(), op))
            .collect();
        self.rebuild();
    }



    pub(crate) fn retire_journal(&mut self) {
        self.journal.clear();
        self.rebuild();
    }

    /// Late operations may precede commands whose authorization they change.
    /// Replaying the small control set on mutations preserves the existing order
    /// and rejection semantics without putting replay in the query path.
    fn rebuild(&mut self) {
        self.commands.clear();
        self.states.clear();
        self.errors.clear();
        let mut unique = BTreeMap::new();
        for operation in self.journal.values().chain(self.received.values()).chain(self.projected.values()) {
            if let Some(previous) = unique.insert(&operation.opId, operation) {
                if previous != operation {
                    // Fail closed for both affected Spaces, without poisoning
                    // authorization reads for every other Space on this node.
                    for conflicting in [previous, operation] {
                        if let Some(space) = conflicting.payload.get("spaceId").and_then(serde_json::Value::as_str) {
                            self.errors.insert(space.into(), format!("Space {space}: Conflicting immutable control operation {}", operation.opId));
                        }
                    }
                }
            }
        }
        for operation in unique.into_values() {
            match decodeControlOperation(operation) {
                Ok(record) => self.commands.entry(record.spaceId).or_default().push(operation.clone()),
                Err(error) => {
                    let error = format!("Space control operation {} (origin {}): {error}", operation.opId, operation.originDeviceId);
                    if let Some(space) = operation.payload.get("spaceId").and_then(serde_json::Value::as_str).filter(|id| !id.trim().is_empty()) {
                        self.errors.insert(space.into(), error.clone());
                    }
                    // An undecodable operation grants no authority. Keep its
                    // diagnostic, but do not make unrelated Spaces unreadable.
                    operit_util::AppLogger::AppLogger::w("NetworkControlReadModel", &error);
                }
            }
        }
        for (space_id, commands) in &mut self.commands {
            commands.sort_by_key(SyncOperationOrder::fromOperation);
            match replayControlCommands(space_id, commands.iter(), None) {
                Ok((state, _)) => { self.states.insert(space_id.clone(), Arc::new(state)); }
                Err(error) => { self.errors.insert(space_id.clone(), format!("Space {space_id} control replay: {error}")); }
            }
        }
    }

}

#[derive(Clone)]
struct Entry {
    host: Weak<dyn RuntimeStorageHost>,
    root: String,
    model: SharedControlReadModel,
}

#[derive(Clone, Default)]
pub(crate) struct ControlReadModels {
    entries: Vec<Entry>,
}

impl ControlReadModels {
    pub(crate) fn get(
        &self,
        host: &Arc<dyn RuntimeStorageHost>,
        root: &str,
    ) -> Option<SharedControlReadModel> {
        let host = Arc::downgrade(host);
        self.entries
            .iter()
            .find(|entry| entry.root == root && Weak::ptr_eq(&entry.host, &host))
            .map(|entry| entry.model.clone())
    }

    pub(crate) fn insert(
        &mut self,
        host: &Arc<dyn RuntimeStorageHost>,
        root: &str,
        model: SharedControlReadModel,
    ) {
        self.entries.push(Entry {
            host: Arc::downgrade(host),
            root: root.into(),
            model,
        });
    }
}

/// Returns the unique publication slot for a storage namespace. Empty slots also
/// participate in compare-and-swap so a cold read cannot overwrite a durable edit.
pub(crate) fn controlModelSlot(host: &Arc<dyn RuntimeStorageHost>, root: &str) -> SharedControlReadModel {
    static MODELS: arc_swap::ArcSwapOption<ControlReadModels> = arc_swap::ArcSwapOption::const_empty();
    let mut current = MODELS.load_full();
    loop {
        if let Some(model) = current.as_ref().and_then(|registry| registry.get(host, root)) {
            return model;
        }
        let mut next = current.as_deref().cloned().unwrap_or_default();
        next.entries.retain(|entry| entry.host.strong_count() > 0);
        let model = Arc::new(ArcSwap::from_pointee(NetworkControlReadModel::default()));
        next.insert(host, root, model.clone());
        let previous = MODELS.compare_and_swap(&current, Some(Arc::new(next)));
        if previous.as_ref().map(Arc::as_ptr) == current.as_ref().map(Arc::as_ptr) {
            return model;
        }
        current = arc_swap::Guard::into_inner(previous);
    }
}

pub(crate) struct ControlWrite {
    slot: SharedControlReadModel,
    base: Arc<NetworkControlReadModel>,
}

impl ControlWrite {
    /// Apply an incremental change only to the revision it was prepared against.
    /// Overlapping durable commits must be read in journal order, not callback order.
    pub(crate) fn update(&self, update: impl FnOnce(&mut NetworkControlReadModel)) -> Result<(), SyncOperationStoreError> {
        let mut next = (*self.base).clone();
        if next.loaded { update(&mut next); }
        let previous = self.slot.compare_and_swap(&self.base, Arc::new(next));
        if !Arc::ptr_eq(&previous, &self.base) {
            self.slot.rcu(|state| state.invalidated());
        }
        Ok(())
    }
}

/// Captures the revision before writing to the durable control journal.
pub(crate) fn beginControlWrite(
    host: &Arc<dyn RuntimeStorageHost>, root: &str, controls: bool,
) -> Result<Option<ControlWrite>, SyncOperationStoreError> {
    if !controls { return Ok(None); }
    let slot = controlModelSlot(host, root);
    let base = slot.load_full();
    Ok(Some(ControlWrite { slot, base }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SyncOperationStore::SyncOperationSemantics;

    fn bootstrap(space: &str) -> SyncOperation {
        SyncOperation {
            opId: format!("bootstrap-{space}"), originDeviceId: "local".into(), sequence: 1,
            domain: NETWORK_CONTROL_SYNC_DOMAIN.into(), entityType: "command".into(),
            entityId: format!("bootstrap-{space}"), operation: "apply".into(),
            semantics: SyncOperationSemantics::Transaction,
            payload: serde_json::to_value(crate::NetworkControlStore::NetworkControlCommandRecord {
                commandId: format!("bootstrap-{space}"), spaceId: space.into(), issuerNodeId: "local".into(),
                command: crate::NetworkControlStore::NetworkControlCommand::Bootstrap { initialAdminNodeId: "local".into() },
            }).unwrap(),
            createdAt: 1, schemaVersion: 1,
        }
    }

    #[test]
    fn a_broken_space_does_not_poison_other_spaces_or_a_fresh_local_space() {
        let good = bootstrap("healthy");
        let mut broken = bootstrap("broken");
        broken.payload["command"] = serde_json::Value::Null;
        let mut model = NetworkControlReadModel::new(vec![good, broken], Vec::new(), Vec::new());
        assert!(model.state("healthy").unwrap().initialized);
        assert!(model.state("broken").unwrap_err().contains("bootstrap-broken"));
        let fresh = bootstrap("fresh-after-exit");
        model.append_journal([&fresh]);
        assert!(model.state("fresh-after-exit").unwrap().initialized);
        assert!(model.state("healthy").unwrap().initialized);
    }

    #[test]
    fn a_conflicting_operation_blocks_only_its_own_spaces() {
        let good = bootstrap("healthy");
        let first = bootstrap("broken");
        let mut conflicting = first.clone();
        conflicting.createdAt += 1;
        let model = NetworkControlReadModel::new(vec![good, first], Vec::new(), vec![conflicting]);
        assert!(model.state("healthy").unwrap().initialized);
        assert!(model.state("broken").unwrap_err().contains("Conflicting immutable"));
    }
}
