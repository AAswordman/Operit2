use std::sync::Arc;

use operit_host_api::RuntimeStorageHost;
use operit_store::CoreNodeBindingStore::CoreNodeBindingStore;
use operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore;
use operit_store::PreferencesDataStore::{stringPreferencesKey, CoreNodeStateStore, PreferencesDataStoreError};
use operit_store::SyncOperationStore::SyncOperationStore;
use operit_util::RuntimeStorageLayout::*;

const REPLACEMENT_KEY: &str = "pendingNodeIdentityReplacement";

#[derive(serde::Deserialize, serde::Serialize)]
struct Replacement {
    previousNodeId: String,
    nodeId: String,
}

/// Stages one replacement while the running Core keeps its current identity until restart.
pub(super) fn prepare(storage: Arc<dyn RuntimeStorageHost>) -> Result<String, String> {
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
    }).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_host_native_storage::NativeRuntimeStorageHost;

    /// Keeps the live identity until startup and retries an interrupted cleanup with the same ID.
    #[test]
    fn replacement_is_deferred_retryable_and_preserves_business_data() {
        let root = std::env::temp_dir().join(format!("operit-node-replacement-{}", uuid::Uuid::new_v4()));
        let storage = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
        let identity = CoreNodeIdentityStore::new(storage.clone());
        let original = identity.initialize().unwrap();
        let journal = SyncOperationStore::new(storage.clone(), RUNTIME_SYNC_DIR_PATH);
        let oldAuthor = journal.localDeviceId().unwrap();
        let bindings = CoreNodeBindingStore::new(storage.clone()).unwrap();
        bindings.createLocal("local-chat").unwrap();
        bindings.create("remote-chat", "other-node").unwrap();
        identity.dataStore().edit(|preferences| {
            preferences.set(&stringPreferencesKey("record"), serde_json::json!({
                "deviceId": original.nodeId,
                "deviceInfo": {"platform": "old platform", "model": "old device", "pairingIncarnation": "old generation"}
            }));
        }).unwrap();
        let business = "runtime/data/keep.bin";
        storage.writeBytes(business, b"business bytes").unwrap();
        storage.writeBytes(RUNTIME_LINK_ACCESS_HOST_CONFIG_PATH, b"host preferences").unwrap();
        storage.writeBytes(RUNTIME_LINK_ACCESS_OUTBOUND_SESSIONS_PATH, b"copied pairing").unwrap();
        let member = format!("{RUNTIME_SPACE_MEMBERS_DIR_PATH}/old.preferences.json");
        storage.writeBytes(&member, b"copied membership").unwrap();
        storage.writeBytes(RUNTIME_SPACE_DEVICE_PROFILES_DIR_PATH, b"interrupted cleanup").unwrap();

        let replacement = prepare(storage.clone()).unwrap();
        assert_ne!(replacement, original.nodeId);
        assert_eq!(prepare(storage.clone()).unwrap(), replacement);
        assert_eq!(identity.identity().unwrap(), original);
        assert_eq!(journal.localDeviceId().unwrap(), oldAuthor);
        assert!(complete(storage.clone()).is_err());
        assert_eq!(identity.identity().unwrap(), original);
        assert_eq!(prepare(storage.clone()).unwrap(), replacement);

        storage.delete(RUNTIME_SPACE_DEVICE_PROFILES_DIR_PATH, false).unwrap();
        complete(storage.clone()).unwrap();
        assert_eq!(identity.identity().unwrap().nodeId, replacement);
        assert_eq!(journal.localDeviceId().unwrap(), replacement);
        assert_eq!(bindings.binding("local-chat").unwrap().nodeId, replacement);
        assert_eq!(bindings.binding("remote-chat").unwrap().nodeId, "other-node");
        assert_ne!(journal.localDeviceId().unwrap(), oldAuthor);
        assert!(!storage.exists(RUNTIME_LINK_ACCESS_OUTBOUND_SESSIONS_PATH).unwrap());
        assert!(!storage.exists(&member).unwrap());
        assert_eq!(storage.readBytes(business).unwrap(), b"business bytes");
        assert_eq!(storage.readBytes(RUNTIME_LINK_ACCESS_HOST_CONFIG_PATH).unwrap(), b"host preferences");
        assert_eq!(identity.dataStore().typedEntry::<serde_json::Value>("record").unwrap().unwrap(),
            serde_json::json!({"deviceId": replacement}));
        complete(storage).unwrap();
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

/// Completes a staged replacement before startup creates routers, pairings or Space workers.
pub(super) fn complete(storage: Arc<dyn RuntimeStorageHost>) -> Result<(), String> {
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
            CoreNodeStateStore::newWithStorage(storage.clone(), entry.path).delete().map_err(|error| error.to_string())?;
        }
    }
    SyncOperationStore::new(storage.clone(), RUNTIME_SYNC_DIR_PATH).replaceLocalDeviceId(&replacement.nodeId).map_err(|error| error.to_string())?;
    identity.edit(|preferences| {
        preferences.set(&stringPreferencesKey("record"), serde_json::json!({"deviceId": replacement.nodeId}));
    }).map_err(|error| error.to_string())?;
    CoreNodeBindingStore::new(storage)?.replaceLocalIdentity(&replacement.previousNodeId)?;
    identity.edit(|preferences| {
        preferences.remove(&stringPreferencesKey(REPLACEMENT_KEY));
    }).map_err(|error| error.to_string())
}
