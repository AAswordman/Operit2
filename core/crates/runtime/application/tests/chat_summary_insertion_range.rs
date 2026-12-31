use std::sync::{Arc, Mutex};

use operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost;
use operit_host_api::{
    HostResult, HostRuntimeAsyncTask, HostRuntimeTask, HostRuntimeTaskSchedulerHost,
    HostRuntimeTurnFuture,
};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::{
    ChatEntity::ChatEntity, ChatMessage::ChatMessage,
    ChatMessageDisplayMode::ChatMessageDisplayMode,
};
use operit_providers::chat::llmprovider::AIService::SendMessageRequest;
use operit_providers::chat::llmprovider::OpenAIProvider::OpenAIProvider;
use operit_providers::chat::llmprovider::ThinkingDialect::RequestThinking;
use operit_providers::runtime_support::ChatConfigurationResult;
use operit_runtime::core::chat::AIMessageManager::AIMessageManager;
use operit_runtime::services::core::ChatHistoryDelegate::{ChatHistoryDelegate, ChatSelectionMode};
use operit_store::db::AppDatabase::AppDatabase;
use operit_store::RuntimeStorageHost::{setDefaultRuntimeSqliteHost, setDefaultRuntimeStorageHost};
use operit_store::RuntimeStorePaths::RuntimeStorePaths;

/// Retains plugin hooks while delivering preference notifications synchronously.
#[derive(Default)]
struct SummaryRangeScheduler(Mutex<Vec<HostRuntimeAsyncTask>>);

impl HostRuntimeTaskSchedulerHost for SummaryRangeScheduler {
    /// Uses a fixed clock for synchronous history operations.
    fn monotonicTimeMillis(&self) -> HostResult<u64> { Ok(0) }
    /// Delivers preference notifications immediately.
    fn scheduleHostRuntimeTask(&self, _: &str, task: HostRuntimeTask) -> HostResult<()> {
        task();
        Ok(())
    }
    /// Retains asynchronous hooks without running a provider.
    fn scheduleHostRuntimeAsyncTask(&self, _: &str, task: HostRuntimeAsyncTask) -> HostResult<()> {
        self.0.lock().unwrap().push(task);
        Ok(())
    }
    /// Retains cooperative work through the same scheduler.
    fn scheduleHostRuntimeCooperativeAsyncTask(&self, name: &str, task: HostRuntimeAsyncTask) -> HostResult<()> {
        self.scheduleHostRuntimeAsyncTask(name, task)
    }
    /// Rejects unexpected timers during synchronous range loading.
    fn scheduleDelayedHostRuntimeTask(&self, _: &str, _: u64, _: HostRuntimeTask) -> HostResult<()> {
        panic!("summary range loading must not schedule timers")
    }
    /// Rejects unexpected waits during synchronous range loading.
    fn waitForHostRuntimeDelay(&self, _: u64) -> HostRuntimeTurnFuture {
        panic!("summary range loading must not wait for timers")
    }
}

/// Projects timestamps for assertions shared by range, compaction and display-window cases.
fn timestamps(messages: &[ChatMessage]) -> Vec<i64> {
    messages.iter().map(|message| message.timestamp).collect()
}

