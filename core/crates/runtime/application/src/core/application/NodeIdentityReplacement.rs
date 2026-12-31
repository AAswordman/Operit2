use std::sync::Arc;

use operit_host_api::RuntimeStorageHost;
use operit_store::CoreNodeBindingStore::CoreNodeBindingStore;
use operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore;
use operit_store::PreferencesDataStore::{stringPreferencesKey, CoreNodeStateStore, PreferencesDataStoreError};
use operit_store::SyncOperationStore::SyncOperationStore;
use operit_store::repository::WorkspacePreferenceStore::WorkspacePreferenceStore;
use operit_util::RuntimeStorageLayout::*;

const REPLACEMENT_KEY: &str = "pendingNodeIdentityReplacement";
const SNAPSHOT_REBIND_KEY: &str = "pendingSnapshotRebind";

#[derive(serde::Deserialize, serde::Serialize)]
struct Replacement {
    previousNodeId: String,
    nodeId: String,
}

/// A restored snapshot whose portable Bindings still name the exporting node.
#[derive(serde::Deserialize, serde::Serialize)]
struct SnapshotRebind {
    sourceNodeId: String,
}

/// Stages one replacement while the running Core keeps its current identity until restart.
pub(super) async fn prepare(storage: Arc<dyn RuntimeStorageHost>) -> Result<String, String> {
    let identity = CoreNodeIdentityStore::new(storage);
    let previousNodeId = identity.identity()?.nodeId;
    identity.dataStore().try_edit_result(|preferences| {
        let key = stringPreferencesKey(REPLACEMENT_KEY);
        if let Some(node) = preferences.get(&key) {
            return serde_json::from_value::<Replacement>(node.clone()).map(|replacement| replacement.nodeId)
                .map_err(PreferencesDataStoreError::from);
        }
        let node = format!("core-{}-{}", operit_host_api::TimeUtils::currentTimeMillis(), uuid::Uuid::new_v4().simple());
        preferences.set(&key, serde_json::to_value(Replacement { previousNodeId, nodeId: node.clone() })?);
        Ok(node)
    }).await.map_err(|error| error.to_string())
}

/// Legacy snapshots omit the exporter. Offer only referenced owners outside the current space.
pub(crate) async fn detachedOwners(storage: Arc<dyn RuntimeStorageHost>) -> Result<Vec<String>, String> {
    let space = operit_store::CoreSpaceStore::CoreSpaceStore::new(storage.clone()).space()?;
    let mut owners = CoreNodeBindingStore::new(storage.clone()).await?.bindingOwners().await?;
    for workspace in WorkspacePreferenceStore::withStorage(storage).getAll().await.map_err(|e| e.to_string())? {
        for folder in workspace.folders {
            if let Some((owner, _)) = operit_vfs::VfsPath::splitNodePath(&folder.path) {
                owners.insert(owner.to_owned());
            }
        }
    }
    owners.retain(|owner| !space.members.contains(owner));
    Ok(owners.into_iter().collect())
}

/// Persist the selected owner in destination-only state before replacing any portable data.
pub(crate) async fn prepareSnapshotRebind(storage: Arc<dyn RuntimeStorageHost>, sourceNodeId: String) -> Result<(), String> {
    if sourceNodeId.trim().is_empty() { return Err("Snapshot source node id must not be empty".into()); }
    let identity = CoreNodeIdentityStore::new(storage);
    if sourceNodeId == identity.identity()?.nodeId { return clearSnapshotRebind(&identity).await; }
    identity.dataStore().edit(|preferences| {
        preferences.set(&stringPreferencesKey(SNAPSHOT_REBIND_KEY), serde_json::json!({"sourceNodeId": sourceNodeId}));
    }).await.map_err(|error| error.to_string())
}

