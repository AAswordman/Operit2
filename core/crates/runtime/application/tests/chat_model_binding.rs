use std::sync::{Arc, Mutex};

use operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost;
use operit_host_api::{
    HostResult, HostRuntimeAsyncTask, HostRuntimeTask, HostRuntimeTaskSchedulerHost,
    HostRuntimeTurnFuture,
};
use operit_host_native_filesystem::PosixFileSystemHost;
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::ChatEntity::ChatEntity;
use operit_model::FunctionType::FunctionType;
use operit_model::ModelConfigData::{ApiProviderType, ModelProfile, ProviderProfile};
use operit_model::PluginExtensionTarget::PluginExtensionTarget;
use operit_runtime::data::preferences::FunctionalConfigManager::{
    FunctionModelBinding, FunctionalConfigManager,
};
use operit_runtime::data::preferences::ModelConfigManager::ModelConfigManager;
use operit_runtime::services::core::ChatHistoryDelegate::ChatSelectionMode;
use operit_runtime::services::ChatServiceCore::ChatServiceCore;
use operit_store::db::AppDatabase::AppDatabase;
use operit_store::repository::ChatHistoryManager::ChatHistoryManager;
use operit_store::RuntimeStorageHost::{setDefaultRuntimeSqliteHost, setDefaultRuntimeStorageHost};
use operit_store::RuntimeStorePaths::RuntimeStorePaths;
use operit_vfs::VisualFileSystem::VisualFileSystem;

/// Delivers storage notifications inline while retaining unrelated runtime jobs.
#[derive(Default)]
struct SelectionScheduler(Mutex<Vec<HostRuntimeAsyncTask>>);

impl HostRuntimeTaskSchedulerHost for SelectionScheduler {
    /// Provides a deterministic host clock for notification scheduling.
    fn monotonicTimeMillis(&self) -> HostResult<u64> {
        Ok(0)
    }
    /// Publishes committed preference changes synchronously.
    fn scheduleHostRuntimeTask(&self, _: &str, task: HostRuntimeTask) -> HostResult<()> {
        task();
        Ok(())
    }
    /// Retains background work outside the model selection assertions.
    fn scheduleHostRuntimeAsyncTask(&self, _: &str, task: HostRuntimeAsyncTask) -> HostResult<()> {
        self.0.lock().unwrap().push(task);
        Ok(())
    }
    /// Retains cooperative work using the same isolated host queue.
    fn scheduleHostRuntimeCooperativeAsyncTask(
        &self,
        name: &str,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        self.scheduleHostRuntimeAsyncTask(name, task)
    }
    /// Rejects unexpected timers in synchronous model selection.
    fn scheduleDelayedHostRuntimeTask(
        &self,
        _: &str,
        _: u64,
        _: HostRuntimeTask,
    ) -> HostResult<()> {
        panic!("selection must not schedule timers")
    }
    /// Rejects unexpected delays in synchronous model selection.
    fn waitForHostRuntimeDelay(&self, _: u64) -> HostRuntimeTurnFuture {
        panic!("selection must not wait for timers")
    }
}

