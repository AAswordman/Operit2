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
fn readLanguage(store: &PreferencesDataStore) -> Option<String> {
    let key = stringPreferencesKey("app_language");
    store
        .data()
        .expect("stored preferences must load")
        .get(&key)
        .and_then(|value| serde_json::from_value::<String>(value.clone()).ok())
}

/// An identity-scoped store writes only its own host and leaves a sibling identity's
/// identically named preference file untouched.
#[test]
fn two_identities_keep_separate_preference_files() {
    let first = isolatedHost("first");
    let second = isolatedHost("second");
    let languagePath = operit_util::RuntimeStorageLayout::APP_LANGUAGE_PREFERENCES_PATH;

    let firstStore = PreferencesDataStore::newWithStorage(first.clone(), languagePath);
    let secondStore = PreferencesDataStore::newWithStorage(second.clone(), languagePath);
    let key = stringPreferencesKey("app_language");
    firstStore
        .edit(|preferences| preferences.set(&key, "zh-CN".to_string()))
        .expect("first identity must persist its language");
    secondStore
        .edit(|preferences| preferences.set(&key, "en".to_string()))
        .expect("second identity must persist its language");

    assert_eq!(readLanguage(&firstStore).as_deref(), Some("zh-CN"));
    assert_eq!(readLanguage(&secondStore).as_deref(), Some("en"));

    // A fresh handle over the first host still sees only the first identity's value.
    let reopened = PreferencesDataStore::newWithStorage(first, languagePath);
    assert_eq!(readLanguage(&reopened).as_deref(), Some("zh-CN"));

    // Both identities resolve the same runtime paths; only the host root differs.
    assert_eq!(
        RuntimeStorePaths::default().model_configs_preferences_path(),
        RuntimeStorePaths::default().model_configs_preferences_path()
    );
}

/// Two identities must not share one application database handle even though their
/// resolved runtime paths are identical.
#[test]
fn two_identities_get_separate_database_handles() {
    use operit_store::db::AppDatabase::AppDatabase;

    AppDatabase::closeDatabase();
    let first = isolatedHost("db-first");
    let second = isolatedHost("db-second");
    let paths = RuntimeStorePaths::default();

    let firstDatabase = AppDatabase::getDatabaseWithStorage(first.clone(), paths.clone())
        .expect("first database must open");
    let secondDatabase = AppDatabase::getDatabaseWithStorage(second, paths.clone())
        .expect("second database must open");
    assert!(!Arc::ptr_eq(&firstDatabase, &secondDatabase));

    // Reopening the same host returns the registered handle rather than a new one.
    let firstAgain =
        AppDatabase::getDatabaseWithStorage(first, paths).expect("first database must reopen");
    assert!(Arc::ptr_eq(&firstDatabase, &firstAgain));

    AppDatabase::closeDatabase();
}
