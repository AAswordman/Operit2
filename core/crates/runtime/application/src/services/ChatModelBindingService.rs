use crate::data::preferences::FunctionalConfigManager::FunctionModelBinding;
use crate::data::preferences::ModelConfigManager::{ModelConfigError, ModelConfigManager};
use operit_model::ModelConfigData::ApiProviderType;
use operit_model::PluginExtensionTarget::PluginExtensionTarget;
use operit_store::repository::ChatHistoryManager::ChatHistoryManager;
use operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore;
use operit_store::PreferencesDataStore::CoreNodeStateStore;
use serde::Deserialize;

/// Owns native per-conversation model selections across the CoreNode and Space stores.
pub(crate) struct ChatModelBindingService;

/// Keeps model selection separate from plugin configuration and message author identity.
const OWNER: &str = "host.chat.model.selection";

impl ChatModelBindingService {
    /// Checks the conversation's selection before reserving its execution generation.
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
        let binding =
            FunctionModelBinding::deserialize(&value).map_err(|error| error.to_string())?;
        match models.getModelProfile(&binding.providerId, &binding.modelId) {
            Ok(_) => Ok(Some(FunctionModelBinding::new(
                binding.providerId,
                binding.modelId,
            ))),
            Err(ModelConfigError::ProviderNotFound(_) | ModelConfigError::ModelNotFound(_)) => {
                // Preserve incoming selections when the chat arrives before its model profile.
                let validated_on = value.get("validatedOnNodeId").and_then(|id| id.as_str());
                if let Some(validated_on) = validated_on {
                    let identity = CoreNodeIdentityStore::new(models.storage.clone()).identity()?;
                    if identity.nodeId.as_str() == validated_on {
                        history
                            .deletePluginExtension(OWNER, &target)
                            .map_err(|error| error.to_string())?;
                        return Ok(None);
                    }
                }
                Ok(Some(binding))
            }
            Err(error) => Err(error.to_string()),
        }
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

                let mut value = serde_json::json!({
                    "providerId": binding.providerId,
                    "modelId": binding.modelId,
                });
                if !ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId) {
                    let identity = CoreNodeIdentityStore::new(models.storage.clone()).identity()?;
                    value["validatedOnNodeId"] = serde_json::Value::String(identity.nodeId);
                }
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

    pub(crate) fn removeLocalSelection(models: &ModelConfigManager, chat_id: &str) -> Result<(), String> {
        Self::nodeSelections(models)
            .removeEntry(&format!("chat:{chat_id}"))
            .map_err(|error| error.to_string())
    }

    fn nodeSelections(models: &ModelConfigManager) -> CoreNodeStateStore {
        CoreNodeStateStore::newWithStorage(
            models.storage.clone(),
            operit_util::RuntimeStorageLayout::RUNTIME_DEVICE_CHAT_MODEL_SELECTION_PATH,
        )
    }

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
