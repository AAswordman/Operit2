use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost;
use operit_host_api::{
    HostResult, HostRuntimeAsyncTask, HostRuntimeTask, HostRuntimeTaskSchedulerHost,
    HostRuntimeTurnFuture,
};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::{ChatEntity::ChatEntity, ChatMessage::ChatMessage};
use operit_runtime::services::core::ChatHistoryDelegate::{ChatHistoryDelegate, ChatSelectionMode};
use operit_store::RuntimeStorageHost::{setDefaultRuntimeSqliteHost, setDefaultRuntimeStorageHost};
use operit_store::RuntimeStorePaths::RuntimeStorePaths;
use operit_store::db::AppDatabase::AppDatabase;

/// Retains scheduled work so the test can observe dispatch before any JS runtime is started.
#[derive(Default)]
struct NotificationScheduler {
    tasks: Mutex<Vec<(String, HostRuntimeAsyncTask)>>,
}

impl HostRuntimeTaskSchedulerHost for NotificationScheduler {
    fn monotonicTimeMillis(&self) -> HostResult<u64> {
        Ok(0)
    }
    fn scheduleHostRuntimeTask(&self, _: &str, task: HostRuntimeTask) -> HostResult<()> {
        task();
        Ok(())
    }
    fn scheduleHostRuntimeAsyncTask(
        &self,
        name: &str,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        self.tasks.lock().unwrap().push((name.to_string(), task));
        Ok(())
    }
    fn scheduleHostRuntimeCooperativeAsyncTask(
        &self,
        name: &str,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        self.scheduleHostRuntimeAsyncTask(name, task)
    }
    fn scheduleDelayedHostRuntimeTask(
        &self,
        _: &str,
        _: u64,
        _: HostRuntimeTask,
    ) -> HostResult<()> {
        panic!("message persistence must not schedule delayed work")
    }
    fn waitForHostRuntimeDelay(&self, _: u64) -> HostRuntimeTurnFuture {
        panic!("message persistence must not wait for a timer")
    }
}

/// Exercises checkpoint routing during selection changes and notifications after terminal commits.
#[tokio::test]
async fn streaming_checkpoints_preserve_chat_identity_and_only_notify_on_completion() {
    let root = std::env::temp_dir().join(format!(
        "operit-message-completion-{}",
        uuid::Uuid::new_v4()
    ));
    let runtime = root.join("runtime");
    let workspaces = root.join("workspaces");
    std::fs::create_dir_all(&runtime).unwrap();

    let host = Arc::new(NativeRuntimeStorageHost::new(
        runtime.clone(),
        workspaces.clone(),
    ));
    setDefaultRuntimeStorageHost(host.clone());
    setDefaultRuntimeSqliteHost(host);
    let scheduler = Arc::new(NotificationScheduler::default());
    setDefaultHostRuntimeTaskSchedulerHost(scheduler.clone());
    let database = AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), RuntimeStorePaths::default()).await.unwrap();
    database
        .chatDao()
        .insertChat(ChatEntity::new("chat".into(), "Completion test".into(), 1)).await
        .unwrap();
    let mut history = ChatHistoryDelegate::withManager(ChatSelectionMode::FOLLOW_GLOBAL, operit_store::repository::ChatHistoryManager::ChatHistoryManager::getInstanceWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap());
    let placeholder = ChatMessage::new_with_markdown_timestamp("ai".into(), String::new(), 123);
    history.addMessageToChat(placeholder.clone(), Some("chat".into())).await;
    let snapshot = ChatMessage::new_with_markdown_timestamp("ai".into(), "x".repeat(4610), 123);
    for _ in 0..100 {
        history.addMessageToChat(snapshot.clone(), Some("chat".into())).await;
    }
    let parts = database
        .messagePartDao()
        .getPartsForMessage("chat", 123, 0).await
        .unwrap();
    assert_eq!(parts[0].content, "x".repeat(4610));
    assert_eq!(
        database
            .messageDao()
            .getMessageByTimestamp("chat", 123).await
            .unwrap()
            .unwrap()
            .completedAt,
        0
    );
    assert!(
        scheduler.tasks.lock().unwrap().is_empty(),
        "placeholders and checkpoints must not enter plugin notification scheduling"
    );

    let completed = ChatMessage {
        completedAt: 456,
        inputTokens: 13,
        outputTokens: 7,
        ..snapshot
    };
    history
        .commitAssistantMessageSegment("chat".into(), completed, None).await
        .unwrap();
    assert_eq!(
        database
            .messageDao()
            .getMessageByTimestamp("chat", 123).await
            .unwrap()
            .unwrap()
            .completedAt,
        456
    );
    let chat = database.chatDao().getChatById("chat").await.unwrap().unwrap();
    assert_eq!(
        (chat.inputTokens, chat.outputTokens, chat.currentWindowSize),
        (13, 7, 0),
        "terminal commits must account for usage even without a window estimate"
    );
    let tasks = scheduler.tasks.lock().unwrap();
    assert_eq!(
        tasks.len(),
        1,
        "the terminal commit must schedule its notification"
    );
    assert_eq!(tasks[0].0, "operit-toolpkg-notifications");
    drop(tasks);
    assert_checkpoint_stays_in_owning_chat_during_selection_change(&database).await;
    AppDatabase::closeDatabase();
    std::fs::remove_dir_all(root).unwrap();
}

