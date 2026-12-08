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

/// Real SQLite read failures stay retryable in the same process; success stays cached.
#[test]
fn failed_history_initialization_is_retryable_after_storage_recovers() {
    let root = std::env::temp_dir().join(format!("operit-init-retry-{}", uuid::Uuid::new_v4()));
    let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
    setDefaultRuntimeStorageHost(host.clone());
    setDefaultRuntimeSqliteHost(host.clone());
    setDefaultHostRuntimeTaskSchedulerHost(Arc::new(RetryScheduler));
    let paths = RuntimeStorePaths::default();
    let database = AppDatabase::getDatabaseWithStorage(host.clone(), paths).unwrap();
    database.chatDao().insertChat(ChatEntity::new("restored-chat".into(), "Recovered".into(), 1)).unwrap();
    let filesystem = Arc::new(VisualFileSystem::fromStorage(Arc::new(PosixFileSystemHost::new()), host.clone()).unwrap());
    let mut core = ChatServiceCore::new(ChatSelectionMode::FOLLOW_GLOBAL, filesystem, host.clone(), host.clone());
    core.chatHistoryDelegate.chatHistoryManager.setCurrentChatId("restored-chat".into()).unwrap();

    // Make the canonical business table temporarily unavailable after opening the service.
    // A stale selected id is intentionally cleared by upstream and is not a storage failure.
    database.store().executeBatch("ALTER TABLE chats RENAME TO temporarily_unavailable_chats").unwrap();
    for _ in 0..2 {
        let error = futures_util::FutureExt::now_or_never(core.initializeChatConfiguration()).unwrap().unwrap_err();
        assert!(error.contains("no such table: chats"), "{error}");
        assert!(!core.initialized);
    }
    database.store().executeBatch("ALTER TABLE temporarily_unavailable_chats RENAME TO chats").unwrap();
    futures_util::FutureExt::now_or_never(core.initializeChatConfiguration()).unwrap().unwrap();
    assert!(core.initialized);
    assert_eq!(core.chatHistoryDelegate.currentChatIdFlow().value().as_deref(), Some("restored-chat"));

    database.chatDao().insertChat(ChatEntity::new("later-chat".into(), "Later".into(), 3)).unwrap();
    core.chatHistoryDelegate.chatHistoryManager.setCurrentChatId("later-chat".into()).unwrap();
    futures_util::FutureExt::now_or_never(core.initializeChatConfiguration()).unwrap().unwrap();
    assert!(core.initialized);
    assert_eq!(core.chatHistoryDelegate.currentChatIdFlow().value().as_deref(), Some("restored-chat"));
}