/// Exercises durable isolation, global updates, exact provider IDs and switching during execution.
#[tokio::test]
async fn conversation_model_selection_uses_sql_and_preserves_unavailable_choices() {
    let root = std::env::temp_dir().join(format!("operit-chat-model-{}", uuid::Uuid::new_v4()));
    let host = Arc::new(NativeRuntimeStorageHost::new(
        root.join("runtime"),
        root.join("workspaces"),
    ));
    setDefaultRuntimeStorageHost(host.clone());
    setDefaultRuntimeSqliteHost(host.clone());
    setDefaultHostRuntimeTaskSchedulerHost(Arc::new(SelectionScheduler::default()));
    let database = AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), RuntimeStorePaths::default()).await.unwrap();
    for id in ["chat-a", "chat-b", "chat-c"] {
        database
            .chatDao()
            .insertChat(ChatEntity::new(id.into(), id.into(), 1)).await
            .unwrap();
    }
    let models = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
    let mut provider = ProviderProfile::new(
        "provider-a".into(),
        "A".into(),
        ApiProviderType::OTHER,
        "https://example.test".into(),
    );
    provider.models = vec![
        ModelProfile::new("shared-model".into()),
        ModelProfile::new("global-next".into()),
    ];
    let mut other = provider.clone();
    other.id = "provider-b".into();
    other.name = "B".into();
    models
        .importAllProvidersFromBackupContent(
            &serde_json::to_string(&vec![provider, other.clone()]).unwrap(),
        ).await
        .unwrap();
    let functional = FunctionalConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
    functional
        .setModelForFunction(
            FunctionType::CHAT,
            "provider-a".into(),
            "shared-model".into(),
        ).await
        .unwrap();
    let filesystem = Arc::new(
        VisualFileSystem::fromStorage(Arc::new(PosixFileSystemHost::new()), host).unwrap(),
    );
    let core = ChatServiceCore::new(ChatSelectionMode::FOLLOW_GLOBAL, filesystem.clone(), operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost()).await;
    let global = FunctionModelBinding::new("provider-a".into(), "shared-model".into());
    let fixed = FunctionModelBinding::new("provider-b".into(), "shared-model".into());
    assert_eq!(core.chatModelBinding("chat-a".into()).await.unwrap(), global);
    // Explicitly choosing the current global pair pins it to this conversation.
    core.setChatModelBinding("chat-c".into(), Some(global.clone())).await
        .unwrap();
    assert_eq!(core.chatModelBinding("chat-c".into()).await.unwrap(), global);
    core.setChatModelBinding("chat-a".into(), Some(fixed.clone())).await
        .unwrap();
    assert_eq!(core.chatModelBinding("chat-a".into()).await.unwrap(), fixed);
    assert_eq!(core.chatModelBinding("chat-b".into()).await.unwrap(), global);
    assert_eq!(
        functional
            .getModelBindingForFunction(FunctionType::CHAT).await
            .unwrap(),
        global
    );

    functional
        .setModelForFunction(
            FunctionType::CHAT,
            "provider-a".into(),
            "global-next".into(),
        ).await
        .unwrap();
    let next = FunctionModelBinding::new("provider-a".into(), "global-next".into());
    assert_eq!(core.chatModelBinding("chat-a".into()).await.unwrap(), fixed);
    assert_eq!(core.chatModelBinding("chat-b".into()).await.unwrap(), next);
    assert_eq!(core.chatModelBinding("chat-c".into()).await.unwrap(), global);
    core.setChatModelBinding("chat-c".into(), None).await.unwrap();
    assert_eq!(core.chatModelBinding("chat-c".into()).await.unwrap(), next);
    let reopened = ChatServiceCore::new(ChatSelectionMode::FOLLOW_GLOBAL, filesystem, operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost()).await;
    assert_eq!(reopened.chatModelBinding("chat-a".into()).await.unwrap(), fixed);
    assert!(core
        .setChatModelBinding("missing".into(), Some(fixed.clone())).await
        .is_err());
    assert!(core
        .setChatModelBinding(
            "chat-b".into(),
            Some(FunctionModelBinding::new(
                "missing".into(),
                "shared-model".into()
            ))
        ).await
        .is_err());

    let lease = database.store().beginChatExecution("chat-a").await.unwrap();
    core.setChatModelBinding("chat-a".into(), Some(global.clone())).await
        .unwrap();
    assert_eq!(core.chatModelBinding("chat-a".into()).await.unwrap(), global);
    assert_eq!(core.chatModelBinding("chat-b".into()).await.unwrap(), next);
    core.setChatModelBinding("chat-a".into(), None).await.unwrap();
    assert_eq!(core.chatModelBinding("chat-a".into()).await.unwrap(), next);
    core.setChatModelBinding("chat-a".into(), Some(fixed.clone())).await
        .unwrap();
    assert_eq!(core.chatModelBinding("chat-a".into()).await.unwrap(), fixed);
    assert!(database.store().beginChatExecution("chat-a").await.is_err());
    let history = ChatHistoryManager::getInstanceWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap();
    let target = PluginExtensionTarget::Chat { chatId: "chat-a".into() };
    models.deleteModel("provider-b", "shared-model").await.unwrap();
    assert_eq!(core.chatModelBinding("chat-a".into()).await.unwrap(), fixed);
    assert!(models.getResolvedModelConfig(&fixed.providerId, &fixed.modelId).await.is_err());
    lease.release().unwrap();
    assert!(history.readPluginExtension("host.chat.model.selection", &target).await.unwrap().is_some());
    models.importAllProvidersFromBackupContent(&serde_json::to_string(&vec![other.clone()]).unwrap()).await.unwrap();
    assert_eq!(core.chatModelBinding("chat-a".into()).await.unwrap(), fixed);
    let replacement = FunctionModelBinding::new("provider-b".into(), "global-next".into());
    core.setChatModelBinding("chat-a".into(), Some(replacement.clone())).await.unwrap();
    models.deleteProvider("provider-b").await.unwrap();
    assert_eq!(core.chatModelBinding("chat-a".into()).await.unwrap(), replacement);
    assert!(history.readPluginExtension("host.chat.model.selection", &target).await.unwrap().is_some());
    models.importAllProvidersFromBackupContent(&serde_json::to_string(&vec![other]).unwrap()).await.unwrap();
    assert_eq!(core.chatModelBinding("chat-a".into()).await.unwrap(), replacement);

    core.setChatModelBinding("chat-a".into(), Some(global.clone())).await
        .unwrap();
    core.setChatModelBinding("chat-a".into(), Some(next.clone())).await
        .unwrap();
    functional
        .setModelForFunction(
            FunctionType::CHAT,
            global.providerId.clone(),
            global.modelId.clone(),
        ).await
        .unwrap();
    assert_eq!(core.chatModelBinding("chat-a".into()).await.unwrap(), next);

    // Clearing a conversation override resumes global inheritance.
    core.setChatModelBinding("chat-a".into(), None).await.unwrap();
    assert_eq!(core.chatModelBinding("chat-a".into()).await.unwrap(), global);
    core.setChatModelBinding("chat-a".into(), Some(fixed.clone())).await
        .unwrap();
    core.setChatModelBinding("chat-c".into(), Some(fixed.clone())).await
        .unwrap();
    let unrelated = serde_json::json!({"enabled": true});
    history
        .writePluginExtension("another-owner", &target, unrelated.clone()).await
        .unwrap();
    let operation_count = async || {
        database
            .store()
            .queryScalar::<i64>("SELECT count(*) FROM sync_sql_operations", vec![]).await
            .unwrap()
    };
    let before = operation_count().await;
    core.setChatModelBinding("chat-a".into(), Some(fixed.clone())).await
        .unwrap();
    assert_eq!(operation_count().await, before);

    // Updating the global binding neither rewrites nor clears conversation extensions.
    functional
        .setModelForFunction(
            FunctionType::CHAT,
            fixed.providerId.clone(),
            fixed.modelId.clone(),
        ).await
        .unwrap();
    assert_eq!(operation_count().await, before);
    assert!(history
        .readPluginExtension("host.chat.model.selection", &target).await
        .unwrap()
        .is_some());

    core.setChatModelBinding("chat-a".into(), None).await.unwrap();
    let after_clear = operation_count().await;
    assert!(history
        .readPluginExtension("host.chat.model.selection", &target).await
        .unwrap()
        .is_none());
    assert_eq!(
        history.readPluginExtension("another-owner", &target).await.unwrap(),
        Some(unrelated)
    );
    core.setChatModelBinding("chat-a".into(), None).await.unwrap();
    assert_eq!(operation_count().await, after_clear);

    functional
        .setModelForFunction(
            FunctionType::CHAT,
            next.providerId.clone(),
            next.modelId.clone(),
        ).await
        .unwrap();
    assert_eq!(operation_count().await, after_clear);
    assert_eq!(core.chatModelBinding("chat-a".into()).await.unwrap(), next);
    assert_eq!(reopened.chatModelBinding("chat-a".into()).await.unwrap(), next);
    assert_eq!(core.chatModelBinding("chat-b".into()).await.unwrap(), next);
    assert_eq!(core.chatModelBinding("chat-c".into()).await.unwrap(), fixed);

    // Plugin installation scope must not create a second model-selection store.
    let storage = operit_store::RuntimeStorageHost::defaultRuntimeStorageHost();
    let packages = operit_store::ExtensionStore::ExtensionStore::new(storage.clone());
    packages.registerDevice("package", "fixture-provider", "", serde_json::json!({
        "builtin": false, "members": ["fixture-provider"], "enabledNames": [],
        "disabledNames": [], "subpackageStates": {}, "order": 0,
        "installationId": "11111111111111111111111111111111",
    })).await.unwrap();
    let mut plugin = ProviderProfile::new(
        "plugin-provider".into(), "Plugin".into(), ApiProviderType::OTHER, "https://example.test".into(),
    );
    plugin.providerTypeId = "toolpkg:fixture-provider:chat".into();
    plugin.models = vec![ModelProfile::new("plugin-model".into())];
    models.importAllProvidersFromBackupContent(&serde_json::to_string(&vec![plugin]).unwrap()).await.unwrap();
    let plugin_binding = FunctionModelBinding::new("plugin-provider".into(), "plugin-model".into());
    core.setChatModelBinding("chat-a".into(), Some(plugin_binding.clone())).await.unwrap();
    assert_eq!(history.readPluginExtension("host.chat.model.selection", &target).await.unwrap(),
        Some(serde_json::json!({"providerId": "plugin-provider", "modelId": "plugin-model"})));
    functional.setModelForFunction(FunctionType::CHAT, "plugin-provider".into(), "plugin-model".into()).await.unwrap();
    let persisted = operit_store::PreferencesDataStore::PreferencesDataStore::newWithStorage(
        storage.clone(), operit_util::RuntimeStorageLayout::FUNCTIONAL_CONFIGS_PREFERENCES_PATH,
    ).data().await.unwrap();
    assert_eq!(persisted.get(&operit_store::PreferencesDataStore::stringPreferencesKey("function_model_binding"))
        .unwrap()["CHAT"]["providerId"], "plugin-provider");
    assert_eq!(reopened.chatModelBinding("chat-b".into()).await.unwrap(), plugin_binding);
    for path in ["runtime/state/chat_model_selection.preferences.json",
        "runtime/state/function_model_bindings.preferences.json", "runtime/state/provider_quota.preferences.json"] {
        assert!(!storage.exists(path).unwrap(), "unexpected duplicate store: {path}");
    }
}