/// Switches the shared selection during the real database write, before the checkpoint is published.
async fn assert_checkpoint_stays_in_owning_chat_during_selection_change(database: &AppDatabase) {
    for chat_id in ["race-a", "race-b"] {
        database
            .chatDao()
            .insertChat(ChatEntity::new(chat_id.into(), chat_id.into(), 1)).await
            .unwrap();
    }
    let mut history = ChatHistoryDelegate::withManager(ChatSelectionMode::LOCAL_ONLY, operit_store::repository::ChatHistoryManager::ChatHistoryManager::getInstanceWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap());
    let original =
        ChatMessage::new_with_markdown_timestamp("ai".into(), "first chat reply".into(), 2001);
    let other =
        ChatMessage::new_with_markdown_timestamp("ai".into(), "second chat reply".into(), 2002);
    history.addMessageToChat(original.clone(), Some("race-a".into())).await;
    history.addMessageToChat(other.clone(), Some("race-b".into())).await;
    let first_flow = history.chatMessageFlowForChat("race-a".into()).await;
    let second_flow = history.chatMessageFlowForChat("race-b".into()).await;
    let second_messages = second_flow.value();
    assert_eq!(second_messages.len(), 1);
    assert_eq!(second_messages[0].displayText(), other.displayText());
    history.currentChatIdFlow.set_value(Some("race-a".into()));
    let mut writer = history.clone_for_core();
    let selection = history.currentChatIdFlow.clone();
    let switched = Arc::new(AtomicBool::new(false));
    let switched_for_observer = switched.clone();
    database
        .store()
        .addInvalidationObserver(async move |_| {
            if !switched_for_observer.swap(true, Ordering::SeqCst) {
                selection.set_value(Some("race-b".into()));
            }
            Ok(())
        })
        .unwrap();

    let checkpoint = ChatMessage::new_with_markdown_timestamp(
        "ai".into(),
        "updated first chat reply".into(),
        2001,
    );
    writer.addMessageToChat(checkpoint.clone(), Some("race-a".into())).await;

    assert!(
        switched.load(Ordering::SeqCst),
        "selection must change inside persistence"
    );
    assert_eq!(history.currentChatIdFlow.value().as_deref(), Some("race-b"));
    assert_eq!(first_flow.value(), vec![checkpoint.clone()]);
    assert_eq!(
        second_flow.value(),
        second_messages,
        "a checkpoint must not enter the newly selected chat"
    );
    assert!(
        database
            .messageDao()
            .getMessageByTimestamp("race-b", 2001).await
            .unwrap()
            .is_none()
    );

    // Subsequent background checkpoints must also stay in the original chat.
    let next = ChatMessage::new_with_markdown_timestamp(
        "ai".into(),
        "next first chat checkpoint".into(),
        2001,
    );
    writer.addMessageToChat(next.clone(), Some("race-a".into())).await;
    assert_eq!(first_flow.value(), vec![next]);
    assert_eq!(second_flow.value(), second_messages);

    let completed = ChatMessage {
        completedAt: 3000,
        ..checkpoint
    };
    writer
        .commitAssistantMessageSegment("race-a".into(), completed, None).await
        .unwrap();
    assert_eq!(first_flow.value()[0].completedAt, 3000);
    assert_eq!(second_flow.value(), second_messages);
}
