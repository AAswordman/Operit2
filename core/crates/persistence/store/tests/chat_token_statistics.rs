//! Conversation accounting follows persisted assistant usage, including interrupted replies.
use std::sync::Arc;

use operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost;
use operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost;
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::{ChatEntity::ChatEntity, ChatMessage::ChatMessage};
use operit_store::{
    db::AppDatabase::AppDatabase,
    repository::ChatHistoryManager::ChatHistoryManager,
    sync::SqlChatSyncStore::{ChatSyncPayload, SqlChatSyncStore},
    CoreNodeIdentityStore::CoreNodeIdentityStore,
    RuntimeStorageHost::{setDefaultRuntimeSqliteHost, setDefaultRuntimeStorageHost},
    RuntimeStorePaths::RuntimeStorePaths,
    SyncOperationStore::SyncClock,
};


/// Exercises the repository and its persisted/synchronized totals through a real storage host.
#[tokio::test]
async fn assistant_usage_updates_conversation_totals_once_with_or_without_a_window() {
    let root = std::env::temp_dir().join(format!("operit-chat-tokens-{}", uuid::Uuid::new_v4()));
    let runtime = root.join("runtime");
    let workspaces = root.join("workspaces");
    std::fs::create_dir_all(&runtime).unwrap();
    let paths = RuntimeStorePaths::default();

    let host = Arc::new(NativeRuntimeStorageHost::new(runtime, workspaces));
    setDefaultRuntimeStorageHost(host.clone());
    setDefaultRuntimeSqliteHost(host.clone());
    CoreNodeIdentityStore::new(host)
        .writeNodeId("token-statistics-source".into()).await
        .unwrap();
    setDefaultHostRuntimeTaskSchedulerHost(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
    let database = AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths.clone()).await.unwrap();
    let manager = ChatHistoryManager::getInstanceWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths.clone()).await.unwrap();
    for id in ["chat", "other"] {
        database
            .chatDao()
            .insertChat(ChatEntity::new(id.into(), id.into(), 1)).await
            .unwrap();
    }
    manager
        .updateChatTokenCounts("chat".into(), 100, 20, 120).await
        .unwrap();
    let assert_totals = async |input, output, window| {
        let chat = manager.loadChatHistory("chat".into()).await.unwrap().unwrap();
        assert_eq!(
            (chat.inputTokens, chat.outputTokens, chat.currentWindowSize),
            (input, output, window)
        );
        let other = manager.loadChatHistory("other".into()).await.unwrap().unwrap();
        assert_eq!((other.inputTokens, other.outputTokens), (0, 0));
    };
    let mut interrupted =
        ChatMessage::new_with_markdown_timestamp("ai".into(), "partial".into(), 10);
    manager
        .addMessage("chat".into(), interrupted.clone()).await
        .unwrap();
    interrupted.inputTokens = 200;
    interrupted.outputTokens = 37;
    interrupted.cachedInputTokens = 80;
    interrupted.completedAt = 11;
    manager
        .commitAssistantMessageSegment("chat".into(), interrupted.clone(), None).await
        .unwrap();
    assert_totals(300, 57, 120).await;
    // A repeated final/presentation commit must not charge the same reply twice.
    manager
        .commitAssistantMessageSegment("chat".into(), interrupted.clone(), None).await
        .unwrap();
    assert_totals(300, 57, 120).await;

    // An asynchronous summary can change the window between terminal commits.
    manager.updateChatContextWindow("chat".into(), 40).await.unwrap();
    let mut failed =
        ChatMessage::new_with_markdown_timestamp("ai".into(), "failed partial".into(), 20);
    manager.addMessage("chat".into(), failed.clone()).await.unwrap();
    failed.inputTokens = 50;
    failed.outputTokens = 5;
    failed.completedAt = 21;
    manager
        .commitAssistantMessageSegment("chat".into(), failed, None).await
        .unwrap();
    assert_totals(350, 62, 40).await;

    let mut completed =
        ChatMessage::new_with_markdown_timestamp("ai".into(), "complete".into(), 30);
    manager
        .addMessage("chat".into(), completed.clone()).await
        .unwrap();
    completed.inputTokens = 150;
    completed.outputTokens = 25;
    completed.completedAt = 31;
    manager
        .commitAssistantMessageSegment("chat".into(), completed.clone(), Some(210)).await
        .unwrap();
    assert_totals(500, 87, 210).await;
    // A later correction adds only the difference, preserving other replies' usage.
    interrupted.outputTokens = 40;
    manager
        .commitAssistantMessageSegment("chat".into(), interrupted, None).await
        .unwrap();
    assert_totals(500, 90, 210).await;

    let sync = SqlChatSyncStore::newWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), paths.clone(), &database).await.unwrap();
    let operations = sync.operationsSince(&SyncClock::empty(), &[], 100).await.unwrap();
    let payload: ChatSyncPayload =
        serde_json::from_value(operations.last().unwrap().payload.clone()).unwrap();
    assert_eq!(
        (
            payload.chatRows[0].inputTokens,
            payload.chatRows[0].outputTokens
        ),
        (500, 90)
    );
    assert_eq!(
        (
            payload.messageRows[0].inputTokens,
            payload.messageRows[0].outputTokens
        ),
        (200, 40)
    );
    AppDatabase::closeDatabase();
    let reopened = AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), paths).await.unwrap();
    let chat = reopened.chatDao().getChatById("chat").await.unwrap().unwrap();
    assert_eq!(
        (chat.inputTokens, chat.outputTokens, chat.currentWindowSize),
        (500, 90, 210)
    );
    AppDatabase::closeDatabase();
    std::fs::remove_dir_all(root).unwrap();
}