/// Exercises persisted summary ranges, provider requests and guarded writes with one storage fixture.
#[tokio::test]
async fn summary_history_matches_kotlin_for_insertion_and_runtime_requests() {
    let root = std::env::temp_dir().join(format!("operit-summary-range-{}", uuid::Uuid::new_v4()));
    let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
    std::fs::create_dir_all(root.join("runtime")).unwrap();
    setDefaultRuntimeStorageHost(host.clone());
    setDefaultRuntimeSqliteHost(host.clone());
    setDefaultHostRuntimeTaskSchedulerHost(Arc::new(SummaryRangeScheduler::default()));
    let database = AppDatabase::getDatabaseWithStorage(host.clone(), RuntimeStorePaths::default()).await.unwrap();
    let manager = operit_store::repository::ChatHistoryManager::ChatHistoryManager::getInstanceWithStorage(
        host.clone(), host, RuntimeStorePaths::default(),
    ).await.unwrap();
    let mut delegate = ChatHistoryDelegate::withManager(ChatSelectionMode::LOCAL_ONLY, manager);
    for id in ["chat", "other-chat", "long-chat", "source"] {
        database.chatDao().insertChat(ChatEntity::new(id.into(), id.into(), 1)).await.unwrap();
    }
    for (timestamp, sender) in [(10,"user"), (20,"ai"), (30,"summary"), (40,"user"),
        (45,"ai"), (50,"ai"), (60,"summary"), (70,"user"), (80,"ai")] {
        let mut message = ChatMessage::new_with_markdown_timestamp(sender.into(), format!("{sender} at {timestamp}"), timestamp);
        if timestamp == 45 { message.displayMode = ChatMessageDisplayMode::HIDDEN_PLACEHOLDER; }
        delegate.chatHistoryManager.addMessage("chat".into(), message).await.unwrap();
    }
    delegate.chatHistoryManager.addMessage("other-chat".into(),
        ChatMessage::new_with_markdown_timestamp("summary".into(), "Other chat".into(), 75)).await.unwrap();
    let original = delegate.chatHistoryManager.loadChatMessagesRange("chat".into(), "asc".into(), 0, 79).await.unwrap();
    for (before, through, expected) in [
        (None,Some(20),vec![10,20]), (Some(10),None,vec![]),
        (None,Some(50),vec![40,50]), (Some(40),None,vec![]), (Some(50),None,vec![40]),
        (None,Some(80),vec![70,80]), (Some(70),None,vec![]),
        (None,Some(60),vec![]), (Some(60),None,vec![40,50]), (None,None,vec![70,80]),
    ] {
        assert_eq!(timestamps(&delegate.loadMessagesForSummaryInsertion("chat".into(), before, through).await),
            expected, "insertion range {before:?}..{through:?}");
    }
    assert_eq!(delegate.chatHistoryManager.loadChatMessagesRange("chat".into(), "asc".into(), 0, 79).await.unwrap(), original);
    for (through, expected) in [(20,vec![10,20]), (30,vec![30]), (50,vec![30,40,50]),
        (60,vec![60]), (80,vec![60,70,80])] {
        assert_eq!(timestamps(&delegate.getRuntimeChatHistoryUpTo("chat".into(), through).await), expected);
    }
    assert_eq!(timestamps(&delegate.getRuntimeChatHistory("chat".into()).await), vec![60,70,80]);
    assert!(!delegate.hasUserMessage("other-chat".into()).await);
    assert_compaction_request_boundaries(&mut delegate).await;
    assert_guarded_summary_write(&mut delegate).await;
}

/// Exercises the reported 400-message case through persistence, runtime loading and provider JSON.
async fn assert_compaction_request_boundaries(delegate: &mut ChatHistoryDelegate) {
    for index in 1..=400 {
        let sender = if index % 2 == 1 { "user" } else { "ai" };
        delegate.chatHistoryManager.addMessage("long-chat".into(), ChatMessage::new_with_markdown_timestamp(
            sender.into(), format!("original-message-{index:03}"), index * 10,
        )).await.unwrap();
    }
    for (text, before, after) in [("checkpoint-one",3900,Some(3910)), ("checkpoint-two",4000,None)] {
        let summary = delegate.addSummaryMessage(ChatMessage::new_with_markdown_timestamp(
            "summary".into(), text.into(), 99_999,
        ), Some(before), after, "long-chat".into(), None).await.unwrap().unwrap();
        assert!(summary.timestamp > before);
        if let Some(after) = after { assert!(summary.timestamp < after); }
        let context = delegate.getRuntimeChatHistory("long-chat".into()).await;
        assert_eq!(context.len(), if before == 3900 { 11 } else { 1 });
        let encoded = provider_request(context).to_string();
        assert!(encoded.contains(text));
        for index in 1..=400 {
            assert_eq!(encoded.contains(&format!("original-message-{index:03}")), index > before / 10);
        }
    }
    assert!(delegate.hasUserMessage("long-chat".into()).await);
    delegate.chatHistoryManager.addMessage("long-chat".into(),
        ChatMessage::new_with_markdown_timestamp("user".into(), "next-question".into(), 4010)).await.unwrap();
    let current = delegate.getRuntimeChatHistory("long-chat".into()).await;
    assert_eq!(current.len(), 2);
    assert_eq!(current[0].sender, "summary");
    assert_eq!(current[0].displayText(), "checkpoint-two");
    let historical = delegate.getRuntimeChatHistoryUpTo("long-chat".into(), 4000).await;
    assert_eq!(historical.len(), 11);
    for (history, present, absent) in [
        (current, vec!["checkpoint-two","next-question"], vec!["checkpoint-one","original-message-"]),
        (historical, vec!["checkpoint-one","original-message-391"], vec!["checkpoint-two","next-question","original-message-390"]),
    ] {
        let encoded = provider_request(history).to_string();
        for text in present { assert!(encoded.contains(text), "missing {text}"); }
        for text in absent { assert!(!encoded.contains(text), "unexpected {text}"); }
    }
    assert_eq!(delegate.chatHistoryManager.getMessageCountsForChats(&["long-chat".into()]).await.unwrap()["long-chat"], 403);
    assert_display_window_boundaries(delegate).await;
}

