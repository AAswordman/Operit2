//! Checks preference ownership when the device catalog uses another runtime's storage.

use operit_host_api::RuntimeStorageHost;
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_runtime::data::preferences::{
    ApiPreferences::ApiPreferences, ModelConfigManager::ModelConfigManager,
};
use operit_store::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore};
use std::sync::Arc;

/// Connection diagnostics must read the API settings of their owner, including read errors.
#[tokio::test]
async fn connection_diagnostics_use_their_own_storage() {
    let root = std::env::temp_dir().join(format!("operit-storage-ownership-{}", uuid::Uuid::new_v4()));
    let first: Arc<dyn RuntimeStorageHost> = Arc::new(NativeRuntimeStorageHost::new(
        root.join("first/runtime"), root.join("first/workspaces"),
    ));
    let second: Arc<dyn RuntimeStorageHost> = Arc::new(NativeRuntimeStorageHost::new(
        root.join("second/runtime"), root.join("second/workspaces"),
    ));
    operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(first.clone());
    let first_models = ModelConfigManager::withStorage(first.clone());
    let second_models = ModelConfigManager::withStorage(second.clone());
    let first_provider = first_models
        .createProvider("First".into(), "OPENAI".into(), "https://example.test/v1".into())
        .await
        .unwrap();
    let second_provider = second_models
        .createProvider("Second".into(), "OPENAI".into(), "https://example.test/v1".into())
        .await
        .unwrap();

    ApiPreferences::withStorage(first.clone()).saveDisableStreamOutput(false).await.unwrap();
    ApiPreferences::withStorage(second.clone()).saveDisableStreamOutput(true).await.unwrap();
    assert!(first_models.getModelConnectionTestResults(&first_provider).await.unwrap().is_empty());
    assert!(second_models.getModelConnectionTestResults(&second_provider).await.unwrap().is_empty());
    assert!(second_models.getProviderProfile(&first_provider).await.is_err());

    // Corrupt only the first owner's setting: the second must remain readable.
    PreferencesDataStore::newWithStorage(first, operit_util::OperitPaths::API_PREFERENCES_PATH)
        .edit(|preferences| {
            preferences.set(&stringPreferencesKey("disable_stream_output"), "invalid".to_string());
        })
        .await
        .unwrap();
    assert!(first_models.getModelConnectionTestResults(&first_provider).await.is_err());
    assert!(second_models.getModelConnectionTestResults(&second_provider).await.unwrap().is_empty());
    drop((first_models, second_models));
    std::fs::remove_dir_all(root).unwrap();
}
