use std::fs;
use std::sync::Arc;

use operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost;
use operit_host_api::{
    HostResult, HostRuntimeAsyncTask, HostRuntimeTask, HostRuntimeTaskSchedulerHost,
    HostRuntimeTurnFuture,
};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::ChatEntity::ChatEntity;
use operit_model::ChatMessage::ChatMessage;
use operit_runtime::services::core::ChatHistoryDelegate::{ChatHistoryDelegate, ChatSelectionMode};
use operit_store::db::AppDatabase::{AppDatabase, DATABASE_VERSION};
use operit_store::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore};
use operit_store::RuntimeStorageHost::{setDefaultRuntimeSqliteHost, setDefaultRuntimeStorageHost};
use operit_store::RuntimeStorePaths::RuntimeStorePaths;
use operit_store::sync::SqlChatSyncStore::SqlChatSyncStore;


/// Delivers preference observers without starting plugin tasks in this isolated startup test.
struct StartupScheduler;

impl HostRuntimeTaskSchedulerHost for StartupScheduler {
    /// Supplies a deterministic clock for preference notifications.
    fn monotonicTimeMillis(&self) -> HostResult<u64> { Ok(0) }
    /// Publishes committed preference changes synchronously.
    fn scheduleHostRuntimeTask(&self, _: &str, task: HostRuntimeTask) -> HostResult<()> {
        task();
        Ok(())
    }
    /// Rejects plugin work outside the startup history boundary.
    fn scheduleHostRuntimeAsyncTask(&self, _: &str, _: HostRuntimeAsyncTask) -> HostResult<()> {
        panic!("history selection restoration must not schedule plugin work")
    }
    /// Rejects cooperative plugin work outside the startup history boundary.
    fn scheduleHostRuntimeCooperativeAsyncTask(&self, _: &str, _: HostRuntimeAsyncTask) -> HostResult<()> {
        panic!("history selection restoration must not schedule plugin work")
    }
    /// Rejects timers outside the startup history boundary.
    fn scheduleDelayedHostRuntimeTask(&self, _: &str, _: u64, _: HostRuntimeTask) -> HostResult<()> {
        panic!("history selection restoration must not schedule timers")
    }
    /// Rejects delays outside the startup history boundary.
    fn waitForHostRuntimeDelay(&self, _: u64) -> HostRuntimeTurnFuture {
        panic!("history selection restoration must not wait for timers")
    }
}

