//! Drives the real summary coordinator through a paused provider response and persisted edits.
use super::*;
use operit_model::ChatEntity::ChatEntity;
use operit_model::ModelConfigData::{ApiProviderType, ModelProfile, ProviderProfile};
use operit_store::RuntimeStorePaths::RuntimeStorePaths;

#[path = "../../../tests/support/summary_http.rs"]
mod summary_http;
use summary_http::SummaryHttpHost;

/// A retry must replace abandoned text, and reasoning must never appear in the summary preview.
#[tokio::test]
async fn summary_preview_mirrors_only_accepted_markdown() {
    use operit_model::AiResponseStream::{AiResponseEvent, SharedAiResponseStream};
    use operit_model::MessagePart::MessagePartKind;
    use operit_providers::chat::llmprovider::AIService::{collect_response_text_observed, response_stream_from_events};
    let stream = response_stream_from_events(vec![
        AiResponseEvent::Text { kind: MessagePartKind::Thinking, text: "private".into() },
        AiResponseEvent::Checkpoint("start".into()),
        AiResponseEvent::text("abandoned"),
        AiResponseEvent::Restore("start".into()),
        AiResponseEvent::text("first "),
        AiResponseEvent::text("line"),
    ]);
    let preview = SharedAiResponseStream::new();
    let result = collect_response_text_observed(stream, Some(&preview), || {}).await.unwrap();
    let parts = preview.current_parts();
    assert_eq!(result, "first line");
    assert_eq!(parts.len(), 1);
    assert_eq!(parts[0].content, result);
}

