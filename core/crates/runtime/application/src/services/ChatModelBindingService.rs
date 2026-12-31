use crate::data::preferences::FunctionalConfigManager::{
    FunctionModelBinding, FunctionalConfigManager,
};
use crate::data::preferences::ModelConfigManager::ModelConfigManager;
use operit_model::FunctionType::FunctionType;
use operit_model::PluginExtensionTarget::PluginExtensionTarget;
use operit_store::repository::ChatHistoryManager::ChatHistoryManager;
use serde::Deserialize;

/// Owns conversation model selections in the synchronized SQL chat record.
pub(crate) struct ChatModelBindingService;

/// Keeps model selection separate from plugin configuration and message author identity.
const OWNER: &str = "host.chat.model.selection";

impl ChatModelBindingService {
    /// Reads the saved selection before reserving the conversation's execution generation.
    pub(crate) async fn beginExecution(
        history: &ChatHistoryManager,
        chat_id: &str,
    ) -> Result<operit_store::ChatExecutionLease::ChatExecutionLease, String> {
        // Validate the stored SQL value through this history owner's identity.
        Self::read(history, chat_id).await?;
        history
            .beginChatExecution(chat_id).await
            .map_err(|error| error.to_string())
    }

    /// Resolves the conversation selection, with absence explicitly inheriting the global chat model.
    pub(crate) async fn resolve(
        history: &ChatHistoryManager,
        chat_id: &str,
    ) -> Result<FunctionModelBinding, String> {
        match Self::read(history, chat_id).await? {
            Some(binding) => Ok(binding),
            None => FunctionalConfigManager::withStorage(history.storageHost())
                .getModelBindingForFunction(FunctionType::CHAT).await
                .map_err(|error| error.to_string()),
        }
    }

    /// Reads the saved SQL selection without changing it when its model is unavailable.
    pub(crate) async fn read(
        history: &ChatHistoryManager,
        chat_id: &str,
    ) -> Result<Option<FunctionModelBinding>, String> {
        let target = PluginExtensionTarget::Chat {
            chatId: chat_id.into(),
        };
        let Some(value) = history
            .readPluginExtension(OWNER, &target).await
            .map_err(|error| error.to_string())?
        else {
            return Ok(None);
        };
        FunctionModelBinding::deserialize(&value)
            .map(Some)
            .map_err(|error| error.to_string())
    }

    /// Writes only this conversation's exact model pair, or clears its independent selection.
    pub(crate) async fn write(
        history: &ChatHistoryManager,
        models: &ModelConfigManager,
        chat_id: &str,
        binding: Option<FunctionModelBinding>,
    ) -> Result<(), String> {
        let target = PluginExtensionTarget::Chat {
            chatId: chat_id.into(),
        };
        match binding {
            Some(binding) => {
                models
                    .getModelProfile(&binding.providerId, &binding.modelId).await
                    .map_err(|error| error.to_string())?;
                let value = serde_json::json!({
                    "providerId": binding.providerId,
                    "modelId": binding.modelId,
                });
                history
                    .writePluginExtension(OWNER, &target, value).await
                    .map_err(|error| error.to_string())
            }
            None => history
                .deletePluginExtension(OWNER, &target).await
                .map(|_| ())
                .map_err(|error| error.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_host_native_storage::NativeRuntimeStorageHost;
    use operit_store::RuntimeStorePaths::RuntimeStorePaths;
    use std::sync::Arc;

    /// Reading a selection preserves its synchronized value while the provider is unavailable.
    #[tokio::test]
    async fn unavailable_provider_keeps_the_sql_selection() {
        operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(
            operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new(),
        ));
        let root =
            std::env::temp_dir().join(format!("chat-model-selection-{}", uuid::Uuid::new_v4()));
        let storage = Arc::new(NativeRuntimeStorageHost::new(
            root.join("runtime"),
            root.join("workspaces"),
        ));
        let history = ChatHistoryManager::getInstanceWithStorage(
            storage.clone(),
            storage.clone(),
            RuntimeStorePaths::default(),
        ).await
        .unwrap();
        let draft = history
            .newChatDraft("Saved selection".into(), Default::default(), None, None).await
            .unwrap();
        let chat = history.commitChatDraft(draft, None).await.unwrap();
        let target = PluginExtensionTarget::Chat {
            chatId: chat.id.clone(),
        };
        let saved = serde_json::json!({"providerId": "unavailable", "modelId": "saved-model"});
        history
            .writePluginExtension(OWNER, &target, saved.clone()).await
            .unwrap();

        for _ in 0..2 {
            assert_eq!(
                ChatModelBindingService::read(&history, &chat.id).await.unwrap(),
                Some(FunctionModelBinding::new(
                    "unavailable".into(),
                    "saved-model".into()
                ))
            );
            assert_eq!(
                history.readPluginExtension(OWNER, &target).await.unwrap(),
                Some(saved.clone())
            );
        }

        ChatModelBindingService::write(
            &history,
            &ModelConfigManager::withStorage(storage),
            &chat.id,
            None,
        ).await
        .unwrap();
        assert_eq!(
            ChatModelBindingService::read(&history, &chat.id).await.unwrap(),
            None
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
