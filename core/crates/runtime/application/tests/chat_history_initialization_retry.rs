use std::sync::Arc;

use operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost;
use operit_host_api::{
    HostResult, HostRuntimeAsyncTask, HostRuntimeTask, HostRuntimeTaskSchedulerHost,
    HostRuntimeTurnFuture,
};
use operit_host_native_filesystem::PosixFileSystemHost;
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::ChatEntity::ChatEntity;
use operit_runtime::services::core::ChatHistoryDelegate::ChatSelectionMode;
use operit_runtime::services::ChatServiceCore::ChatServiceCore;
use operit_store::db::AppDatabase::AppDatabase;
use operit_store::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore};
use operit_store::RuntimeStorageHost::{setDefaultRuntimeSqliteHost, setDefaultRuntimeStorageHost};
use operit_store::RuntimeStorePaths::RuntimeStorePaths;
use operit_vfs::VisualFileSystem::VisualFileSystem;

/// Delivers storage notifications inline without starting plugin work in this retry test.
struct RetryScheduler;

impl HostRuntimeTaskSchedulerHost for RetryScheduler {
    /// Supplies a deterministic clock for preference notifications.
    fn monotonicTimeMillis(&self) -> HostResult<u64> { Ok(0) }
    /// Publishes committed preference changes synchronously.
    fn scheduleHostRuntimeTask(&self, _: &str, task: HostRuntimeTask) -> HostResult<()> {
        task();
        Ok(())
    }
    /// Rejects plugin work outside the history initialization boundary.
    fn scheduleHostRuntimeAsyncTask(&self, _: &str, _: HostRuntimeAsyncTask) -> HostResult<()> {
        panic!("history initialization retry must not schedule plugin work")
    }
    /// Rejects cooperative plugin work outside the history initialization boundary.
    fn scheduleHostRuntimeCooperativeAsyncTask(&self, _: &str, _: HostRuntimeAsyncTask) -> HostResult<()> {
        panic!("history initialization retry must not schedule plugin work")
    }
    /// Rejects timers outside the history initialization boundary.
    fn scheduleDelayedHostRuntimeTask(&self, _: &str, _: u64, _: HostRuntimeTask) -> HostResult<()> {
        panic!("history initialization retry must not schedule timers")
    }
    /// Rejects delays outside the history initialization boundary.
    fn waitForHostRuntimeDelay(&self, _: u64) -> HostRuntimeTurnFuture {
        panic!("history initialization retry must not wait for timers")
    }
}

/// A failed initialization stays retryable in the same process: repairing storage recovers the
/// service without a restart, while an unexplained missing selection still reports its error.
#[test]
fn failed_history_initialization_is_retryable_after_storage_recovers() {
    let root = std::env::temp_dir().join(format!("operit-init-retry-{}", uuid::Uuid::new_v4()));
    let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
    setDefaultRuntimeStorageHost(host.clone());
    setDefaultRuntimeSqliteHost(host.clone());
    setDefaultHostRuntimeTaskSchedulerHost(Arc::new(RetryScheduler));
    let paths = RuntimeStorePaths::default();
    let database = AppDatabase::getDatabase(paths.clone()).unwrap();
    database.chatDao().insertChat(ChatEntity::new("live-chat".into(), "Recovered".into(), 1)).unwrap();

    // Select a chat that has neither a business row nor a deletion tombstone.
    let preferences = PreferencesDataStore::new(paths.current_chat_id_preferences_path());
    preferences.edit(|values| {
        values.set(&stringPreferencesKey("current_chat_id"), "missing-chat".to_string());
    }).unwrap();

    let filesystem = Arc::new(
        VisualFileSystem::fromStorage(Arc::new(PosixFileSystemHost::new()), host).unwrap(),
    );
    let mut core = ChatServiceCore::new(ChatSelectionMode::FOLLOW_GLOBAL, filesystem);

    // The unexplained missing selection must still surface its exact error, repeatedly.
    assert_eq!(
        futures_util::FutureExt::now_or_never(core.initializeChatConfiguration()).unwrap().unwrap_err(),
        "Chat does not exist: missing-chat",
    );
    assert!(!core.initialized);
    assert_eq!(
        futures_util::FutureExt::now_or_never(core.initializeChatConfiguration()).unwrap().unwrap_err(),
        "Chat does not exist: missing-chat",
    );
    assert!(!core.initialized);

    // Repair the underlying storage while the process keeps running, then retry the same core.
    database.chatDao().insertChat(ChatEntity::new("missing-chat".into(), "Restored row".into(), 2)).unwrap();
    futures_util::FutureExt::now_or_never(core.initializeChatConfiguration()).unwrap().unwrap();
    assert!(core.initialized);
    assert_eq!(core.chatHistoryDelegate.currentChatIdFlow().value().as_deref(), Some("missing-chat"));

    // Success stays cached: later selection changes must not reopen a settled initialization.
    database.chatDao().insertChat(ChatEntity::new("later-chat".into(), "Later".into(), 3)).unwrap();
    core.chatHistoryDelegate.chatHistoryManager.setCurrentChatId("later-chat".into()).unwrap();
    futures_util::FutureExt::now_or_never(core.initializeChatConfiguration()).unwrap().unwrap();
    assert!(core.initialized);
    assert_eq!(core.chatHistoryDelegate.currentChatIdFlow().value().as_deref(), Some("missing-chat"));
}