/// Reveals distant targets with bounded hydration and leaves missing targets unchanged.
async fn assert_display_window_boundaries(delegate: &mut ChatHistoryDelegate) {
    delegate.currentChatIdFlow.set_value(Some("long-chat".into()));
    let latest = delegate.loadLatestCurrentChatDisplayWindow().await;
    assert_eq!(latest.len(), 20);
    assert_eq!(latest.last().unwrap().timestamp, 4010);
    assert!(delegate.hasOlderDisplayHistory && !delegate.hasNewerDisplayHistory);
    assert!(delegate.revealMessageForCurrentChat(1000).await);
    let window = delegate.currentChatMessagesSnapshot().await;
    assert_eq!((window.len(), window[0].timestamp, window[9].timestamp, window.last().unwrap().timestamp), (20,910,1000,1100));
    assert!(delegate.hasOlderDisplayHistory && delegate.hasNewerDisplayHistory);
    assert!(!delegate.revealMessageForCurrentChat(1005).await);
    assert_eq!(delegate.currentChatMessagesSnapshot().await, window);
    assert!(!delegate.isLoadingDisplayWindow);
    for (older, count, first, last) in [
        (true,40,710,1100), (true,40,510,900), (false,40,710,1100), (false,40,910,1300),
    ] {
        assert!(if older { delegate.loadOlderMessagesForCurrentChat().await } else { delegate.loadNewerMessagesForCurrentChat().await });
        let window = delegate.currentChatMessagesSnapshot().await;
        assert_eq!((window.len(), window[0].timestamp, window.last().unwrap().timestamp), (count,first,last));
    }
    let page = delegate.currentChatMessagesSnapshot().await;
    delegate.publishChatMessage("long-chat", latest.last().unwrap().clone());
    assert_eq!(delegate.currentChatMessagesSnapshot().await, page);
    delegate.loadLatestCurrentChatDisplayWindow().await;
    assert!(delegate.loadOlderMessagesForCurrentChat().await);
    let full = delegate.currentChatMessagesSnapshot().await;
    let next = ChatMessage::new_with_markdown_timestamp("user".into(), "live".into(), 4020);
    delegate.publishChatMessage("long-chat", next.clone());
    let shifted = delegate.currentChatMessagesSnapshot().await;
    assert_eq!(&shifted[..39], &full[1..]);
    assert_eq!(shifted.last(), Some(&next));
    for (target, count, older, newer) in [(10,11,false,true), (4010,10,true,false)] {
        assert!(delegate.revealMessageForCurrentChat(target).await);
        let window = delegate.currentChatMessagesSnapshot().await;
        assert_eq!(window.len(), count);
        assert_eq!((delegate.hasOlderDisplayHistory, delegate.hasNewerDisplayHistory), (older,newer));
        if target == 10 { assert_eq!(window[0].timestamp, 10); }
    }
}

