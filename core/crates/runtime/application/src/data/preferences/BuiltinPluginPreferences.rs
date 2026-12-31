use std::sync::Arc;

use operit_host_api::RuntimeStorageHost;
use operit_store::ExtensionStore::ExtensionStore;
use serde_json::json;

const CHARACTERS: &str = "com.operit.character_cards";
const CODING: &str = "com.operit.coding_suite";

/// Seeds the requested environment after onboarding only when the installation has no package state.
pub(crate) async fn initialize(storage: Arc<dyn RuntimeStorageHost>) -> Result<(), String> {
    let store = ExtensionStore::new(storage.clone());
    if !store.records("package").await?.is_empty() {
        return Ok(());
    }
    for path in [
        operit_util::RuntimeStorageLayout::PACKAGE_MANAGER_PREFERENCES_PATH,
    ] {
        if storage.exists(path).map_err(|error| error.to_string())? {
            return Ok(());
        }
    }
    let onboarding = super::OnboardingPreferences::OnboardingPreferences::store(storage.clone());
    if onboarding
        .data().await
        .map_err(|error| error.to_string())?
        .get(&operit_store::PreferencesDataStore::stringPreferencesKey(
            "ai_setup_guide_seen",
        ))
        .and_then(serde_json::Value::as_bool)
        != Some(true)
    {
        return Ok(());
    }
    setEnvironment(&store, false).await
}

/// Activates imported characters and removes the coding environment's suspension.
pub(crate) async fn enableImportedCharacters(storage: Arc<dyn RuntimeStorageHost>) -> Result<(), String> {
    setEnvironment(&ExtensionStore::new(storage), true).await
}

/// Persists explicit container flags while retaining installation ownership and child settings.
async fn setEnvironment(store: &ExtensionStore, characters: bool) -> Result<(), String> {
    let records = store.activeRecords("package").await?;
    for (id, enabled) in [(CHARACTERS, characters), (CODING, !characters)] {
        let mut settings = match records.iter().find(|record| record.id == id) {
            Some(record) => record.settings.clone(),
            None => {
                store.registerDevice("package", id, "", json!({
                    "builtin": true, "members": [id], "enabledNames": [], "disabledNames": [],
                    "subpackageStates": {}, "order": 0,
                    "installationId": uuid::Uuid::new_v4().simple().to_string(),
                })).await?;
                store.record("package", id).await?.settings
            }
        };
        for (field, active) in [("enabledNames", enabled), ("disabledNames", !enabled)] {
            let mut names: Vec<String> = serde_json::from_value(settings[field].clone())
                .map_err(|error| error.to_string())?;
            names.retain(|name| name != id);
            if active {
                names.push(id.to_string());
            }
            settings[field] = json!(names);
        }
        store.setSettings("package", id, settings).await?;
    }
    Ok(())
}
