use std::sync::Arc;

use operit_host_api::HostManager::HostManager;
use operit_host_native_filesystem::PosixFileSystemHost;
use operit_host_native_scheduler::{
    NativeHostJavaScriptRuntimeHost, NativeHostRuntimeTaskSchedulerHost,
};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_providers::chat::EnhancedAIService::EnhancedAIService;
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;

/// Exercises plain and source-based creation with real lifecycle hooks, persistence, and deletion facts.
#[tokio::test]
async fn new_chat_creation_replaces_empty_drafts_with_fresh_ids() {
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
    let inherited = bindings.binding(&second).unwrap();
    assert_eq!(inherited.nodeId, "remote");
    assert_eq!(inherited.generation, 1);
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
    assert_eq!(bindings.binding(&background).unwrap().nodeId, "remote");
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

    bindings.compareAndSet(&fifth, "remote", &local).await.unwrap();
    let from_source = delegate
        .createNewChat(service, false, Some(fourth), None, None, None)
        .await
        .unwrap();
    assert_eq!(bindings.binding(&from_source).unwrap().nodeId, "remote");
}
