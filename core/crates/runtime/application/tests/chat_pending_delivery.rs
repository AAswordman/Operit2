//! End-to-end queue delivery with a local provider fixture and no chat UI subscriptions.
use operit_host_api::HostManager::HostManager;
use operit_host_native_filesystem::PosixFileSystemHost;
use operit_host_native_scheduler::{NativeHostJavaScriptRuntimeHost, NativeHostRuntimeTaskSchedulerHost};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::ChatEntity::ChatEntity;
use operit_model::ChatMessage::ChatMessage;
use operit_model::FunctionType::FunctionType;
use operit_model::ModelConfigData::{ApiProviderType, ModelProfile, ProviderProfile};
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_runtime::core::chat::ChatRuntimeSlot::ChatRuntimeSlot;
use operit_runtime::data::preferences::FunctionalConfigManager::FunctionalConfigManager;
use operit_runtime::data::preferences::ModelConfigManager::ModelConfigManager;
use operit_runtime::plugins::toolpkg::ToolPkgPromptHookBridge::bindApplicationChatHookBridges;
use operit_store::db::AppDatabase::AppDatabase;
use operit_store::RuntimeStorePaths::RuntimeStorePaths;
use std::sync::Arc;
use std::time::Duration;

#[path = "support/summary_http.rs"]
mod summary_http;

#[test]
fn background_queue_continues_after_compression_without_reopening_the_chat() {
    std::thread::Builder::new().stack_size(16 * 1024 * 1024).spawn(|| {
        tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(run());
    }).unwrap().join().unwrap();
}

async fn run() {
    let root = std::env::temp_dir().join(format!("operit-pending-{}", uuid::Uuid::new_v4()));
    let storage = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
    let http = Arc::new(summary_http::SummaryHttpHost::default());
    let mut host = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()))
        .withRuntimeStorageHost(storage.clone());
    host.runtimeSqliteHost = Some(storage.clone());
    host.httpHost = Some(http.clone());
    host.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
    host.hostRuntimeTaskSchedulerHost = Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
    let app = OperitApplication::newWithContext(host).await;
    let packages = app.packageManager();
    assert!(packages.load().claimInitialPackageRegistryLoad().unwrap());
    operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::reloadRegistry(packages).await.unwrap();
    bindApplicationChatHookBridges(app.toolPkgBridgeRuntime.clone(), &app.providerRuntimeContext);
    let mut provider = ProviderProfile::new("fixture".into(), "Fixture".into(),
        ApiProviderType::OPENAI_GENERIC, "https://summary.invalid/v1/chat/completions".into());
    provider.apiKey = "fixture".into();
    let mut model = ModelProfile::new("fixture-model".into());
    model.custom = true;
    provider.models.push(model);
    ModelConfigManager::withStorage(storage.clone()).importAllProvidersFromBackupContent(
        &serde_json::to_string(&vec![provider]).unwrap()).await.unwrap();
    let functions = FunctionalConfigManager::withStorage(storage.clone());
    for function in [FunctionType::CHAT, FunctionType::SUMMARY] {
        functions.setModelForFunction(function, "fixture".into(), "fixture-model".into()).await.unwrap();
    }
    let db = AppDatabase::getDatabaseWithStorage(storage, RuntimeStorePaths::default()).await.unwrap();
    for id in ["source", "other"] {
        db.chatDao().insertChat(ChatEntity::new(id.into(), id.into(), 1)).await.unwrap();
    }
    let (manager, selected, compact) = {
        let mut holder = app.chatRuntimeHolder.lock().await;
        let core = holder.getCore(ChatRuntimeSlot::MAIN);
        let history = &mut core.chatHistoryDelegate;
        history.openChatHistory("source".into(), false).await.unwrap();
        for (sender, time) in [("user", 10), ("ai", 20)] {
            history.addMessageToChat(ChatMessage::new_with_markdown_timestamp(sender.into(), sender.into(), time), Some("source".into())).await;
        }
        (history.chatHistoryManager.clone(), history.currentChatIdFlow.clone(), core.compactChat(Some("source".into())))
    };
    let queue = async {
        http.1.notified().await;
        let (chunk, closed, _) = http.0.lock().unwrap().take().unwrap();
        {
            let mut holder = app.chatRuntimeHolder.lock().await;
            let core = holder.getCore(ChatRuntimeSlot::MAIN);
            core.enqueuePendingQueueMessage("source".into(), "after-compaction".into(), vec![], None);
            core.enqueuePendingQueueMessage("source".into(), "second-draft".into(), vec![], None);
            core.chatHistoryDelegate.openChatHistory("other".into(), false).await.unwrap();
        }
        assert!(!manager.loadRuntimeChatMessages("source".into()).await.unwrap().iter().any(|row| row.displayText() == "after-compaction"));
        chunk(b"data: {\"choices\":[{\"delta\":{\"content\":\"Earlier conversation summary.\"}}]}\n\ndata: [DONE]\n\n".to_vec());
        closed(Ok(()));
    };
    tokio::time::timeout(Duration::from_secs(20), async {
        tokio::pin!(compact);
        tokio::select! {
            result = &mut compact => panic!("Compression ended before its response: {result:?}"),
            _ = queue => assert_eq!(compact.await, Ok(true)),
        }
        for text in ["after-compaction", "second-draft"] {
            http.1.notified().await;
            let (chunk, closed, body) = http.0.lock().unwrap().take().unwrap();
            let request: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert!(request["messages"].as_array().unwrap().last().unwrap().to_string().contains(text));
            assert_eq!(selected.value().as_deref(), Some("other"));
            chunk(b"data: {\"choices\":[{\"delta\":{\"content\":\"ack\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n".to_vec());
            closed(Ok(()));
        }
    }).await.expect("background delivery did not reach the provider");
    let rows = manager.loadRuntimeChatMessages("source".into()).await.unwrap();
    for text in ["after-compaction", "second-draft"] {
        assert_eq!(rows.iter().filter(|m| m.sender == "user" && m.displayText().contains(text)).count(), 1);
    }
    assert!(manager.loadRuntimeChatMessages("other".into()).await.unwrap().is_empty());
}
