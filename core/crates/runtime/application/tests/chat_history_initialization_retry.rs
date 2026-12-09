use std::sync::Arc;

use operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost;
use operit_host_api::{
    HostResult, HostRuntimeAsyncTask, HostRuntimeTask, HostRuntimeTaskSchedulerHost,
    HostRuntimeTurnFuture,
};
use operit_host_native_filesystem::PosixFileSystemHost;
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::ChatEntity::ChatEntity;
use operit_model::ChatMessage::ChatMessage;
use operit_runtime::services::core::ChatHistoryDelegate::ChatSelectionMode;
use operit_runtime::services::ChatServiceCore::ChatServiceCore;
use operit_store::db::AppDatabase::AppDatabase;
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

/// Retries real history read failures on the same core and clears stale startup selections.
#[test]
fn failed_history_initialization_is_retryable_after_storage_recovers() {
    let root = std::env::temp_dir().join(format!("operit-init-retry-{}", uuid::Uuid::new_v4()));
    let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
    setDefaultHostRuntimeTaskSchedulerHost(Arc::new(RetryScheduler));
    let database = AppDatabase::getDatabaseWithStorage(host.clone(), RuntimeStorePaths::default()).unwrap();
    database.chatDao().insertChat(ChatEntity::new("live-chat".into(), "Recovered".into(), 1)).unwrap();
    database.chatDao().insertChat(ChatEntity::new("later-chat".into(), "Later".into(), 2)).unwrap();
    let filesystem = Arc::new(
        VisualFileSystem::fromStorage(Arc::new(PosixFileSystemHost::new()), host.clone()).unwrap(),
    );
    let mut core = ChatServiceCore::new(
        ChatSelectionMode::FOLLOW_GLOBAL, filesystem.clone(), host.clone(), host.clone(),
    );
    let manager = core.chatHistoryDelegate.chatHistoryManager.clone();
    manager.addMessage("live-chat".into(), ChatMessage::new_with_markdown("ai".into(), "reply".into())).unwrap();
    manager.setCurrentChatId("live-chat".into()).unwrap();
    database.store().executeBatch("UPDATE message_parts SET kind = 'unrecognized' WHERE chatId = 'live-chat'").unwrap();

    // An existing conversation with unreadable messages reports its real error on every attempt.
    assert_eq!(
        futures_util::FutureExt::now_or_never(core.initializeChatConfiguration()).unwrap().unwrap_err(),
        "unknown message-part kind: unrecognized",
    );
    assert!(!core.initialized);
    assert_eq!(
        futures_util::FutureExt::now_or_never(core.currentChatIdFlow()).unwrap().err().unwrap(),
        "unknown message-part kind: unrecognized",
    );
    assert!(!core.initialized);
    assert!(!core.chatHistoryDelegate.isInitialized);

    // Repair storage without replacing the core; the public selection entry must recover.
    database.store().executeBatch("UPDATE message_parts SET kind = 'markdown' WHERE chatId = 'live-chat'").unwrap();
    let selection = futures_util::FutureExt::now_or_never(core.currentChatIdFlow()).unwrap().unwrap();
    assert!(core.initialized);
    assert_eq!(selection.value().as_deref(), Some("live-chat"));
    assert_eq!(core.chatHistoryDelegate.currentChatMessagesSnapshot().len(), 1);

    // Success stays cached: later selection changes must not reopen a settled initialization.
    manager.setCurrentChatId("later-chat".into()).unwrap();
    futures_util::FutureExt::now_or_never(core.initializeChatConfiguration()).unwrap().unwrap();
    assert!(core.initialized);
    assert_eq!(selection.value().as_deref(), Some("live-chat"));

    // A stale selection is cleared by the current startup contract, not treated as a read error.
    manager.setCurrentChatId("missing-chat".into()).unwrap();
    let mut restarted = ChatServiceCore::new(ChatSelectionMode::FOLLOW_GLOBAL, filesystem, host.clone(), host);
    futures_util::FutureExt::now_or_never(restarted.initializeChatConfiguration()).unwrap().unwrap();
    assert!(restarted.initialized);
    assert!(manager.currentChatIdFlow().unwrap().is_none());
    assert!(restarted.chatHistoryDelegate.currentChatIdFlow().value().is_none());
}
