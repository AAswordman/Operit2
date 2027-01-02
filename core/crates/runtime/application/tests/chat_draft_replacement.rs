use std::sync::Arc;

use operit_host_api::HostManager::HostManager;
use operit_host_native_filesystem::PosixFileSystemHost;
use operit_host_native_scheduler::{
    NativeHostJavaScriptRuntimeHost, NativeHostRuntimeTaskSchedulerHost,
};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::ChatMessage::ChatMessage;
use operit_providers::chat::EnhancedAIService::EnhancedAIService;
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;

/// Exercises plain and source-based creation with real lifecycle hooks, persistence, and deletion facts.
#[tokio::test]
async fn new_chat_creation_replaces_empty_drafts_and_binds_locally() {
    use operit_runtime::services::core::ChatHistoryDelegate::{
        ChatHistoryDelegate, ChatSelectionMode,
    };
    use operit_store::CoreNodeBindingStore::CoreNodeBindingStore;
    use operit_store::repository::ChatHistoryManager::ChatHistoryManager;
    use operit_store::RuntimeStorageHost::{defaultRuntimeSqliteHost, defaultRuntimeStorageHost};
    use operit_store::RuntimeStorePaths::RuntimeStorePaths;

    let root = std::env::temp_dir().join(format!("operit-fresh-chat-{}", uuid::Uuid::new_v4()));
    let storage = Arc::new(NativeRuntimeStorageHost::new(
        root.join("runtime"),
        root.join("workspaces"),
    ));
    let mut context = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()))
        .withRuntimeStorageHost(storage.clone())
        .withHostRuntimeTaskSchedulerHost(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()))
        .withHostJavaScriptRuntimeHost(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
    context.runtimeSqliteHost = Some(storage);
    let application = OperitApplication::newWithContext(context).await;
    RuntimePackageManager::reloadRegistry(application.toolHandler.getOrCreatePackageManager())
        .await
        .unwrap();
    let service = &EnhancedAIService::new(
        application.toolHandler.clone(),
        application.providerRuntimeContext.clone(),
    );
    let manager = ChatHistoryManager::getInstanceWithStorage(
        defaultRuntimeStorageHost(),
        defaultRuntimeSqliteHost(),
        RuntimeStorePaths::default(),
    ).await
    .unwrap();
    let mut delegate = ChatHistoryDelegate::withManager(ChatSelectionMode::FOLLOW_GLOBAL, manager);
    let first = delegate
        .createNewChat(service, true, None, None, None, None)
        .await
        .unwrap();
    let bindings = CoreNodeBindingStore::new(defaultRuntimeStorageHost()).await.unwrap();
    let local = bindings.binding(&first).unwrap().nodeId;
    bindings.compareAndSet(&first, &local, "remote").await.unwrap();
    let second = delegate
        .createNewChat(service, true, None, None, None, None)
        .await
        .unwrap();
    assert_ne!(first, second);
    assert_eq!(bindings.binding(&second).unwrap().nodeId, local);
    assert!(delegate.chatHistoryManager.chatIsDeleted(&first).await.unwrap());
    assert!(!delegate.chatHistoryManager.chatExists(first).await.unwrap());
    assert_eq!(delegate.currentChatIdFlow.value(), Some(second.clone()));
    assert_eq!(
        delegate.chatHistoryManager.currentChatIdFlow().unwrap(),
        Some(second.clone())
    );

    let third = delegate
        .createNewChat(service, true, Some(second.clone()), None, None, None)
        .await
        .unwrap();
    assert_ne!(second, third);
    assert!(delegate.chatHistoryManager.chatIsDeleted(&second).await.unwrap());
    assert!(!delegate.chatHistoryManager.chatExists(second).await.unwrap());
    assert!(delegate
        .chatHistoryManager
        .chatExists(third.clone()).await
        .unwrap());

    let background = delegate
        .createNewChat(service, false, None, None, None, None)
        .await
        .unwrap();
    assert_ne!(background, third);
    assert_eq!(bindings.binding(&background).unwrap().nodeId, local);
    assert_eq!(delegate.currentChatIdFlow.value(), Some(third.clone()));
    let fourth = delegate
        .createNewChat(service, true, None, None, None, None)
        .await
        .unwrap();
    assert_ne!(fourth, third);
    assert_ne!(fourth, background);
    for obsolete in [&third, &background] {
        assert!(delegate.chatHistoryManager.chatIsDeleted(obsolete).await.unwrap());
        assert!(!delegate
            .chatHistoryManager
            .chatExists(obsolete.clone()).await
            .unwrap());
    }
    assert_eq!(delegate.currentChatIdFlow.value(), Some(fourth.clone()));
    assert_eq!(
        delegate.chatHistoryManager.currentChatIdFlow().unwrap(),
        Some(fourth.clone())
    );

    delegate
        .chatHistoryManager
        .updateChatTitle(fourth.clone(), "Keep named empty chat".into()).await
        .unwrap();
    let fifth = delegate
        .createNewChat(service, true, None, None, None, None)
        .await
        .unwrap();
    assert_ne!(fourth, fifth);
    assert!(delegate.chatHistoryManager.chatExists(fourth.clone()).await.unwrap());
    assert!(!delegate.chatHistoryManager.chatIsDeleted(&fifth).await.unwrap());

    bindings.compareAndSet(&fourth, &local, "remote").await.unwrap();
    let from_source = delegate
        .createNewChat(service, false, Some(fourth.clone()), None, None, None)
        .await
        .unwrap();
    assert_eq!(bindings.binding(&from_source).unwrap().nodeId, local);

    let manager = delegate.chatHistoryManager.clone();
    let message = manager
        .addMessage(fourth.clone(), ChatMessage::new_with_markdown("user".into(), "Branch source".into()))
        .await
        .unwrap();
    delegate.openChatHistory(fourth.clone(), true).await.unwrap();
    let branch = delegate.createBranch(service, Some(message.timestamp)).await.unwrap();
    assert_eq!(bindings.binding(&branch).unwrap().nodeId, "remote");

    for chat in [&branch, &fourth, &from_source, &fifth] {
        assert!(manager.deleteChatHistory(chat.clone()).await.unwrap());
    }
    assert!(manager.mostRecentChatId().await.unwrap().is_none());
    assert!(bindings.bindingOptional(&branch).unwrap().is_none());
    assert_eq!(delegate.currentChatIdFlow.value(), Some(branch));

    let fresh = delegate
        .createNewChat(service, true, None, None, None, None)
        .await
        .unwrap();
    assert_eq!(bindings.binding(&fresh).unwrap().nodeId, local);
    assert_eq!(delegate.currentChatIdFlow.value(), Some(fresh.clone()));

    // Delete a branch while its grandchild is selected in the main runtime.
    use operit_runtime::core::chat::ChatRuntimeSlot::ChatRuntimeSlot;
    let child = delegate.createNewChat(service, false, None, Some(fresh.clone()), None, None).await.unwrap();
    let leaf = delegate.createNewChat(service, false, None, Some(child.clone()), None, None).await.unwrap();
    let sibling = delegate.createNewChat(service, false, None, Some(fresh.clone()), None, None).await.unwrap();
    let (mut history, delete) = {
        let mut holder = application.chatRuntimeHolder.lock().await;
        let core = holder.getCore(ChatRuntimeSlot::MAIN);
        (core.chatHistoryDelegate.clone_for_core(), core.deleteChatHistory(child.clone()))
    };
    history.openChatHistory(leaf.clone(), true).await.unwrap();
    assert!(delete.await.unwrap());
    for id in [&child, &leaf] {
        assert!(manager.chatIsDeleted(id).await.unwrap());
        assert!(bindings.bindingOptional(id).unwrap().is_none());
    }
    for id in [&fresh, &sibling] {
        assert!(manager.chatExists(id.clone()).await.unwrap());
        assert!(bindings.bindingOptional(id).unwrap().is_some());
    }
    let selected = history.currentChatIdFlow.value().unwrap();
    assert!(selected == fresh || selected == sibling);
    assert_eq!(manager.currentChatIdFlow().unwrap(), Some(selected));
}