/// Rejects an edited source without consuming a sync sequence, while permitting later appends.
async fn assert_guarded_summary_write(delegate: &mut ChatHistoryDelegate) {
    let manager = delegate.chatHistoryManager.clone();
    for (sender, timestamp) in [("user",10), ("ai",20)] {
        manager.addMessage("source".into(), ChatMessage::new_with_markdown_timestamp(sender.into(), sender.into(), timestamp)).await.unwrap();
    }
    let source = manager.loadRuntimeChatMessages("source".into()).await.unwrap();
    let writer = manager.clone();
    std::thread::spawn(move || edit_summary_source(writer)).join().unwrap();
    let summary = || ChatMessage::new_with_markdown_timestamp("summary".into(), "generated".into(), 99);
    let clock = manager.syncClock().await.unwrap();
    assert!(manager.addSummaryMessageBetweenSliceNeighbors("source".into(), summary(), Some(20), None, Some(&source)).await.unwrap().is_none());
    assert_eq!(manager.syncClock().await.unwrap(), clock);
    assert!(manager.loadRuntimeChatMessages("source".into()).await.unwrap().iter().all(|message| message.sender != "summary"));
    let edited = manager.loadRuntimeChatMessages("source".into()).await.unwrap();
    manager.addMessage("source".into(), ChatMessage::new_with_markdown_timestamp("user".into(), "next".into(), 40)).await.unwrap();
    let active = delegate.currentChatMessagesSnapshot().await;
    let saved = delegate.addSummaryMessage(summary(), Some(20), None, "source".into(), Some(&edited)).await.unwrap().unwrap();
    assert!(saved.timestamp > 20 && saved.timestamp < 40);
    assert_eq!(manager.loadRuntimeChatMessages("source".into()).await.unwrap().last().unwrap().displayText(), "next");
    assert_eq!(delegate.currentChatIdFlow.value().as_deref(), Some("long-chat"));
    assert_eq!(delegate.currentChatMessagesSnapshot().await, active);
}

/// Edits the source through a separate thread's runtime.
#[tokio::main(flavor = "current_thread")]
async fn edit_summary_source(manager: operit_store::repository::ChatHistoryManager::ChatHistoryManager) {
    manager.updateMessage("source".into(),
        ChatMessage::new_with_markdown_timestamp("ai".into(), "edited".into(), 20)).await.unwrap();
}

/// Encodes the real outgoing provider body from the same runtime projection used by chat sends.
fn provider_request(history: Vec<ChatMessage>) -> serde_json::Value {
    let profile = serde_json::json!({
        "id":"model:chat", "name":"Operit", "avatarUri":null, "introPrompt":"",
        "userPreferencesText":"", "openingStatement":"", "ttsConfigId":"voice",
        "modelBinding":{"providerId":"provider", "modelId":"model"},
        "toolAccess":{"enabled":false, "allowedBuiltinTools":[], "allowedPackages":[], "allowedSkills":[], "allowedMcpServers":[]},
        "resources":[]
    });
    let configuration: ChatConfigurationResult = serde_json::from_value(serde_json::json!({
        "contextKey":"context", "historyPolicy":{"isolateParticipants":false, "labelUserMessages":false},
        "profile":profile, "participants":[profile], "executionData":{"version":1}
    })).unwrap();
    let history = AIMessageManager::getMemoryFromMessages(history, &configuration).unwrap();
    OpenAIProvider::new(
        "https://model.invalid/chat/completions".into(),
        "fixture".into(),
        "model".into(),
        "OPENAI".into(),
        Vec::new(),
        false,
    )
    .create_request_body(&SendMessageRequest {
        chat_history: history,
        model_parameters: Vec::new(),
        thinking: RequestThinking::default(),
        stream: false,
        available_tools: Vec::new(),
        preserve_think_in_history: false,
        enable_retry: false,
        on_non_fatal_error: None,
        on_tool_invocation: None,
    })
    .unwrap()
}
