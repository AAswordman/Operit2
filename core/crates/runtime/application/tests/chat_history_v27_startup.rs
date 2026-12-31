use std::fs;
use std::sync::Arc;

use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::PluginExtensionTarget::PluginExtensionTarget;
use operit_runtime::services::core::ChatHistoryDelegate::{ChatHistoryDelegate, ChatSelectionMode};
use operit_store::db::AppDatabase::{AppDatabase, DATABASE_VERSION};
use operit_store::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore};
use operit_store::RuntimeStorageHost::{setDefaultRuntimeSqliteHost, setDefaultRuntimeStorageHost};
use operit_store::RuntimeStorePaths::RuntimeStorePaths;


const VERSION_27_FIXTURE: &str =
    include_str!("../../../persistence/store/src/db/fixtures/version27-chat-records.sql");

/// Starts the real history delegate over a genuine v27 database and nonempty persisted selection without any configuration owner.
#[tokio::test]
async fn version27_selected_unbound_history_starts_and_remains_browsable() {
    let root = std::env::temp_dir().join(format!(
        "operit-history-v27-startup-{}",
        uuid::Uuid::new_v4()
    ));
    let runtimeRoot = root.join("runtime");
    let workspaceRoot = root.join("workspaces");
    fs::create_dir_all(&runtimeRoot).unwrap();
    fs::create_dir_all(&workspaceRoot).unwrap();

    let host = Arc::new(NativeRuntimeStorageHost::new(
        runtimeRoot.clone(),
        workspaceRoot.clone(),
    ));
    setDefaultRuntimeStorageHost(host.clone());
    setDefaultRuntimeSqliteHost(host);
    let paths = RuntimeStorePaths::default();
    let physical = |path: &std::path::Path| runtimeRoot.join(paths.runtime_storage_key(path).unwrap().strip_prefix("runtime/").unwrap());
    let databasePath = physical(&paths.sqlite_database_path());
    let preferencesPath = physical(&paths.current_chat_id_preferences_path());
    fs::create_dir_all(databasePath.parent().unwrap()).unwrap();
    let old = rusqlite::Connection::open(databasePath).unwrap();
    old.execute_batch(VERSION_27_FIXTURE).unwrap();
    old.execute("INSERT INTO chats(id,title,createdAt,updatedAt,\"group\",characterCardName,characterGroupId) VALUES('v27-second','Other old history',300,400,'old-folder','old-card','old-role-group')",[]).unwrap();
    assert_eq!(
        old.query_row("PRAGMA user_version", [], |row| row.get::<_, i32>(0))
            .unwrap(),
        27
    );
    drop(old);
    let preferences = PreferencesDataStore::newWithStoragePath(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), paths.current_chat_id_preferences_path());
    let currentKey = stringPreferencesKey("current_chat_id");
    let untouchedKey = stringPreferencesKey("startup-fixture-pref");
    preferences
        .edit(|values| {
            values.set(&currentKey, "v27-chat".to_string());
            values.set(&untouchedKey, "kept-user-setting".to_string());
        }).await
        .unwrap();
    let preferenceBytes = fs::read(&preferencesPath).unwrap();
    let journal = operit_store::SyncOperationStore::SyncOperationStore::new(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::runtimeStoragePath(&paths.clone().sync_dir()));
    let selectionHistory = async || journal.preferenceHistory().await.unwrap().into_iter()
        .filter(|operation| operation.payload["storagePath"] == operit_util::RuntimeStorageLayout::CURRENT_CHAT_ID_PREFERENCES_PATH)
        .collect::<Vec<_>>();
    let originalSelectionHistory = selectionHistory().await;

    // This integration test process installs no plugin API, hook or AI runtime; startup must only read real history.
    let mut delegate = ChatHistoryDelegate::withManager(ChatSelectionMode::FOLLOW_GLOBAL, operit_store::repository::ChatHistoryManager::ChatHistoryManager::getInstanceWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap());
    delegate.initialize().await.unwrap();
    assert!(delegate.isInitialized);
    assert_eq!(
        delegate.currentChatIdFlow.value().as_deref(),
        Some("v27-chat")
    );
    assert!(delegate.chatConfigurationsFlow.value().is_empty());
    assert_eq!(
        fs::read(&preferencesPath).unwrap(),
        preferenceBytes
    );
    let database = AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths.clone()).await.unwrap();
    assert_eq!(database.store().getUserVersion().await.unwrap(), DATABASE_VERSION);
    let history = delegate
        .chatHistoryManager
        .loadChatHistory("v27-chat".to_string()).await
        .unwrap()
        .unwrap();
    assert_eq!(history.title, "Kept title");
    assert_eq!(history.group.as_deref(), Some("legacy-sidebar"));
    assert_eq!(delegate.chatHistoryManager.loadChatHistory("v27-second".to_string()).await.unwrap().unwrap().group.as_deref(), Some("old-folder"));
    assert_eq!(history.workspaceId.as_deref(), Some("workspace-kept"));
    assert_eq!(
        history.pluginExtensions.get("com.operit.character_cards.migration"),
        Some(&serde_json::json!({
            "characterCardName": "legacy-card",
            "characterGroupId": "legacy-role-group",
        }))
    );
    let messages = delegate.currentChatMessagesSnapshot().await;
    assert_eq!(messages.len(), 1);
    assert_eq!(messages[0].timestamp, 42);
    assert_eq!(messages[0].selectedVariantIndex, 2);
    assert_eq!(messages[0].variantCount, 3);
    assert_eq!(messages[0].displayText(), "variant-two-kept");
    assert!(messages[0].pluginExtensions.is_empty());
    assert_eq!(
        delegate
            .chatHistoryManager
            .readPluginExtension(
                "unregistered-owner",
                &PluginExtensionTarget::Chat {
                    chatId: "v27-chat".to_string()
                }
            ).await
            .unwrap(),
        None
    );

    delegate.initialize().await.unwrap();
    assert_eq!(
        fs::read(&preferencesPath).unwrap(),
        preferenceBytes
    );
    delegate
        .openChatHistory("v27-second".to_string(), false).await
        .unwrap();
    assert_eq!(
        delegate.currentChatIdFlow.value().as_deref(),
        Some("v27-second")
    );
    assert!(delegate.currentChatMessagesSnapshot().await.is_empty());
    assert!(delegate.chatConfigurationsFlow.value().is_empty());
    assert_eq!(
        fs::read(&preferencesPath).unwrap(),
        preferenceBytes
    );
    delegate
        .openChatHistory("v27-chat".to_string(), true).await
        .unwrap();
    assert_eq!(
        delegate.currentChatMessagesSnapshot().await[0].displayText(),
        "variant-two-kept"
    );
    assert_eq!(
        preferences
            .dataFlow()
            .first()
            .unwrap()
            .get(&currentKey)
            .and_then(serde_json::Value::as_str),
        Some("v27-chat")
    );
    assert_eq!(
        preferences
            .dataFlow()
            .first()
            .unwrap()
            .get(&untouchedKey)
            .and_then(serde_json::Value::as_str),
        Some("kept-user-setting")
    );
    let beforeInvalid = fs::read(&preferencesPath).unwrap();
    assert_eq!(
        delegate
            .openChatHistory("missing-chat".to_string(), true).await
            .unwrap_err(),
        "Chat does not exist: missing-chat"
    );
    assert_eq!(
        delegate.currentChatIdFlow.value().as_deref(),
        Some("v27-chat")
    );
    assert_eq!(
        fs::read(&preferencesPath).unwrap(),
        beforeInvalid
    );
    assert!(!delegate
        .chatHistoryManager
        .chatExists("missing-chat".to_string()).await
        .unwrap());
    assert!(delegate.chatConfigurationsFlow.value().is_empty());
    assert_eq!(selectionHistory().await, originalSelectionHistory);
}
