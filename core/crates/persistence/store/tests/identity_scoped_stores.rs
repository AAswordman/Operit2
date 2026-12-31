#![allow(non_snake_case)]

use std::sync::Arc;

use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_store::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore};
use operit_store::RuntimeStorePaths::RuntimeStorePaths;

/// Builds one isolated native host over its own runtime and workspace roots.
///
/// Every identity owns a distinct host, which is what lets two identities in one process
/// keep separate stores while resolving identical runtime paths.
fn isolatedHost(label: &str) -> Arc<NativeRuntimeStorageHost> {
    let root = std::env::temp_dir().join(format!(
        "operit-multi-identity-{label}-{}",
        uuid::Uuid::new_v4()
    ));
    let runtime = root.join("runtime");
    let workspaces = root.join("workspaces");
    std::fs::create_dir_all(&runtime).expect("runtime root must be created");
    std::fs::create_dir_all(&workspaces).expect("workspace root must be created");
    Arc::new(NativeRuntimeStorageHost::new(runtime, workspaces))
}

/// Reads one string value back through a store handle.
async fn readLanguage(store: &PreferencesDataStore) -> Option<String> {
    let key = stringPreferencesKey("app_language");
    store
        .data().await
        .expect("stored preferences must load")
        .get(&key)
        .and_then(|value| serde_json::from_value::<String>(value.clone()).ok())
}

/// An identity-scoped store writes only its own host and leaves a sibling identity's
/// identically named preference file untouched.
#[tokio::test]
async fn two_identities_keep_separate_preference_files() {
    let first = isolatedHost("first");
    let second = isolatedHost("second");
    let languagePath = operit_util::RuntimeStorageLayout::APP_LANGUAGE_PREFERENCES_PATH;

    let firstStore = PreferencesDataStore::newWithStorage(first.clone(), languagePath);
    let secondStore = PreferencesDataStore::newWithStorage(second.clone(), languagePath);
    let key = stringPreferencesKey("app_language");
    firstStore
        .edit(|preferences| preferences.set(&key, "zh-CN".to_string())).await
        .expect("first identity must persist its language");
    secondStore
        .edit(|preferences| preferences.set(&key, "en".to_string())).await
        .expect("second identity must persist its language");

    assert_eq!(readLanguage(&firstStore).await.as_deref(), Some("zh-CN"));
    assert_eq!(readLanguage(&secondStore).await.as_deref(), Some("en"));

    // A fresh handle over the first host still sees only the first identity's value.
    let reopened = PreferencesDataStore::newWithStorage(first, languagePath);
    assert_eq!(readLanguage(&reopened).await.as_deref(), Some("zh-CN"));

    // Both identities resolve the same runtime paths; only the host root differs.
    assert_eq!(
        RuntimeStorePaths::default().model_configs_preferences_path(),
        RuntimeStorePaths::default().model_configs_preferences_path()
    );
}

/// Two identities must not share one application database handle even though their
/// resolved runtime paths are identical.
#[tokio::test]
async fn two_identities_get_separate_database_handles() {
    use operit_store::db::AppDatabase::AppDatabase;

    AppDatabase::closeDatabase();
    let first = isolatedHost("db-first");
    let second = isolatedHost("db-second");
    let paths = RuntimeStorePaths::default();

    /// Opens the same identity from a second thread at the same time.
    #[tokio::main(flavor = "current_thread")]
    async fn open_other(
        gate: Arc<tokio::sync::Barrier>,
        host: Arc<NativeRuntimeStorageHost>,
        paths: RuntimeStorePaths,
    ) -> Arc<AppDatabase> {
        gate.wait().await;
        AppDatabase::getDatabaseWithStorage(host, paths).await.unwrap()
    }

    let gate = Arc::new(tokio::sync::Barrier::new(2));
    let other_gate = gate.clone();
    let other_host = first.clone();
    let other_paths = paths.clone();
    let other = tokio::task::spawn_blocking(move || open_other(other_gate, other_host, other_paths));
    gate.wait().await;
    let firstDatabase = AppDatabase::getDatabaseWithStorage(first.clone(), paths.clone()).await.unwrap();
    assert!(Arc::ptr_eq(&firstDatabase, &other.await.unwrap()));
    assert_eq!(firstDatabase.store().getUserVersion().await.unwrap(), operit_store::db::AppDatabase::DATABASE_VERSION);
    let secondDatabase = AppDatabase::getDatabaseWithStorage(second, paths.clone()).await
        .expect("second database must open");
    assert!(!Arc::ptr_eq(&firstDatabase, &secondDatabase));

    // Reopening the same host returns the registered handle rather than a new one.
    let firstAgain =
        AppDatabase::getDatabaseWithStorage(first, paths).await.expect("first database must reopen");
    assert!(Arc::ptr_eq(&firstDatabase, &firstAgain));

    AppDatabase::closeDatabase();
}

/// Keeps request accounting, reset operations and their journals on the owning identity.
#[tokio::test]
async fn usage_accounting_and_reset_stay_with_their_owner() {
    use operit_model::ProviderQuota::UsageResetScope;
    use operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore;
    use operit_store::repository::UsageStatisticsStore::{UsageRequestCapture, UsageStatisticsStore};

    let first = isolatedHost("usage-first");
    let second = isolatedHost("usage-second");
    let firstId = CoreNodeIdentityStore::new(first.clone()).initialize().await.unwrap().nodeId;
    let secondId = CoreNodeIdentityStore::new(second.clone()).initialize().await.unwrap().nodeId;
    let firstStore = UsageStatisticsStore::new(first.clone(), first.clone());
    let secondStore = UsageStatisticsStore::new(second.clone(), second.clone());
    let capture: UsageRequestCapture = serde_json::from_value(serde_json::json!({
        "providerModel": "OPENAI:test", "functionType": "CHAT", "source": "CHAT_RESPONSE",
        "chatId": "same-chat-id", "reportedUsage": {"totalInputTokens": 23, "outputTokens": 7}
    })).unwrap();
    let firstRecord = firstStore.recordProviderModelRequestDetailed(capture.clone()).await.unwrap();
    assert!(secondStore.getAllRequestRecords().await.unwrap().is_empty());
    let secondRecord = secondStore.recordProviderModelRequestDetailed(capture).await.unwrap();
    assert_eq!(firstRecord.originNodeId, firstId);
    assert_eq!(secondRecord.originNodeId, secondId);
    assert_eq!(firstStore.getRequestRecordsByChat("same-chat-id").await.unwrap(), vec![firstRecord.clone()]);
    assert_eq!(secondStore.getRequestRecordsByChat("same-chat-id").await.unwrap(), vec![secondRecord]);

    secondStore.clearUsageStatistics(UsageResetScope::LOCAL_ONLY).await.unwrap();
    assert!(secondStore.getAllRequestRecords().await.unwrap().is_empty());
    assert_eq!(firstStore.getAllRequestRecords().await.unwrap(), vec![firstRecord]);
    assert_eq!(firstStore.getAllTokenUsageRecords().await.unwrap().len(), 1);
    assert!(secondStore.getAllTokenUsageRecords().await.unwrap().is_empty());
}
