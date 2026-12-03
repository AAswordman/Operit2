use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::data::preferences::ModelConfigManager::{ModelConfigError, ModelConfigManager};
use operit_model::FunctionType::FunctionType;
use operit_model::ModelConfigData::ModelBindingAdjustment;
use operit_store::PreferencesDataStore::{
    stringPreferencesKey, CoreNodeStateStore, Flow, Preferences, PreferencesDataStore,
    PreferencesDataStoreError,
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct FunctionModelBinding {
    pub providerId: String,
    pub modelId: String,
    /// Marks a binding that dynamically follows the chat model binding.
    #[serde(default)]
    pub followsChat: bool,
}

impl Default for FunctionModelBinding {
    fn default() -> Self {
        Self {
            providerId: ModelConfigManager::DEFAULT_PROVIDER_ID.to_string(),
            modelId: ModelConfigManager::DEFAULT_MODEL_ID.to_string(),
            followsChat: false,
        }
    }
}

impl FunctionModelBinding {
    /// Creates a model binding for one function using the supplied provider and model.
    pub fn new(providerId: String, modelId: String) -> Self {
        Self {
            providerId,
            modelId,
            followsChat: false,
        }
    }
}

#[derive(Debug, Error)]
pub enum FunctionalConfigError {
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("store error: {0}")]
    Store(#[from] PreferencesDataStoreError),
    #[error("model config manager error: {0}")]
    ModelConfigManager(String),
    #[error("unknown FunctionType: {0}")]
    UnknownFunctionType(String),
}

#[derive(Clone)]
pub struct FunctionalConfigManager {
    functionalConfigDataStore: PreferencesDataStore,
    deviceBindingStore: CoreNodeStateStore,
    modelConfigManager: ModelConfigManager,
}

impl FunctionalConfigManager {
    /// Returns the runtime storage host this manager is bound to, so callers
    /// can rebuild related managers against the same identity root.
    pub(crate) fn storageHost(&self) -> std::sync::Arc<dyn operit_host_api::RuntimeStorageHost> {
        self.modelConfigManager.storageHost()
    }
}

impl FunctionalConfigManager {
    /// Opens this owner's versioned store through the supplied runtime storage host.
    pub(crate) fn preferenceStore(
        storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
        path: impl Into<String>,
    ) -> PreferencesDataStore {
        PreferencesDataStore::newWithStorage(storage, path)
            .withSchema(Self::PREFERENCES_VERSION, Self::migratePreferences)
    }

    const PREFERENCES_VERSION: u32 = 3;

    /// Returns the preference key that stores function-to-model bindings.
    pub fn FUNCTION_MODEL_BINDING() -> operit_store::PreferencesDataStore::PreferencesKey {
        stringPreferencesKey("function_model_binding")
    }

    /// Opens function bindings backed by an explicit runtime storage host.
    pub fn withStorage(storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>) -> Self {
        Self::forModelConfig(ModelConfigManager::withStorage(storage))
    }

    /// Opens both preference owners against the supplied model manager's identity.
    pub(crate) fn forModelConfig(modelConfigManager: ModelConfigManager) -> Self {
        let storage = modelConfigManager.storage.clone();
        Self {
            functionalConfigDataStore: Self::preferenceStore(
                storage.clone(),
                operit_util::RuntimeStorageLayout::FUNCTIONAL_CONFIGS_PREFERENCES_PATH,
            ),
            deviceBindingStore: CoreNodeStateStore::newWithStorage(
                storage,
                operit_util::RuntimeStorageLayout::RUNTIME_DEVICE_FUNCTION_MODEL_BINDINGS_PATH,
            ),
            modelConfigManager,
        }
    }

    /// Observes the effective bindings whenever Space preferences or this node's choices change.
    pub fn functionModelBindingFlow(
        &self,
    ) -> Result<Flow<HashMap<FunctionType, FunctionModelBinding>>, FunctionalConfigError> {
        let manager = self.clone();
        Ok(self
            .functionalConfigDataStore
            .dataFlow()
            .refreshOnFlow(self.deviceBindingStore.dataFlow())
            .mapResult(move |preferences| {
                let mut binding = manager.readOrInitializeFunctionModelBinding(&preferences)?;
                binding.extend(manager.readDeviceBinding()?);
                Self::normalizeBinding(&mut binding);
                Ok(binding)
            }))
    }

    /// Reads this node's explicit function selections without changing shared preferences.
    fn readDeviceBinding(
        &self,
    ) -> Result<HashMap<FunctionType, FunctionModelBinding>, PreferencesDataStoreError> {
        Self::readFunctionModelBinding(&self.deviceBindingStore.data()?)
    }

    /// Reads only bindings present in the persisted snapshot.
    fn readFunctionModelBinding(
        preferences: &Preferences,
    ) -> Result<HashMap<FunctionType, FunctionModelBinding>, PreferencesDataStoreError> {
        let Some(bindingJson) = preferences.get(&Self::FUNCTION_MODEL_BINDING()) else {
            return Ok(HashMap::new());
        };

        let rawMap: HashMap<String, FunctionModelBinding> =
            serde_json::from_value(bindingJson.clone())?;
        let mut binding = HashMap::new();
        for (key, value) in rawMap {
            let functionType = Self::parseFunctionType(&key)
                .map_err(|error| PreferencesDataStoreError::Message(error.to_string()))?;
            binding.insert(functionType, value);
        }
        Ok(binding)
    }

    /// Commits the backing default model before publishing any binding that refers to it.
    fn readOrInitializeFunctionModelBinding(
        &self,
        preferences: &Preferences,
    ) -> Result<HashMap<FunctionType, FunctionModelBinding>, PreferencesDataStoreError> {
        let binding = Self::readFunctionModelBinding(preferences)?;
        let missingFunctions = Self::functionTypeValues()
            .iter()
            .any(|function| !binding.contains_key(function));
        let usesDefaultModel = binding.values().any(|value| {
            value.providerId == ModelConfigManager::DEFAULT_PROVIDER_ID
                && value.modelId == ModelConfigManager::DEFAULT_MODEL_ID
        });
        if missingFunctions || usesDefaultModel {
            self.modelConfigManager
                .ensureDefaultModelConfig()
                .map_err(|error| PreferencesDataStoreError::Message(error.to_string()))?;
        }
        if !missingFunctions {
            return Ok(binding);
        }

        self.functionalConfigDataStore.try_edit_result(|preferences| {
            // Re-read under the store lock so a concurrent user edit keeps precedence.
            let mut binding = Self::readFunctionModelBinding(preferences)?;
            for (function, default) in Self::defaultBinding() {
                if !binding.contains_key(&function) {
                    Self::writeSharedBinding(preferences, &function, &default)?;
                    binding.insert(function, default);
                }
            }
            Ok(binding)
        })
    }

    /// Saves supplied device selections locally and applies portable assignments to Space.
    pub fn saveFunctionModelBinding(
        &self,
        mut binding: HashMap<FunctionType, FunctionModelBinding>,
    ) -> Result<(), FunctionalConfigError> {
        if binding.is_empty() {
            return self.resetAllFunctionConfigs();
        }
        if let Some(chat) = binding.get_mut(&FunctionType::CHAT) {
            chat.followsChat = false;
        }
        let currentDevice = self.readDeviceBinding()?;
        let deviceProviderIds: HashSet<&str> = currentDevice
            .values()
            .filter(|value| !value.followsChat)
            .map(|value| value.providerId.as_str())
            .collect();
        let mut deviceScopes = HashMap::new();
        for value in binding.values().filter(|value| !value.followsChat) {
            if !deviceScopes.contains_key(&value.providerId) {
                let scope = self.providerDeviceScope(&value.providerId)?;
                // Unavailable providers retain ownership established by the saved selection.
                deviceScopes.insert(
                    value.providerId.clone(),
                    scope.unwrap_or_else(|| deviceProviderIds.contains(value.providerId.as_str())),
                );
            }
        }
        let isDeviceSelection = |function: &FunctionType, value: &FunctionModelBinding| {
            // Re-saving an existing deliberate choice does not promote it after a scope move.
            currentDevice.get(function) == Some(value) || deviceScopes[&value.providerId]
        };
        let hasFollowers = binding.values().any(|value| value.followsChat);
        let followsExistingChat = hasFollowers && !binding.contains_key(&FunctionType::CHAT);
        let sharedBindings = if hasFollowers {
            Self::readFunctionModelBinding(&self.functionalConfigDataStore.data()?)?
        } else {
            HashMap::new()
        };
        let localChat = match binding.get(&FunctionType::CHAT) {
            Some(chat) => isDeviceSelection(&FunctionType::CHAT, chat),
            None if followsExistingChat => {
                currentDevice.contains_key(&FunctionType::CHAT)
                    || match sharedBindings.get(&FunctionType::CHAT) {
                        Some(chat) => self.providerDeviceScope(&chat.providerId)? == Some(true),
                        None => false,
                    }
            }
            None => false,
        };
        let mut shared = HashMap::new();
        let mut device = HashMap::new();
        for (function, value) in binding {
            if value.followsChat {
                if localChat {
                    // A Space follower already tracks the overlaid Chat on this node.
                    let followsShared = sharedBindings
                        .get(&function)
                        .is_some_and(|value| value.followsChat);
                    if !followsShared || currentDevice.contains_key(&function) {
                        device.insert(function, Self::followChatBinding());
                    }
                } else {
                    shared.insert(function, Self::followChatBinding());
                }
            } else if isDeviceSelection(&function, &value) {
                device.insert(function, value);
            } else {
                shared.insert(function, value);
            }
        }

        // Preserve the portable whole-map import behavior. Device edits leave the
        // independent Space assignments in place, including their unavailable IDs.
        let replaceShared = currentDevice.is_empty()
            && device.is_empty()
            && !followsExistingChat;
        self.persistBindingChoices(shared, device, replaceShared)
    }

    /// Returns the committed scope, leaving absent provider IDs distinguishable from portable ones.
    fn providerDeviceScope(&self, providerId: &str) -> Result<Option<bool>, FunctionalConfigError> {
        match self.modelConfigManager.getProviderProfile(providerId)
            .and_then(|provider| self.modelConfigManager.providerIsDeviceScoped(&provider)) {
            Ok(deviceScoped) => Ok(Some(deviceScoped)),
            Err(ModelConfigError::ProviderNotFound(_) | ModelConfigError::DynamicProviderUnavailable(_)) => Ok(None),
            Err(error) => Err(error),
        }
        .map_err(Self::modelConfigError)
    }

    /// Classifies an explicitly chosen pair after confirming that its model exists.
    fn checkedDeviceScope(
        &self,
        providerId: &str,
        modelId: &str,
    ) -> Result<bool, FunctionalConfigError> {
        let provider = self
            .modelConfigManager
            .getProviderProfile(providerId)
            .map_err(Self::modelConfigError)?;
        if !provider.models.iter().any(|model| model.id == modelId) {
            return Err(Self::modelConfigError(ModelConfigError::ModelNotFound(format!(
                "{providerId}:{modelId}"
            ))));
        }
        self.modelConfigManager
            .providerIsDeviceScoped(&provider)
            .map_err(Self::modelConfigError)
    }

    /// Converts model errors at the functional configuration boundary.
    fn modelConfigError(error: ModelConfigError) -> FunctionalConfigError {
        FunctionalConfigError::ModelConfigManager(error.to_string())
    }

    /// Creates a follow-chat link without copying another binding's model identity.
    fn followChatBinding() -> FunctionModelBinding {
        // The link carries no provider/model identity. Each node resolves it from effective Chat.
        FunctionModelBinding {
            providerId: String::new(),
            modelId: String::new(),
            followsChat: true,
        }
    }

    /// Commits Space assignments before clearing the device choices they replace.
    fn persistBindingChoices(
        &self,
        shared: HashMap<FunctionType, FunctionModelBinding>,
        device: HashMap<FunctionType, FunctionModelBinding>,
        replaceShared: bool,
    ) -> Result<(), FunctionalConfigError> {
        let previousDevice = if shared.is_empty() {
            HashMap::new()
        } else {
            self.readDeviceBinding()?
        };
        if replaceShared || !shared.is_empty() {
            self.functionalConfigDataStore.try_edit_result(|preferences| {
                if replaceShared {
                    return Self::writeFunctionModelBinding(preferences, &shared);
                }
                for (function, value) in &shared {
                    Self::writeSharedBinding(preferences, function, value)?;
                }
                Ok(())
            })?;
        }
        if device.is_empty() && shared.keys().all(|function| !previousDevice.contains_key(function)) {
            return Ok(());
        }
        self.deviceBindingStore.try_edit_result(|preferences| {
            let mut binding = Self::readFunctionModelBinding(preferences)?;
            for function in shared.keys() {
                // Keep a new local choice made while the Space edit was being committed.
                if previousDevice.get(function) == binding.get(function) {
                    binding.remove(function);
                }
            }
            binding.extend(device);
            if binding.is_empty() {
                preferences.remove(&Self::FUNCTION_MODEL_BINDING());
                Ok(())
            } else {
                Self::writeFunctionModelBinding(preferences, &binding)
            }
        })?;
        Ok(())
    }

    /// Projects follow-chat links onto an effective map for display and resolution.
    fn normalizeBinding(binding: &mut HashMap<FunctionType, FunctionModelBinding>) {
        let Some(chat) = binding.get_mut(&FunctionType::CHAT) else {
            for value in binding.values_mut() {
                value.followsChat = false;
            }
            return;
        };
        chat.followsChat = false;
        let providerId = chat.providerId.clone();
        let modelId = chat.modelId.clone();
        for value in binding.values_mut() {
            if value.followsChat {
                value.providerId = providerId.clone();
                value.modelId = modelId.clone();
            }
        }
    }

    /// Returns the effective binding for one function, resolving follow-chat links.
    fn resolveBinding(
        binding: &HashMap<FunctionType, FunctionModelBinding>,
        functionType: &FunctionType,
    ) -> Option<FunctionModelBinding> {
        let value = binding.get(functionType)?;
        if value.followsChat && *functionType != FunctionType::CHAT {
            let mut chat = binding.get(&FunctionType::CHAT)?.clone();
            chat.followsChat = false;
            return Some(chat);
        }
        Some(value.clone())
    }

    /// Updates one Space assignment without replacing concurrent edits to other roles.
    fn writeSharedBinding(
        preferences: &mut Preferences,
        functionType: &FunctionType,
        binding: &FunctionModelBinding,
    ) -> Result<(), PreferencesDataStoreError> {
        preferences.setObjectField(
            &Self::FUNCTION_MODEL_BINDING(),
            Self::functionTypeName(functionType.clone()),
            serde_json::to_value(binding)?,
        )
    }

    /// Writes the complete function binding map into one preferences snapshot.
    fn writeFunctionModelBinding(
        preferences: &mut Preferences,
        binding: &HashMap<FunctionType, FunctionModelBinding>,
    ) -> Result<(), PreferencesDataStoreError> {
        let stringBinding: HashMap<&str, &FunctionModelBinding> = binding
            .iter()
            .map(|(functionType, value)| (Self::functionTypeName(functionType.clone()), value))
            .collect();
        let encoded = serde_json::to_value(&stringBinding)?;
        preferences.set(&Self::FUNCTION_MODEL_BINDING(), encoded);
        Ok(())
    }

    /// Migrates functional preferences one schema version at a time.
    fn migratePreferences(
        version: u32,
        preferences: &mut Preferences,
    ) -> Result<(), PreferencesDataStoreError> {
        fn read(
            preferences: &Preferences,
        ) -> Result<BTreeMap<String, FunctionModelBinding>, PreferencesDataStoreError> {
            match preferences.get(&FunctionalConfigManager::FUNCTION_MODEL_BINDING()) {
                Some(serde_json::Value::String(encoded)) => Ok(serde_json::from_str(encoded)?),
                Some(value) => Ok(serde_json::from_value(value.clone())?),
                None => Ok(BTreeMap::new()),
            }
        }
        fn write(
            preferences: &mut Preferences,
            binding: BTreeMap<String, FunctionModelBinding>,
        ) -> Result<(), PreferencesDataStoreError> {
            let key = FunctionalConfigManager::FUNCTION_MODEL_BINDING();
            let value = match preferences.get(&key) {
                Some(value) if !value.is_string() => serde_json::to_value(binding)?,
                _ => serde_json::Value::String(serde_json::to_string(&binding)?),
            };
            preferences.set(&key, value);
            Ok(())
        }
        match version {
            0 => {
                let mut binding = read(preferences)?;
                if binding.is_empty() {
                    binding = Self::defaultBinding()
                        .into_iter()
                        .map(|(function, binding)| {
                            (Self::functionTypeName(function).to_owned(), binding)
                        })
                        .collect();
                }
                write(preferences, binding)
            }
            1 => {
                let mut binding = read(preferences)?;
                if !preferences.contains(&Self::FUNCTION_MODEL_BINDING()) {
                    return Ok(());
                }
                binding
                    .entry(Self::functionTypeName(FunctionType::TITLE_GENERATION).to_owned())
                    .or_default();
                write(preferences, binding)
            }
            2 => {
                if preferences.contains(&Self::FUNCTION_MODEL_BINDING()) {
                    let binding = read(preferences)?;
                    preferences.set(
                        &Self::FUNCTION_MODEL_BINDING(),
                        serde_json::to_value(binding)?,
                    );
                }
                Ok(())
            }
            from => Err(PreferencesDataStoreError::MissingMigration { from, to: from + 1 }),
        }
    }

    /// Reads the effective model binding for one runtime function.
    pub fn getModelBindingForFunction(
        &self,
        functionType: FunctionType,
    ) -> Result<FunctionModelBinding, FunctionalConfigError> {
        let binding = self.functionModelBindingFlow()?.first()?;
        Self::resolveBinding(&binding, &functionType).ok_or_else(|| {
            FunctionalConfigError::ModelConfigManager(format!(
                "missing model binding: {}",
                Self::functionTypeName(functionType)
            ))
        })
    }

    /// Assigns one runtime function to the specified provider and model.
    pub fn setModelForFunction(
        &self,
        functionType: FunctionType,
        providerId: String,
        modelId: String,
    ) -> Result<(), FunctionalConfigError> {
        let deviceScoped = self.checkedDeviceScope(&providerId, &modelId)?;
        let choice = HashMap::from([(functionType, FunctionModelBinding::new(providerId, modelId))]);
        if deviceScoped {
            self.persistBindingChoices(HashMap::new(), choice, false)
        } else {
            self.persistBindingChoices(choice, HashMap::new(), false)
        }
    }

    /// Assigns one runtime function to dynamically follow the chat model binding.
    pub fn setFunctionFollowChat(
        &self,
        functionType: FunctionType,
    ) -> Result<(), FunctionalConfigError> {
        if functionType == FunctionType::CHAT {
            return Err(FunctionalConfigError::ModelConfigManager(
                "chat binding cannot follow itself".to_string(),
            ));
        }
        self.assignFunctionsFollowChat([functionType])
    }

    /// Assigns every non-chat runtime function to follow the chat model binding.
    pub fn setAllFunctionsFollowChat(&self) -> Result<(), FunctionalConfigError> {
        self.assignFunctionsFollowChat(
            Self::functionTypeValues()
                .into_iter()
                .filter(|function| *function != FunctionType::CHAT),
        )
    }

    /// Saves follow-chat links to the same preference owner as the effective chat choice.
    fn assignFunctionsFollowChat(
        &self,
        functions: impl IntoIterator<Item = FunctionType>,
    ) -> Result<(), FunctionalConfigError> {
        let device = self.readDeviceBinding()?;
        let deviceChat = if device.contains_key(&FunctionType::CHAT) {
            true
        } else {
            let chat = self.getModelBindingForFunction(FunctionType::CHAT)?;
            self.checkedDeviceScope(&chat.providerId, &chat.modelId)?
        };
        let choices = functions
            .into_iter()
            .map(|function| (function, Self::followChatBinding()))
            .collect();
        if deviceChat {
            self.persistBindingChoices(HashMap::new(), choices, false)
        } else {
            self.persistBindingChoices(choices, HashMap::new(), false)
        }
    }

    /// Restores one runtime function to the default provider and model.
    pub fn resetFunctionConfig(
        &self,
        functionType: FunctionType,
    ) -> Result<(), FunctionalConfigError> {
        self.modelConfigManager
            .ensureDefaultModelConfig()
            .map_err(Self::modelConfigError)?;
        self.persistBindingChoices(
            HashMap::from([(functionType, FunctionModelBinding::default())]),
            HashMap::new(),
            false,
        )
    }

    /// Restores every runtime function to the default provider and model map.
    pub fn resetAllFunctionConfigs(&self) -> Result<(), FunctionalConfigError> {
        self.modelConfigManager
            .ensureDefaultModelConfig()
            .map_err(Self::modelConfigError)?;
        self.persistBindingChoices(Self::defaultBinding(), HashMap::new(), true)
    }

    /// Reassigns bindings on `providerId` whose target model is absent from `remainingModelIds`.
    pub(crate) fn reconcileRemovedProviderModels(
        &self,
        providerId: &str,
        remainingModelIds: &[String],
        preferredChatModelId: Option<&str>,
        generalReplacementId: Option<&str>,
    ) -> Result<Vec<ModelBindingAdjustment>, FunctionalConfigError> {
        // Device selections retain the exact configured pair when a model disappears.
        if self.providerDeviceScope(providerId)? != Some(false) {
            return Ok(Vec::new());
        }
        let remaining: HashSet<&str> = remainingModelIds.iter().map(String::as_str).collect();
        self.functionalConfigDataStore.try_edit_result(
            |preferences| -> Result<Vec<ModelBindingAdjustment>, FunctionalConfigError> {
                let mut binding = Self::readFunctionModelBinding(preferences)?;
                let mut adjustments = Vec::new();

                if let Some(chat) = binding.get_mut(&FunctionType::CHAT) {
                    if chat.providerId == providerId && !remaining.contains(chat.modelId.as_str()) {
                        let previousModelId = chat.modelId.clone();
                        let nextModelId = preferredChatModelId.map(str::to_string);
                        if let Some(nextId) = &nextModelId {
                            chat.modelId = nextId.clone();
                            Self::writeSharedBinding(preferences, &FunctionType::CHAT, chat)?;
                        }
                        adjustments.push(ModelBindingAdjustment {
                            functionType: FunctionType::CHAT,
                            previousModelId,
                            newModelId: nextModelId,
                        });
                    }
                }

                let mut otherFunctions: Vec<FunctionType> = binding
                    .keys()
                    .filter(|functionType| **functionType != FunctionType::CHAT)
                    .cloned()
                    .collect();
                otherFunctions
                    .sort_by_key(|functionType| Self::functionTypeName(functionType.clone()));

                for functionType in otherFunctions {
                    let Some(entry) = binding.get_mut(&functionType) else {
                        continue;
                    };
                    if entry.followsChat
                        || entry.providerId != providerId
                        || remaining.contains(entry.modelId.as_str())
                    {
                        continue;
                    }
                    let previousModelId = entry.modelId.clone();
                    let nextModelId = generalReplacementId.map(str::to_string);
                    if let Some(nextId) = &nextModelId {
                        entry.modelId = nextId.clone();
                        Self::writeSharedBinding(preferences, &functionType, entry)?;
                    }
                    adjustments.push(ModelBindingAdjustment {
                        functionType,
                        previousModelId,
                        newModelId: nextModelId,
                    });
                }

                Ok(adjustments)
            },
        )
    }

    /// Builds the complete default binding map for every functional model role.
    fn defaultBinding() -> HashMap<FunctionType, FunctionModelBinding> {
        Self::functionTypeValues()
            .into_iter()
            .map(|functionType| {
                (
                    functionType,
                    FunctionModelBinding::new(
                        ModelConfigManager::DEFAULT_PROVIDER_ID.to_string(),
                        ModelConfigManager::DEFAULT_MODEL_ID.to_string(),
                    ),
                )
            })
            .collect()
    }

    /// Lists every functional model role persisted in the binding map.
    fn functionTypeValues() -> Vec<FunctionType> {
        vec![
            FunctionType::CHAT,
            FunctionType::SUMMARY,
            FunctionType::TITLE_GENERATION,
            FunctionType::MEMORY,
            FunctionType::UI_CONTROLLER,
            FunctionType::TRANSLATION,
            FunctionType::GREP,
            FunctionType::ROLE_RESPONSE_PLANNER,
            FunctionType::IMAGE_RECOGNITION,
            FunctionType::AUDIO_RECOGNITION,
            FunctionType::VIDEO_RECOGNITION,
        ]
    }

    /// Serializes a functional model role for preference storage.
    fn functionTypeName(functionType: FunctionType) -> &'static str {
        match functionType {
            FunctionType::CHAT => "CHAT",
            FunctionType::SUMMARY => "SUMMARY",
            FunctionType::TITLE_GENERATION => "TITLE_GENERATION",
            FunctionType::MEMORY => "MEMORY",
            FunctionType::UI_CONTROLLER => "UI_CONTROLLER",
            FunctionType::TRANSLATION => "TRANSLATION",
            FunctionType::GREP => "GREP",
            FunctionType::ROLE_RESPONSE_PLANNER => "ROLE_RESPONSE_PLANNER",
            FunctionType::IMAGE_RECOGNITION => "IMAGE_RECOGNITION",
            FunctionType::AUDIO_RECOGNITION => "AUDIO_RECOGNITION",
            FunctionType::VIDEO_RECOGNITION => "VIDEO_RECOGNITION",
        }
    }

    /// Parses a persisted functional model role name.
    fn parseFunctionType(value: &str) -> Result<FunctionType, FunctionalConfigError> {
        match value {
            "CHAT" => Ok(FunctionType::CHAT),
            "SUMMARY" => Ok(FunctionType::SUMMARY),
            "TITLE_GENERATION" => Ok(FunctionType::TITLE_GENERATION),
            "MEMORY" => Ok(FunctionType::MEMORY),
            "UI_CONTROLLER" => Ok(FunctionType::UI_CONTROLLER),
            "TRANSLATION" => Ok(FunctionType::TRANSLATION),
            "GREP" => Ok(FunctionType::GREP),
            "ROLE_RESPONSE_PLANNER" => Ok(FunctionType::ROLE_RESPONSE_PLANNER),
            "IMAGE_RECOGNITION" => Ok(FunctionType::IMAGE_RECOGNITION),
            "AUDIO_RECOGNITION" => Ok(FunctionType::AUDIO_RECOGNITION),
            "VIDEO_RECOGNITION" => Ok(FunctionType::VIDEO_RECOGNITION),
            _ => Err(FunctionalConfigError::UnknownFunctionType(
                value.to_string(),
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{FunctionModelBinding, FunctionType, FunctionalConfigManager};
    use std::collections::HashMap;

    #[test]
    fn migration_encoding_is_deterministic_and_keeps_custom_title_binding() {
        use operit_store::PreferencesDataStore::emptyPreferences;
        let key = FunctionalConfigManager::FUNCTION_MODEL_BINDING();
        for version in [0, 1] {
            let mut source = emptyPreferences();
            if version == 1 {
                source.set(
                    &key,
                    serde_json::json!({"CHAT":binding("p","chat",false),
                    "TITLE_GENERATION":binding("p","title",false)})
                    .to_string(),
                );
            }
            let mut expected = source.clone();
            FunctionalConfigManager::migratePreferences(version, &mut expected).unwrap();
            for _ in 0..32 {
                let mut actual = source.clone();
                FunctionalConfigManager::migratePreferences(version, &mut actual).unwrap();
                assert_eq!(actual, expected);
            }
            if version == 1 {
                FunctionalConfigManager::migratePreferences(2, &mut expected).unwrap();
                assert_eq!(
                    expected.get(&key).unwrap()["TITLE_GENERATION"]["modelId"],
                    "title"
                );
            }
        }
    }

    /// Plugin databases are absent from these fixtures, so uninstalling never opens SQLite.
    fn sqliteHost() -> std::sync::Arc<dyn operit_host_api::RuntimeSqliteHost> {
        use operit_host_native_storage::NativeRuntimeStorageHost;
        let root = std::env::temp_dir().join(format!("operit-config-sqlite-{}", uuid::Uuid::new_v4()));
        std::sync::Arc::new(NativeRuntimeStorageHost::new(root.clone(), root))
    }

    struct ConfigFixture {
        root: std::path::PathBuf,
        storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
        manager: FunctionalConfigManager,
    }

    impl ConfigFixture {
        /// Creates isolated preferences with a local catalog instead of making network requests.
        fn new() -> Self {
            let fixture = Self::isolated();
            operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(fixture.storage.clone());
            fixture
        }

        fn isolated() -> Self {
            use operit_host_native_storage::NativeRuntimeStorageHost;

            let root = std::env::temp_dir()
                .join(format!("operit-default-config-{}", uuid::Uuid::new_v4()));
            let runtime = root.join("runtime");
            let workspaces = root.join("workspaces");
            let storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost> =
                std::sync::Arc::new(NativeRuntimeStorageHost::new(
                    runtime.clone(),
                    workspaces.clone(),
                ));
            let catalog = operit_util::RuntimeStorageLayout::RUNTIME_MODELS_DEV_CACHE_DIR_PATH;
            storage.writeBytes(&format!("{catalog}/api.json"), br#"{"fixture":{"models":{}}}"#).unwrap();
            storage.writeBytes(&format!("{catalog}/models.json"), b"{}").unwrap();
            storage.writeBytes(&format!("{catalog}/downloaded.json"), br#"{"updatedAt":1}"#).unwrap();

            let manager = FunctionalConfigManager::withStorage(storage.clone());
            Self {
                root,
                storage,
                manager,
            }
        }

        fn modelStore(&self) -> operit_store::PreferencesDataStore::PreferencesDataStore {
            super::ModelConfigManager::preferenceStore(
                self.storage.clone(),
                operit_util::RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH,
            )
        }
    }

    impl Drop for ConfigFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn missing_bindings_persist_default_provider_model_and_editable_bindings() {
        use super::ModelConfigManager;
        use operit_model::ModelConfigData::ProviderProfile;
        use operit_store::PreferencesDataStore::stringPreferencesKey;

        for empty_map in [false, true] {
            let fixture = ConfigFixture::new();
            let manager = &fixture.manager;
            manager
                .functionalConfigDataStore
                .edit(|preferences| {
                    let key = FunctionalConfigManager::FUNCTION_MODEL_BINDING();
                    if empty_map {
                        preferences.set(&key, serde_json::json!({}));
                    } else {
                        preferences.remove(&key);
                    }
                })
                .unwrap();
            manager
                .modelConfigManager
                .deleteProvider(ModelConfigManager::DEFAULT_PROVIDER_ID)
                .unwrap();
            let store = fixture.modelStore();
            let key = stringPreferencesKey(&format!(
                "provider_{}",
                ModelConfigManager::DEFAULT_PROVIDER_ID
            ));
            assert!(!store.data().unwrap().contains(&key));

            let chat = manager
                .getModelBindingForFunction(FunctionType::CHAT)
                .unwrap();
            let persisted = manager.functionalConfigDataStore.data().unwrap();
            assert_eq!(
                FunctionalConfigManager::readFunctionModelBinding(&persisted).unwrap(),
                FunctionalConfigManager::defaultBinding(),
            );
            let mut provider: ProviderProfile =
                serde_json::from_value(store.data().unwrap().get(&key).unwrap().clone()).unwrap();
            assert!(provider.models.iter().any(|model| model.id == chat.modelId));
            let model_manager = &manager.modelConfigManager;
            model_manager
                .getResolvedModelConfig(&chat.providerId, &chat.modelId)
                .unwrap();
            model_manager
                .getThinkingSettingsForModel(&chat.providerId, &chat.modelId)
                .unwrap();
            assert!(model_manager
                .getProviderProfiles()
                .unwrap()
                .iter()
                .any(|value| value.id == chat.providerId));

            provider.apiKey = "test-persisted-key".into();
            model_manager.updateProviderProfile(provider).unwrap();
            let before = manager
                .functionalConfigDataStore
                .syncSnapshot()
                .unwrap()
                .token()
                .unwrap();
            let model_before = store.syncSnapshot().unwrap().token().unwrap();
            // Open fresh storage hosts so these reads cannot use either manager's cache.
            let cold_storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost> =
                std::sync::Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
                    fixture.root.join("runtime"),
                    fixture.root.join("workspaces"),
                ));
            let cold_bindings = FunctionalConfigManager::preferenceStore(
                cold_storage.clone(),
                operit_util::RuntimeStorageLayout::FUNCTIONAL_CONFIGS_PREFERENCES_PATH,
            )
            .data()
            .unwrap();
            assert_eq!(cold_bindings, persisted);
            let cold_models = ModelConfigManager::preferenceStore(
                cold_storage,
                operit_util::RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH,
            )
            .data()
            .unwrap();
            assert_eq!(cold_models.get(&key).unwrap()["apiKey"], "test-persisted-key");
            let reopened = FunctionalConfigManager::withStorage(fixture.storage.clone());
            assert_eq!(
                reopened
                    .getModelBindingForFunction(FunctionType::CHAT)
                    .unwrap(),
                chat
            );
            assert_eq!(
                reopened
                    .modelConfigManager
                    .getResolvedModelConfig(&chat.providerId, &chat.modelId)
                    .unwrap()
                    .apiKey,
                "test-persisted-key",
            );
            assert_eq!(
                manager
                    .functionalConfigDataStore
                    .syncSnapshot()
                    .unwrap()
                    .token()
                    .unwrap(),
                before
            );
            assert_eq!(store.syncSnapshot().unwrap().token().unwrap(), model_before);
        }
    }

    #[test]
    fn partial_bindings_are_completed_in_storage_without_replacing_user_choices() {
        let fixture = ConfigFixture::new();
        let manager = &fixture.manager;
        manager
            .functionalConfigDataStore
            .edit(|preferences| {
                preferences.set(
                    &FunctionalConfigManager::FUNCTION_MODEL_BINDING(),
                    serde_json::json!({
                        "CHAT": binding("custom-provider", "custom-chat", false),
                        "SUMMARY": binding("custom-provider", "custom-chat", true),
                        "TRANSLATION": binding("translation-provider", "translation-model", false),
                    }),
                );
            })
            .unwrap();

        let bindings = manager.functionModelBindingFlow().unwrap().first().unwrap();
        let persisted = manager.functionalConfigDataStore.data().unwrap();
        assert_eq!(
            FunctionalConfigManager::readFunctionModelBinding(&persisted).unwrap(),
            bindings
        );
        assert_eq!(
            bindings.len(),
            FunctionalConfigManager::functionTypeValues().len()
        );
        assert_eq!(
            bindings[&FunctionType::CHAT],
            binding("custom-provider", "custom-chat", false)
        );
        assert_eq!(
            bindings[&FunctionType::TRANSLATION],
            binding("translation-provider", "translation-model", false)
        );
        assert!(bindings[&FunctionType::SUMMARY].followsChat);
        assert_eq!(
            manager
                .getModelBindingForFunction(FunctionType::SUMMARY)
                .unwrap(),
            bindings[&FunctionType::CHAT]
        );
        assert_eq!(
            bindings[&FunctionType::MEMORY],
            FunctionModelBinding::default()
        );
    }

    #[test]
    fn missing_default_model_is_persisted_without_resetting_provider_settings() {
        use super::ModelConfigManager;

        let fixture = ConfigFixture::new();
        let manager = &fixture.manager;
        let model_manager = &manager.modelConfigManager;
        let mut provider = model_manager
            .getProviderProfile(ModelConfigManager::DEFAULT_PROVIDER_ID)
            .unwrap();
        provider.apiKey = "test-existing-key".into();
        provider.endpoint = "https://example.test/v1/chat/completions".into();
        model_manager.updateProviderProfile(provider).unwrap();
        model_manager
            .deleteModel(
                ModelConfigManager::DEFAULT_PROVIDER_ID,
                ModelConfigManager::DEFAULT_MODEL_ID,
            )
            .unwrap();
        assert!(model_manager
            .getModelProfile(
                ModelConfigManager::DEFAULT_PROVIDER_ID,
                ModelConfigManager::DEFAULT_MODEL_ID
            )
            .is_err());

        let flow = manager.functionModelBindingFlow().unwrap();
        let bindings = flow.first().unwrap();
        let chat = &bindings[&FunctionType::CHAT];
        let config = model_manager
            .getResolvedModelConfig(&chat.providerId, &chat.modelId)
            .unwrap();
        assert_eq!(config.apiKey, "test-existing-key");
        assert_eq!(
            config.apiEndpoint,
            "https://example.test/v1/chat/completions"
        );

        // An existing flow also repairs a later deleted binding on its next read.
        manager
            .functionalConfigDataStore
            .edit(|preferences| {
                preferences.remove(&FunctionalConfigManager::FUNCTION_MODEL_BINDING());
            })
            .unwrap();
        assert_eq!(flow.first().unwrap(), bindings);
        assert!(manager
            .functionalConfigDataStore
            .data()
            .unwrap()
            .contains(&FunctionalConfigManager::FUNCTION_MODEL_BINDING()));
    }

    #[test]
    fn device_choices_preserve_the_independent_space_bindings() {
        use operit_model::ModelConfigData::{ApiProviderType, ModelProfile, ProviderProfile};
        use operit_store::ExtensionStore::ExtensionStore;

        let fixture = ConfigFixture::isolated();
        let manager = &fixture.manager;
        let space = &manager.functionalConfigDataStore;
        let packages = ExtensionStore::new(fixture.storage.clone());
        let package = "fixture-models";
        packages
            .registerDevice(
                "package",
                package,
                "",
                serde_json::json!({
                    "builtin": false,
                    "members": [package],
                    "enabledNames": [],
                    "disabledNames": [],
                    "subpackageStates": {},
                    "order": 0,
                    "installationId": "11111111111111111111111111111111",
                }),
            )
            .unwrap();
        let mut provider = ProviderProfile::new(
            "device-profile".into(),
            "Device models".into(),
            ApiProviderType::OTHER,
            "https://example.test".into(),
        );
        provider.providerTypeId = format!("toolpkg:{package}:chat");
        provider.models = vec![ModelProfile::new("chat".into()), ModelProfile::new("title".into())];
        fixture.modelStore().edit(|preferences| {
            preferences.set(&operit_store::PreferencesDataStore::stringPreferencesKey(
                &format!("provider_{}", provider.id)), serde_json::to_value(&provider).unwrap());
        }).unwrap();

        let flow = manager.functionModelBindingFlow().unwrap();
        flow.first().unwrap();
        manager.setFunctionFollowChat(FunctionType::SUMMARY).unwrap();
        let before = space.syncSnapshot().unwrap().token().unwrap();
        let localChat = binding(&provider.id, "chat", false);
        let localTitle = binding(&provider.id, "title", false);
        manager
            .setModelForFunction(FunctionType::CHAT, provider.id.clone(), "chat".into())
            .unwrap();
        manager.setFunctionFollowChat(FunctionType::MEMORY).unwrap();
        let effective = flow.first().unwrap();
        manager
            .saveFunctionModelBinding(HashMap::from([
                (FunctionType::CHAT, localChat.clone()),
                (FunctionType::SUMMARY, effective[&FunctionType::SUMMARY].clone()),
                (FunctionType::TITLE_GENERATION, localTitle.clone()),
            ]))
            .unwrap();
        assert_eq!(space.syncSnapshot().unwrap().token().unwrap(), before);
        let local = manager.readDeviceBinding().unwrap();
        assert_eq!(local[&FunctionType::CHAT], localChat);
        assert_eq!(local[&FunctionType::TITLE_GENERATION], localTitle);
        assert!(!local.contains_key(&FunctionType::SUMMARY));

        let peerChat = binding("missing-space-provider", "saved-chat", false);
        let peerTranslation = binding("peer-provider", "translation", false);
        // Simulate newer synchronized assignments while the local Chat override is active.
        space.try_edit_result(|preferences| {
            FunctionalConfigManager::writeSharedBinding(preferences, &FunctionType::CHAT, &peerChat)?;
            FunctionalConfigManager::writeSharedBinding(
                preferences,
                &FunctionType::TRANSLATION,
                &peerTranslation,
            )
        }).unwrap();
        let shared = space.data().unwrap();
        let peer = ConfigFixture::isolated();
        let key = FunctionalConfigManager::FUNCTION_MODEL_BINDING();
        peer.manager.functionalConfigDataStore
            .edit(|preferences| preferences.set(&key, shared.get(&key).unwrap().clone()))
            .unwrap();
        assert_eq!(
            peer.manager.getModelBindingForFunction(FunctionType::SUMMARY).unwrap(),
            peerChat,
        );

        // Scope changes affect new selections. The deliberate override survives a re-save.
        packages.moveScope("package", package, "space", sqliteHost()).unwrap();
        assert_eq!(manager.providerDeviceScope(&provider.id).unwrap(), Some(false));
        let moved = flow.first().unwrap();
        assert_eq!(moved[&FunctionType::CHAT], localChat);
        manager.saveFunctionModelBinding(moved).unwrap();
        assert_eq!(space.data().unwrap(), shared);
        packages.delete("package", package, sqliteHost()).unwrap();
        assert_eq!(manager.modelConfigManager.getProviderProfile(&provider.id).unwrap(), provider);

        let coldStorage = std::sync::Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
            fixture.root.join("runtime"),
            fixture.root.join("workspaces"),
        ));
        let reopened = FunctionalConfigManager::forModelConfig(
            super::ModelConfigManager::withStorage(coldStorage),
        );
        assert_eq!(reopened.providerDeviceScope(&provider.id).unwrap(), None);
        let effective = reopened.functionModelBindingFlow().unwrap().first().unwrap();
        assert_eq!(effective[&FunctionType::CHAT], localChat);
        assert_eq!(effective[&FunctionType::SUMMARY], binding(&provider.id, "chat", true));
        assert_eq!(effective[&FunctionType::MEMORY], effective[&FunctionType::SUMMARY]);
        assert_eq!(effective[&FunctionType::TITLE_GENERATION], localTitle);
        assert_eq!(effective[&FunctionType::TRANSLATION], peerTranslation);
        reopened.saveFunctionModelBinding(effective).unwrap();
        assert_eq!(reopened.functionalConfigDataStore.data().unwrap(), shared);

        reopened.resetFunctionConfig(FunctionType::TITLE_GENERATION).unwrap();
        let default = FunctionModelBinding::default();
        reopened
            .setModelForFunction(FunctionType::CHAT, default.providerId.clone(), default.modelId.clone())
            .unwrap();
        assert_eq!(reopened.getModelBindingForFunction(FunctionType::SUMMARY).unwrap(), default);
        assert_eq!(reopened.getModelBindingForFunction(FunctionType::TITLE_GENERATION).unwrap(), default);
        assert_eq!(reopened.getModelBindingForFunction(FunctionType::TRANSLATION).unwrap(), peerTranslation);
        reopened.resetAllFunctionConfigs().unwrap();
        assert!(reopened.readDeviceBinding().unwrap().is_empty());
    }

    /// Backup import preserves dormant plugin profiles in the ordinary model preference owner.
    #[test]
    fn dormant_plugin_profiles_use_the_existing_model_store() {
        use operit_model::ModelConfigData::{ApiProviderType, ModelProfile, ProviderProfile};
        use operit_store::PreferencesDataStore::stringPreferencesKey;

        let fixture = ConfigFixture::isolated();
        let mut provider = ProviderProfile::new(
            "dormant-profile".into(), "Dormant plugin".into(), ApiProviderType::OTHER,
            "https://example.test".into(),
        );
        provider.providerTypeId = "toolpkg:uninstalled-package:chat".into();
        provider.models = vec![ModelProfile::new("saved-model".into())];
        let backup = serde_json::to_string(&vec![provider.clone()]).unwrap();
        fixture.manager.modelConfigManager.importAllProvidersFromBackupContent(&backup).unwrap();
        let values = fixture.modelStore().data().unwrap();
        assert_eq!(values.get(&stringPreferencesKey("provider_dormant-profile")),
            Some(&serde_json::to_value(&provider).unwrap()));
        assert_eq!(fixture.manager.providerDeviceScope(&provider.id).unwrap(), None);
        assert_eq!(fixture.manager.modelConfigManager.getProviderProfile(&provider.id).unwrap(), provider);
    }

    #[test]
    fn read_invalid_bindings_still_reports_errors() {
        use operit_store::PreferencesDataStore::emptyPreferences;

        for invalid in [
            serde_json::json!({"CHAT": {"providerId": "p"}}),
            serde_json::json!({"UNKNOWN": binding("p", "m", false)}),
        ] {
            let mut preferences = emptyPreferences();
            preferences.set(&FunctionalConfigManager::FUNCTION_MODEL_BINDING(), invalid);
            assert!(FunctionalConfigManager::readFunctionModelBinding(&preferences).is_err());
        }
    }

    fn binding(provider: &str, model: &str, follows_chat: bool) -> FunctionModelBinding {
        FunctionModelBinding {
            providerId: provider.to_string(),
            modelId: model.to_string(),
            followsChat: follows_chat,
        }
    }

    #[test]
    fn normalize_syncs_followers_to_chat() {
        let mut map = HashMap::new();
        map.insert(
            FunctionType::CHAT,
            binding("chat-provider", "chat-model", true),
        );
        map.insert(
            FunctionType::SUMMARY,
            binding("old-provider", "old-model", true),
        );
        map.insert(
            FunctionType::TRANSLATION,
            binding("explicit-provider", "explicit-model", false),
        );

        FunctionalConfigManager::normalizeBinding(&mut map);

        assert!(!map[&FunctionType::CHAT].followsChat);
        assert_eq!(map[&FunctionType::SUMMARY].providerId, "chat-provider");
        assert_eq!(map[&FunctionType::SUMMARY].modelId, "chat-model");
        assert!(map[&FunctionType::SUMMARY].followsChat);
        assert_eq!(
            map[&FunctionType::TRANSLATION].providerId,
            "explicit-provider"
        );
        assert_eq!(map[&FunctionType::TRANSLATION].modelId, "explicit-model");
    }

    #[test]
    fn normalize_strips_followers_without_chat() {
        let mut map = HashMap::new();
        map.insert(
            FunctionType::SUMMARY,
            binding("old-provider", "old-model", true),
        );

        FunctionalConfigManager::normalizeBinding(&mut map);

        assert!(!map[&FunctionType::SUMMARY].followsChat);
    }

    #[test]
    fn resolve_returns_chat_binding_for_followers() {
        let mut map = HashMap::new();
        map.insert(
            FunctionType::CHAT,
            binding("chat-provider", "chat-model", false),
        );
        map.insert(
            FunctionType::SUMMARY,
            binding("chat-provider", "chat-model", true),
        );

        let resolved = FunctionalConfigManager::resolveBinding(&map, &FunctionType::SUMMARY)
            .expect("resolved summary");

        assert_eq!(resolved.providerId, "chat-provider");
        assert_eq!(resolved.modelId, "chat-model");
        assert!(!resolved.followsChat);
    }

    #[test]
    fn resolve_keeps_explicit_bindings() {
        let mut map = HashMap::new();
        map.insert(
            FunctionType::CHAT,
            binding("chat-provider", "chat-model", false),
        );
        map.insert(
            FunctionType::SUMMARY,
            binding("summary-provider", "summary-model", false),
        );

        let resolved = FunctionalConfigManager::resolveBinding(&map, &FunctionType::SUMMARY)
            .expect("resolved summary");

        assert_eq!(resolved.providerId, "summary-provider");
        assert_eq!(resolved.modelId, "summary-model");
    }
}