/// Uses an actual streaming provider response to reproduce navigation and history-edit races.
#[test]
fn generated_summary_follows_source_chat_and_rejects_edited_history() {
    // Application hosts are process-wide; isolate this real-provider fixture from other unit tests.
    if std::env::var_os("OPERIT_SUMMARY_FIXTURE_CHILD").is_none() {
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["generated_summary_follows_source_chat_and_rejects_edited_history", "--test-threads=1"])
            .env("OPERIT_SUMMARY_FIXTURE_CHILD", "1").status().unwrap();
        assert!(status.success());
        return;
    }
    std::thread::Builder::new().stack_size(16 * 1024 * 1024).spawn(|| {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
            use crate::core::application::OperitApplication::OperitApplication;
            use crate::core::chat::ChatRuntimeSlot::ChatRuntimeSlot;
            use crate::data::preferences::ModelConfigManager::ModelConfigManager;
            use crate::data::preferences::FunctionalConfigManager::FunctionalConfigManager;
            use operit_host_api::HostManager::HostManager;
            let root = std::env::temp_dir().join(format!("operit-summary-lifecycle-{}", uuid::Uuid::new_v4()));
            let storage = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
                root.join("runtime"), root.join("workspaces")));
            let http = Arc::new(SummaryHttpHost::default());
            let mut host = HostManager::withFileSystemHost(Arc::new(operit_host_native_filesystem::PosixFileSystemHost::new()))
                .withRuntimeStorageHost(storage.clone());
            host.runtimeSqliteHost = Some(storage.clone());
            host.httpHost = Some(http.clone());
            host.hostJavaScriptRuntimeHost = Some(Arc::new(operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new()));
            host.hostRuntimeTaskSchedulerHost = Some(Arc::new(operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new()));
            let app = OperitApplication::newWithContext(host).await;
            let models = ModelConfigManager::withStorage(storage.clone());
            let mut provider = ProviderProfile::new("fixture".into(), "Fixture".into(),
                ApiProviderType::OPENAI_GENERIC, "https://summary.invalid/v1/chat/completions".into());
            provider.apiKey = "fixture".into();
            let mut model = ModelProfile::new("fixture-model".into());
            model.custom = true;
            provider.models.push(model);
            models.importAllProvidersFromBackupContent(&serde_json::to_string(&vec![provider]).unwrap()).await.unwrap();
            let functions = FunctionalConfigManager::withStorage(storage.clone());
            for function in [FunctionType::CHAT, FunctionType::SUMMARY] {
                functions.setModelForFunction(function, "fixture".into(), "fixture-model".into()).await.unwrap();
            }
            let mut service = EnhancedAIService::new(app.toolHandler.clone(), app.providerRuntimeContext.clone());
            let mut holder = app.chatRuntimeHolder.lock().await;
            let core = holder.getCore(ChatRuntimeSlot::MAIN);
            let mut coordinator = MessageCoordinationDelegate::forBackgroundWork(
                core.chatHistoryDelegate.clone_for_core(), core.messageProcessingDelegate.clone_for_core());
            let manager = coordinator.chatHistoryDelegate.chatHistoryManager.clone();
            drop(holder);
            let preferences = crate::data::preferences::UserPreferencesManager::UserPreferencesManager::withStorage(storage.clone());
            let database = operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(storage, RuntimeStorePaths::default()).await.unwrap();
            let profile = serde_json::json!({"id":"model:chat", "name":"Fixture", "avatarUri":null,
                "introPrompt":"", "userPreferencesText":"", "openingStatement":"", "ttsConfigId":"voice",
                "modelBinding":{"providerId":"fixture", "modelId":"fixture-model"},
                "toolAccess":{"enabled":false,"allowedBuiltinTools":[],"allowedPackages":[],"allowedSkills":[],"allowedMcpServers":[]},"resources":[]});
            let mut configuration: ChatConfigurationResult = serde_json::from_value(serde_json::json!({
                "contextKey":"fixture", "historyPolicy":{"isolateParticipants":false,"labelUserMessages":false},
                "profile":profile,"participants":[profile],"executionData":{"version":1}})).unwrap();
            configuration.extensionOwner = MODEL_CONFIGURATION_OWNER.into();
            database.chatDao().insertChat(ChatEntity::new("blank".into(), "Blank".into(), 1)).await.unwrap();
            let blank = app.chatRuntimeHolder.lock().await.getCore(ChatRuntimeSlot::MAIN)
                .compactChat(Some("blank".into()));
            assert_eq!(blank.await, Ok(false));
            let mut failures = Vec::new();
            for scenario in [
                "limit", "empty-auto", "empty", "save", "navigation", "edit", "variant", "append",
                "no-review", "auto-no-review",
            ] {
                let noReview = matches!(scenario, "no-review" | "auto-no-review");
                if noReview {
                    let mut draft = preferences.summaryPrompt().await.unwrap();
                    draft.conversationReviewEnabled = false;
                    preferences.saveSummaryPrompt(draft).await.unwrap();
                }
                let source = format!("source-{scenario}");
                let other = format!("other-{scenario}");
                for id in [&source, &other] {
                    database.chatDao().insertChat(ChatEntity::new(id.clone(), id.clone(), 1)).await.unwrap();
                }
                for (sender, timestamp) in [("user", 10), ("ai", 20)] {
                    manager.addMessage(source.clone(), ChatMessage::new_with_markdown_timestamp(sender.into(), sender.into(), timestamp)).await.unwrap();
                }
                if scenario == "variant" {
                    manager.addMessageVariant(source.clone(), 20,
                        ChatMessage::new_with_markdown_timestamp("ai".into(), "alternative".into(), 20)).await.unwrap();
                    manager.selectMessageVariant(source.clone(), 20, 0).await.unwrap();
                }
                coordinator.chatHistoryDelegate.openChatHistory(source.clone(), false).await.unwrap();
                let selection = coordinator.chatHistoryDelegate.currentChatIdFlow.clone();
                let input = coordinator.chatHistoryDelegate.getRuntimeChatHistory(source.clone()).await;
                let request = ConversationSummaryRequest {
                    chatId: source.clone(), configuration: configuration.clone(),
                    participantId: Some("model:chat".into()), promptFunctionType: PromptFunctionType::CHAT,
                    chatProviderIdOverride: Some("fixture".into()), chatModelIdOverride: Some("fixture-model".into()),
                    autoContinue: matches!(scenario, "empty-auto" | "auto-no-review"), trigger: None,
                };
                if matches!(scenario, "empty" | "empty-auto" | "limit") {
                    // A new draft on each trigger catches stale runtime snapshots as well as missing overrides.
                    let mut draft = preferences.getSummaryPromptSettings().await.unwrap().defaults;
                    draft.sections[0].title = format!("Progress for {scenario}");
                    draft.sections[1].enabled = false;
                    draft.globalRules = format!("Preserve the {scenario} example.");
                    let preview = preferences.previewSummaryPrompt(draft.clone()).unwrap();
                    preferences.saveSummaryPrompt(draft).await.unwrap();
                    let limit = scenario == "limit";
                    http.2.store(limit, std::sync::atomic::Ordering::SeqCst);
                    let pending = async {
                        if request.autoContinue {
                            coordinator.launchSummary(&service, input, request)?.await.map(|_| true)
                        } else {
                            let pending = app.chatRuntimeHolder.lock().await.getCore(ChatRuntimeSlot::MAIN)
                                .compactChat(Some(source.clone()));
                            pending.await
                        }
                    };
                    let response = async {
                        http.1.notified().await;
                        let (chunk, closed, body) = http.0.lock().unwrap().take().unwrap();
                        let payload: serde_json::Value = serde_json::from_slice(&body).unwrap();
                        let directive = payload["messages"].as_array().unwrap().last().unwrap();
                        assert_eq!(directive["role"], "user");
                        assert!(directive["content"].to_string().contains(&serde_json::to_string(&preview).unwrap()));
                        if limit {
                            chunk(br#"{"error":{"message":"This model's maximum context length is 1048576 tokens. However, you requested 1049578 tokens.","code":"invalid_request_error"}}"#.to_vec());
                        } else {
                            chunk(b"data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_vec());
                        }
                        closed(Ok(()));
                    };
                    let result = tokio::time::timeout(std::time::Duration::from_secs(15), async {
                        tokio::pin!(pending);
                        tokio::select! {
                            result = &mut pending => result,
                            _ = response => pending.await,
                        }
                    }).await.unwrap();
                    let expected = if limit { "chat.context.limit:1048576" } else { "chat.summary.empty:OPENAI_GENERIC:fixture-model" };
                    assert_eq!(result, Err(expected.to_owned()));
                    assert_eq!(manager.loadChatMessagesRange(source.clone(), "asc".into(), 0, 100).await.unwrap().len(), 2);
                    continue;
                }
                let display = app.chatRuntimeHolder.lock().await.getCore(ChatRuntimeSlot::MAIN).chatMessagesFlow(source.clone()).await;
                let generated = coordinator.generateAndStoreSummary(&mut service, input, request, Arc::new(|error| panic!("{error}")));
                tokio::pin!(generated);
                tokio::select! {
                    result = &mut generated => panic!("summary finished before its provider response: {result:?}"),
                    _ = http.1.notified() => {},
                }
                let (chunk, closed, _) = http.0.lock().unwrap().take().expect("real provider request must reach the host");
                let live = display.value();
                let preview = live.last().unwrap();
                assert_eq!((&*preview.sender, preview.timestamp), ("summary", 21));
                assert!(preview.contentStream.is_some());
                assert_eq!(manager.loadChatMessagesRange(source.clone(), "asc".into(), 0, 100).await.unwrap().len(), 2);
                match scenario {
                    "save" | "no-review" | "auto-no-review" => {}
                    "navigation" => selection.set_value(Some(other.clone())),
                    "edit" => { manager.updateMessage(source.clone(), ChatMessage::new_with_markdown_timestamp("ai".into(), "edited".into(), 20)).await.unwrap(); },
                    "variant" => { manager.selectMessageVariant(source.clone(), 20, 1).await.unwrap(); },
                    "append" => { manager.addMessage(source.clone(), ChatMessage::new_with_markdown_timestamp("user".into(), "next".into(), 40)).await.unwrap(); },
                    _ => unreachable!(),
                }
                chunk(b"data: {\"choices\":[{\"delta\":{\"content\":\"The user asked a question and the assistant answered it.\"}}]}\n\ndata: [DONE]\n\n".to_vec());
                closed(Ok(()));
                generated.await.unwrap();
                assert!(!display.value().iter().any(|m| m.sender == "summary" && m.contentStream.is_some()));
                let history = manager.loadChatMessagesRange(source.clone(), "asc".into(), 0, 100).await.unwrap();
                let count = history.iter().filter(|message| message.sender == "summary").count();
                if scenario == "save" {
                    let committed = display.value();
                    assert_eq!(committed.len(), live.len());
                    assert_eq!(committed.last().unwrap().timestamp, preview.timestamp);
                    let summary = committed.last().unwrap();
                    assert_eq!(summary.sender, "summary");
                    assert_eq!(summary.parts[0].partId, "summary-body");
                    assert_eq!(summary.parts[0].content, "The user asked a question and the assistant answered it.");
                    assert!(summary.displayText().starts_with(&format!("{}\n\n【对话回顾】\n", summary.parts[0].content)));
                }
                if noReview {
                    let summary = history.iter().find(|message| message.sender == "summary").unwrap();
                    let body = "The user asked a question and the assistant answered it.";
                    assert_eq!(summary.parts[0].content, body);
                    if scenario == "auto-no-review" {
                        assert_eq!(summary.displayText(), format!("{body}\n\n如果任务尚未完成，请基于以上摘要继续。"));
                    } else {
                        assert_eq!(summary.displayText(), body);
                    }
                }
                let expected = usize::from(noReview || matches!(scenario, "save" | "navigation" | "append"));
                let displayed = display.value().iter().filter(|message| message.sender == "summary").count();
                assert_eq!(displayed, expected, "{scenario}: committed summary must remain visible after preview removal");
                if count != expected { failures.push(format!("{scenario}: saved={count}, expected={expected}")); }
                assert!(manager.loadChatMessagesRange(other.clone(), "asc".into(), 0, 100).await.unwrap().is_empty());
                if scenario == "navigation" { assert_eq!(selection.value(), Some(other)); }
            }
            assert!(failures.is_empty(), "{}", failures.join("; "));
        });
    }).unwrap().join().unwrap();
}