/// Consume the marker after successful startup or cancel it when the restore fails.
pub(crate) async fn clearSnapshotRebind(identity: &CoreNodeIdentityStore) -> Result<(), String> {
    identity.dataStore().edit(|preferences| {
        preferences.remove(&stringPreferencesKey(SNAPSHOT_REBIND_KEY));
    }).await.map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_host_native_storage::NativeRuntimeStorageHost;

    /// Rebinds only the snapshot's source-node Bindings onto a changed local identity
    /// while leaving other nodes' Bindings and Space/pairing data untouched.
    #[tokio::test]
    async fn snapshot_rebind_moves_source_bindings_and_keeps_others() {
        let root = std::env::temp_dir().join(format!("operit-snapshot-rebind-{}", uuid::Uuid::new_v4()));
        let storage = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
        let identity = CoreNodeIdentityStore::new(storage.clone());
        let local = identity.initialize().await.unwrap();
        let sourceNodeId = format!("{}-source", local.nodeId);
        let bindings = CoreNodeBindingStore::new(storage.clone()).await.unwrap();
        // Simulate restored portable Bindings: one owned by the source node, one by a peer.
        bindings.create("restored-chat", &sourceNodeId).await.unwrap();
        bindings.create("peer-chat", "remote-peer").await.unwrap();
        let spaceRecord = format!("{RUNTIME_SPACE_MEMBERS_DIR_PATH}/peer.preferences.json");
        storage.writeBytes(&spaceRecord, b"kept membership").unwrap();
        // Simulate a restored external workspace whose folder path carries the source node.
        let workspaceStore = WorkspacePreferenceStore::withStorage(storage.clone());
        let workspace = operit_model::Workspace::Workspace {
            id: "rebind-workspace".to_string(),
            name: "Main".to_string(),
            folders: vec![operit_model::Workspace::WorkspaceFolder {
                name: "Main".to_string(),
                path: operit_vfs::VfsPath::nodePath(&sourceNodeId, "/virtual/local/main"),
            }],
            createdAt: 1,
            updatedAt: 1,
        };
        workspaceStore.upsert(workspace.clone()).await.unwrap();

        // A different local identity, as after reinstall/cleared data.
        identity.writeNodeId("core-new-local".to_string()).await.unwrap();
        prepareSnapshotRebind(storage.clone(), sourceNodeId.clone()).await.unwrap();
        assert_eq!(bindings.binding("restored-chat").unwrap().nodeId, sourceNodeId);

        complete(storage.clone()).await.unwrap();

        let rebound = CoreNodeBindingStore::new(storage.clone()).await.unwrap();
        assert_eq!(rebound.binding("restored-chat").unwrap().nodeId, "core-new-local");
        assert_eq!(rebound.binding("peer-chat").unwrap().nodeId, "remote-peer");
        assert_eq!(storage.readBytes(&spaceRecord).unwrap(), b"kept membership");
        assert_eq!(identity.identity().unwrap().nodeId, "core-new-local");
        // The restored workspace folder path is now owned by the local node.
        let reboundWorkspace = workspaceStore.getById("rebind-workspace").await.unwrap().unwrap();
        assert_eq!(
            reboundWorkspace.folders[0].path,
            operit_vfs::VfsPath::nodePath("core-new-local", "/virtual/local/main")
        );
        // Re-applying is a no-op once the marker is consumed.
        complete(storage.clone()).await.unwrap();
        assert_eq!(rebound.binding("restored-chat").unwrap().nodeId, "core-new-local");

        drop(workspaceStore);
        drop(identity);
        drop(storage);
        drop(rebound);
        drop(bindings);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Legacy recovery must leave local owners out and preserve the unselected remote binding.
    #[tokio::test]
    async fn legacy_repair_only_moves_the_selected_missing_owner() {
        let root = std::env::temp_dir().join(format!("operit-legacy-rebind-{}", uuid::Uuid::new_v4()));
        let storage = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
        operit_store::CoreSpaceStore::CoreSpaceStore::new(storage.clone()).initialize().await.unwrap();
        let bindings = CoreNodeBindingStore::new(storage.clone()).await.unwrap();
        bindings.createLocal("current").await.unwrap();
        bindings.create("first", "old-a").await.unwrap();
        bindings.create("second", "old-b").await.unwrap();
        assert_eq!(detachedOwners(storage.clone()).await.unwrap(), ["old-a", "old-b"]);
        prepareSnapshotRebind(storage.clone(), "old-a".into()).await.unwrap();
        complete(storage.clone()).await.unwrap();
        assert_eq!(detachedOwners(storage.clone()).await.unwrap(), ["old-b"]);
        assert_eq!(bindings.binding("first").unwrap().nodeId, bindings.binding("current").unwrap().nodeId);
        drop(bindings);
        drop(storage);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Keeps the live identity until startup and retries an interrupted cleanup with the same ID.
    #[tokio::test]
    async fn replacement_is_deferred_retryable_and_preserves_business_data() {
        let root = std::env::temp_dir().join(format!("operit-node-replacement-{}", uuid::Uuid::new_v4()));
        let storage = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
        let identity = CoreNodeIdentityStore::new(storage.clone());
        let original = identity.initialize().await.unwrap();
        let journal = SyncOperationStore::new(storage.clone(), RUNTIME_SYNC_DIR_PATH);
        let oldAuthor = journal.localDeviceId().await.unwrap();
        let bindings = CoreNodeBindingStore::new(storage.clone()).await.unwrap();
        bindings.createLocal("local-chat").await.unwrap();
        bindings.create("remote-chat", "other-node").await.unwrap();
        identity.dataStore().edit(|preferences| {
            preferences.set(&stringPreferencesKey("record"), serde_json::json!({
                "deviceId": original.nodeId,
                "deviceInfo": {"platform": "old platform", "model": "old device", "pairingIncarnation": "old generation"}
            }));
        }).await.unwrap();
        let business = "runtime/data/keep.bin";
        storage.writeBytes(business, b"business bytes").unwrap();
        storage.writeBytes(RUNTIME_LINK_ACCESS_HOST_CONFIG_PATH, b"host preferences").unwrap();
        storage.writeBytes(RUNTIME_LINK_ACCESS_OUTBOUND_SESSIONS_PATH, b"copied pairing").unwrap();
        let member = format!("{RUNTIME_SPACE_MEMBERS_DIR_PATH}/old.preferences.json");
        storage.writeBytes(&member, b"copied membership").unwrap();
        storage.writeBytes(RUNTIME_SPACE_DEVICE_PROFILES_DIR_PATH, b"interrupted cleanup").unwrap();

        let replacement = prepare(storage.clone()).await.unwrap();
        assert_ne!(replacement, original.nodeId);
        assert_eq!(prepare(storage.clone()).await.unwrap(), replacement);
        assert_eq!(identity.identity().unwrap(), original);
        assert_eq!(journal.localDeviceId().await.unwrap(), oldAuthor);
        assert!(complete(storage.clone()).await.is_err());
        assert_eq!(identity.identity().unwrap(), original);
        assert_eq!(prepare(storage.clone()).await.unwrap(), replacement);

        storage.delete(RUNTIME_SPACE_DEVICE_PROFILES_DIR_PATH, false).unwrap();
        complete(storage.clone()).await.unwrap();
        assert_eq!(identity.identity().unwrap().nodeId, replacement);
        assert_eq!(journal.localDeviceId().await.unwrap(), replacement);
        assert_eq!(bindings.binding("local-chat").unwrap().nodeId, replacement);
        assert_eq!(bindings.binding("remote-chat").unwrap().nodeId, "other-node");
        assert_ne!(journal.localDeviceId().await.unwrap(), oldAuthor);
        assert!(!storage.exists(RUNTIME_LINK_ACCESS_OUTBOUND_SESSIONS_PATH).unwrap());
        assert!(!storage.exists(&member).unwrap());
        assert_eq!(storage.readBytes(business).unwrap(), b"business bytes");
        assert_eq!(storage.readBytes(RUNTIME_LINK_ACCESS_HOST_CONFIG_PATH).unwrap(), b"host preferences");
        assert_eq!(identity.dataStore().typedEntry::<serde_json::Value>("record").unwrap().unwrap(),
            serde_json::json!({"deviceId": replacement}));
        complete(storage).await.unwrap();
        assert_eq!(identity.identity().unwrap().nodeId, replacement);
        assert_eq!(bindings.binding("local-chat").unwrap().generation, 2);
        assert!(root.parent().is_some_and(|parent| parent == std::env::temp_dir()));
        assert!(root.file_name().unwrap().to_string_lossy().starts_with("operit-node-replacement-"));
        drop(bindings);
        drop(journal);
        drop(identity);
        std::fs::remove_dir_all(root).unwrap();
    }
}

/// Completes staged node changes before startup creates routers, pairings or Space workers.
pub(super) async fn complete(storage: Arc<dyn RuntimeStorageHost>) -> Result<(), String> {
    completeReplacement(storage.clone()).await?;
    completeSnapshotRebind(storage).await
}

/// Applies a staged full node identity replacement (fresh id, cleared Space/pairing).
async fn completeReplacement(storage: Arc<dyn RuntimeStorageHost>) -> Result<(), String> {
    let identity = CoreNodeIdentityStore::new(storage.clone()).dataStore();
    let Some(replacement) = identity.typedEntry::<Replacement>(REPLACEMENT_KEY).map_err(|error| error.to_string())? else {
        return Ok(());
    };
    for directory in [RUNTIME_LINK_ACCESS_DIR_PATH, RUNTIME_SPACE_MEMBERS_DIR_PATH,
        RUNTIME_SPACE_DEVICE_PROFILES_DIR_PATH, RUNTIME_SPACE_DEVICE_PRESENCE_DIR_PATH, RUNTIME_SPACE_TOPOLOGY_DIR_PATH] {
        for entry in storage.list(directory).map_err(|error| error.to_string())? {
            if entry.isDirectory || [RUNTIME_LINK_ACCESS_IDENTITY_PATH, RUNTIME_LINK_ACCESS_HOST_CONFIG_PATH].contains(&entry.path.as_str()) {
                continue;
            }
            CoreNodeStateStore::newWithStorage(storage.clone(), entry.path).delete().await.map_err(|error| error.to_string())?;
        }
    }
    SyncOperationStore::new(storage.clone(), RUNTIME_SYNC_DIR_PATH).replaceLocalDeviceId(&replacement.nodeId).await.map_err(|error| error.to_string())?;
    identity.edit(|preferences| {
        preferences.set(&stringPreferencesKey("record"), serde_json::json!({"deviceId": replacement.nodeId}));
    }).await.map_err(|error| error.to_string())?;
    CoreNodeBindingStore::new(storage).await?.replaceLocalIdentity(&replacement.previousNodeId).await?;
    identity.edit(|preferences| {
        preferences.remove(&stringPreferencesKey(REPLACEMENT_KEY));
    }).await.map_err(|error| error.to_string())
}

/// Applies a staged snapshot rebind: move the exporting node's Bindings and workspace
/// folder ownership to the local node. Space and pairing data stay untouched because
/// they are already this device's own.
pub(crate) async fn completeSnapshotRebind(storage: Arc<dyn RuntimeStorageHost>) -> Result<(), String> {
    let identity = CoreNodeIdentityStore::new(storage.clone()).dataStore();
    let Some(rebind) = identity.typedEntry::<SnapshotRebind>(SNAPSHOT_REBIND_KEY).map_err(|error| error.to_string())? else {
        return Ok(());
    };
    let localNodeId = CoreNodeIdentityStore::new(storage.clone()).identity()?.nodeId;
    if rebind.sourceNodeId != localNodeId {
        CoreNodeBindingStore::new(storage.clone()).await?.replaceLocalIdentity(&rebind.sourceNodeId).await?;
        WorkspacePreferenceStore::withStorage(storage.clone())
            .rebindFolderOwner(&rebind.sourceNodeId, &localNodeId).await
            .map_err(|error| error.to_string())?;
    }
    clearSnapshotRebind(&CoreNodeIdentityStore::new(storage)).await
}
