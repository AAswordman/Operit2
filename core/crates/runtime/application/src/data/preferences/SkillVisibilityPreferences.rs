use operit_store::ExtensionStore::ExtensionStore;
use operit_store::PreferencesDataStore::PreferencesDataStoreError;

/// Owns skill visibility in the same scope as the skill itself.
pub struct SkillVisibilityPreferences {
    store: ExtensionStore,
}

impl SkillVisibilityPreferences {
    /// Creates the facade over an explicit runtime storage host.
    pub fn withStorage(
        storageHost: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
    ) -> Self {
        Self {
            store: ExtensionStore::new(storageHost),
        }
    }

    /// Reads the installed skill's explicitly stored AI visibility.
    #[allow(non_snake_case)]
    pub async fn isSkillVisibleToAi(&self, skillName: &str) -> bool {
        // A concurrent removal/conflict must not panic while AI enumerates tools.
        self.store.record("skill", skillName).await
            .ok().and_then(|record| record.settings["visible"].as_bool()).unwrap_or(false)
    }

    /// Persists AI visibility through the skill's exact owning storage contract.
    #[allow(non_snake_case)]
    pub async fn setSkillVisibleToAi(
        &self,
        skillName: &str,
        visible: bool,
    ) -> Result<(), PreferencesDataStoreError> {
        let store = &self.store;
        let mut record = store
            .record("skill", skillName).await
            .map_err(PreferencesDataStoreError::Message)?;
        record.settings["visible"] = serde_json::json!(visible);
        store
            .setSettings("skill", skillName, record.settings).await
            .map_err(PreferencesDataStoreError::Message)
    }
}