/// Clears stale local selections at startup and restores existing conversations.
#[tokio::test]
async fn missing_selected_chat_is_cleared_at_startup() {
    let root = std::env::temp_dir().join(format!("operit-deleted-selection-{}", uuid::Uuid::new_v4()));
    let runtimeRoot = root.join("runtime");
    let workspaceRoot = root.join("workspaces");
    fs::create_dir_all(&runtimeRoot).unwrap();

    let host = Arc::new(NativeRuntimeStorageHost::new(runtimeRoot.clone(), workspaceRoot.clone()));
    setDefaultRuntimeStorageHost(host.clone());
    setDefaultRuntimeSqliteHost(host);
    setDefaultHostRuntimeTaskSchedulerHost(Arc::new(StartupScheduler));
    let paths = RuntimeStorePaths::default();
    let preferenceKey = paths.runtime_storage_key(&paths.current_chat_id_preferences_path()).unwrap();
    let preferencePath = runtimeRoot.join(preferenceKey.strip_prefix("runtime/").unwrap());
    let database = AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths.clone()).await.unwrap();
    database.chatDao().insertChat(ChatEntity::new("deleted-chat".into(), "Old selection".into(), 1)).await.unwrap();
    database.chatDao().insertChat(ChatEntity::new("live-chat".into(), "Keep this".into(), 2)).await.unwrap();
    let sync = SqlChatSyncStore::newWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), paths.clone(), &database).await.unwrap();
    assert!(sync.deleteChat("deleted-chat").await.unwrap());
    // The fresh database already has the part columns introduced after v28.
    for table in ["message_parts", "sync_sql_message_part_rows"] {
        for column in ["argumentsJson", "providerDataJson", "incomplete"] {
            database.store().executeBatch(&format!("ALTER TABLE {table} DROP COLUMN {column}")).await.unwrap();
        }
    }
    // Recreate the exact pre-fix inconsistency: a retained deletion plus its resurrected business row.
    database.store().executeBatch("INSERT INTO chats(id,title,createdAt,updatedAt) VALUES('deleted-chat','Legacy resurrection',1,1); DROP INDEX index_sync_sql_deletions_chat_lifecycle; PRAGMA user_version=28;").await.unwrap();
    drop(sync);
    drop(database);
    AppDatabase::closeDatabase();

    let preferences = PreferencesDataStore::newWithStoragePath(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), paths.current_chat_id_preferences_path());
    let currentKey = stringPreferencesKey("current_chat_id");
    let untouchedKey = stringPreferencesKey("startup-fixture-pref");
    preferences.edit(|values| {
        values.set(&currentKey, "deleted-chat".to_string());
        values.set(&untouchedKey, "keep-setting".to_string());
    }).await.unwrap();

    let journal = operit_store::SyncOperationStore::SyncOperationStore::new(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::runtimeStoragePath(&paths.clone().sync_dir()));
    let selectionHistory = async || journal.preferenceHistory().await.unwrap().into_iter()
        .filter(|operation| operation.payload["storagePath"] == operit_util::RuntimeStorageLayout::CURRENT_CHAT_ID_PREFERENCES_PATH)
        .collect::<Vec<_>>();
    let originalSelectionHistory = selectionHistory().await;

    let mut delegate = ChatHistoryDelegate::withManager(ChatSelectionMode::FOLLOW_GLOBAL, operit_store::repository::ChatHistoryManager::ChatHistoryManager::getInstanceWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap());
    delegate.initialize().await.unwrap();
    assert!(delegate.isInitialized);
    assert!(delegate.currentChatIdFlow.value().is_none());
    assert!(delegate.currentChatMessagesSnapshot().await.is_empty());
    assert!(delegate.chatHistoryManager.currentChatIdFlow().unwrap().is_none());
    assert!(delegate.chatHistoryManager.chatIsDeleted("deleted-chat").await.unwrap());
    assert!(!delegate.chatHistoryManager.chatExists("deleted-chat".into()).await.unwrap());
    assert!(delegate.chatHistoryManager.chatExists("live-chat".into()).await.unwrap());
    assert_eq!(AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths.clone()).await.unwrap().store().getUserVersion().await.unwrap(), DATABASE_VERSION);
    assert_eq!(preferences.dataFlow().first().unwrap().get(&untouchedKey), Some(&serde_json::json!("keep-setting")));
    assert_eq!(selectionHistory().await, originalSelectionHistory);
    let clearedBytes = fs::read(&preferencePath).unwrap();
    let mut restarted = ChatHistoryDelegate::withManager(ChatSelectionMode::FOLLOW_GLOBAL, operit_store::repository::ChatHistoryManager::ChatHistoryManager::getInstanceWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap());
    restarted.initialize().await.unwrap();
    assert_eq!(fs::read(&preferencePath).unwrap(), clearedBytes);

    delegate.chatHistoryManager.setCurrentChatId("unknown-chat".into()).await.unwrap();
    let mut invalid = ChatHistoryDelegate::withManager(ChatSelectionMode::FOLLOW_GLOBAL, operit_store::repository::ChatHistoryManager::ChatHistoryManager::getInstanceWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap());
    invalid.initialize().await.unwrap();
    assert!(invalid.isInitialized);
    assert!(invalid.chatHistoryManager.currentChatIdFlow().unwrap().is_none());

    delegate.chatHistoryManager.setCurrentChatId("live-chat".into()).await.unwrap();
    let validBytes = fs::read(&preferencePath).unwrap();
    let mut valid = ChatHistoryDelegate::withManager(ChatSelectionMode::FOLLOW_GLOBAL, operit_store::repository::ChatHistoryManager::ChatHistoryManager::getInstanceWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap());
    valid.initialize().await.unwrap();
    assert_eq!(valid.currentChatIdFlow.value().as_deref(), Some("live-chat"));
    let database = AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths).await.unwrap();
    database.chatDao().insertChat(ChatEntity::new("unreadable-chat".into(), "Unreadable history".into(), 3)).await.unwrap();
    valid.chatHistoryManager.addMessage("unreadable-chat".into(), ChatMessage::new_with_markdown("ai".into(), "reply".into())).await.unwrap();
    database.store().executeBatch("UPDATE message_parts SET kind = 'unrecognized' WHERE chatId = 'unreadable-chat'").await.unwrap();
    assert!(valid.openChatHistory("unreadable-chat".into(), true).await.is_err());
    assert_eq!(valid.currentChatIdFlow.value().as_deref(), Some("live-chat"));
    assert_eq!(fs::read(&preferencePath).unwrap(), validBytes);
}
