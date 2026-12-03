use crate::data::preferences::FunctionalConfigManager::FunctionModelBinding;
use crate::data::preferences::ModelConfigManager::ModelConfigManager;
use operit_model::PluginExtensionTarget::PluginExtensionTarget;
use operit_store::repository::ChatHistoryManager::ChatHistoryManager;
use operit_store::PreferencesDataStore::CoreNodeStateStore;
use serde::Deserialize;

/// Owns native per-conversation model selections across the CoreNode and Space stores.
pub(crate) struct ChatModelBindingService;

/// Keeps model selection separate from plugin configuration and message author identity.
const OWNER: &str = "host.chat.model.selection";

impl ChatModelBindingService {
    /// Reads the saved selection before reserving the conversation's execution generation.
    pub(crate) fn beginExecution(
        history: &ChatHistoryManager,
        chat_id: &str,
    ) -> Result<operit_store::ChatExecutionLease::ChatExecutionLease, String> {
        // Model configuration must come from the manager bound to the same
        // identity root as the history store; the process-default host would
        // read whichever identity assembled first in a multi-identity gateway.
        let models = ModelConfigManager::withStorage(history.storageHost());
        Self::read(history, &models, chat_id)?;
        history
            .beginChatExecution(chat_id)
            .map_err(|error| error.to_string())
    }

    /// Reads the exact local selection, or the synchronized selection if this node has none.
    pub(crate) fn read(
        history: &ChatHistoryManager,
        models: &ModelConfigManager,
        chat_id: &str,
    ) -> Result<Option<FunctionModelBinding>, String> {
        let node_selections = Self::nodeSelections(models);
        if let Some(binding) = node_selections
            .typedEntry::<FunctionModelBinding>(&format!("chat:{chat_id}"))
            .map_err(|error| error.to_string())?
        {
            Self::requireChat(history, chat_id)?;
            return Ok(Some(binding));
        }

        let target = PluginExtensionTarget::Chat {
            chatId: chat_id.into(),
        };
        let Some(value) = history
            .readPluginExtension(OWNER, &target)
            .map_err(|error| error.to_string())?
        else {
            return Ok(None);
        };
        FunctionModelBinding::deserialize(&value)
            .map(Some)
            .map_err(|error| error.to_string())
    }

    /// Writes only this conversation's exact model pair, or clears its independent selection.
    pub(crate) fn write(
        history: &ChatHistoryManager,
        models: &ModelConfigManager,
        chat_id: &str,
        binding: Option<FunctionModelBinding>,
    ) -> Result<(), String> {
        let target = PluginExtensionTarget::Chat {
            chatId: chat_id.into(),
        };
        let node_selections = Self::nodeSelections(models);
        let key = format!("chat:{chat_id}");
        match binding {
            Some(binding) => {
                models
                    .getModelProfile(&binding.providerId, &binding.modelId)
                    .map_err(|error| error.to_string())?;
                let provider = models
                    .getProviderProfile(&binding.providerId)
                    .map_err(|error| error.to_string())?;
                if models
                    .providerIsDeviceScoped(&provider)
                    .map_err(|error| error.to_string())?
                {
                    Self::requireChat(history, chat_id)?;
                    let binding = FunctionModelBinding::new(binding.providerId, binding.modelId);
                    // The shared selection still applies on the other nodes.
                    return node_selections
                        .setTypedEntry(&key, &binding)
                        .map_err(|error| error.to_string());
                }

                let value = serde_json::json!({
                    "providerId": binding.providerId,
                    "modelId": binding.modelId,
                });
                history
                    .writePluginExtension(OWNER, &target, value)
                    .map_err(|error| error.to_string())?;
            }
            None => {
                history
                    .deletePluginExtension(OWNER, &target)
                    .map_err(|error| error.to_string())?;
            }
        }
        Self::removeLocalSelection(models, chat_id)
    }

    /// Removes the node's independent selection when it is cleared or the chat is deleted.
    pub(crate) fn removeLocalSelection(
        models: &ModelConfigManager,
        chat_id: &str,
    ) -> Result<(), String> {
        Self::nodeSelections(models)
            .removeEntry(&format!("chat:{chat_id}"))
            .map_err(|error| error.to_string())
    }

    /// Opens the node-local selection owner bound to the model manager's storage identity.
    fn nodeSelections(models: &ModelConfigManager) -> CoreNodeStateStore {
        CoreNodeStateStore::newWithStorage(
            models.storage.clone(),
            operit_util::RuntimeStorageLayout::RUNTIME_DEVICE_CHAT_MODEL_SELECTION_PATH,
        )
    }

    /// Validates the chat before a node-local selection can reference it.
    fn requireChat(history: &ChatHistoryManager, chat_id: &str) -> Result<(), String> {
        if chat_id.trim().is_empty() {
            return Err("Chat id is empty".to_string());
        }
        if !history
            .chatExists(chat_id.into())
            .map_err(|error| error.to_string())?
        {
            return Err(format!("Chat does not exist: {chat_id}"));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_host_native_storage::NativeRuntimeStorageHost;
    use operit_store::RuntimeStorePaths::RuntimeStorePaths;
    use std::sync::Arc;

    /// Reading a selection preserves its synchronized value while the provider is unavailable.
    #[test]
    fn unavailable_provider_keeps_saved_chat_and_node_selections() {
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
        )
        .unwrap();
        let draft = history
            .newChatDraft("Saved selection".into(), Default::default(), None, None)
            .unwrap();
        let chat = history.commitChatDraft(draft, None).unwrap();
        let models = ModelConfigManager::withStorage(storage);
        let target = PluginExtensionTarget::Chat {
            chatId: chat.id.clone(),
        };
        let saved = serde_json::json!({"providerId": "unavailable", "modelId": "saved-model"});
        history
            .writePluginExtension(OWNER, &target, saved.clone())
            .unwrap();

        for _ in 0..2 {
            assert_eq!(
                ChatModelBindingService::read(&history, &models, &chat.id).unwrap(),
                Some(FunctionModelBinding::new(
                    "unavailable".into(),
                    "saved-model".into()
                ))
            );
            assert_eq!(
                history.readPluginExtension(OWNER, &target).unwrap(),
                Some(saved.clone())
            );
        }

        let local = FunctionModelBinding::new("device-provider".into(), "device-model".into());
        ChatModelBindingService::nodeSelections(&models)
            .setTypedEntry(&format!("chat:{}", chat.id), &local)
            .unwrap();
        assert_eq!(
            ChatModelBindingService::read(&history, &models, &chat.id).unwrap(),
            Some(local)
        );
        ChatModelBindingService::removeLocalSelection(&models, &chat.id).unwrap();
        assert_eq!(
            history.readPluginExtension(OWNER, &target).unwrap(),
            Some(saved)
        );
        assert_eq!(
            ChatModelBindingService::read(&history, &models, &chat.id).unwrap(),
            Some(FunctionModelBinding::new(
                "unavailable".into(),
                "saved-model".into()
            ))
        );
        let _ = std::fs::remove_dir_all(root);
    }
}
