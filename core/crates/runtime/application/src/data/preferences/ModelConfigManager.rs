
use std::path::PathBuf;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use operit_providers::chat::llmprovider::ApiKeyProvider::{ApiKeyOutcome, ApiKeyPoolState};

type PoolStateRegistry = Vec<(Weak<dyn operit_host_api::RuntimeStorageHost>, Arc<Mutex<ApiKeyPoolState>>)>;

/// Shares node-local key health between managers using the same storage host.
fn keyPoolState(storage: &Arc<dyn operit_host_api::RuntimeStorageHost>) -> Arc<Mutex<ApiKeyPoolState>> {
    static REGISTRY: OnceLock<Mutex<PoolStateRegistry>> = OnceLock::new();
    let mut registry = REGISTRY.get_or_init(|| Mutex::new(Vec::new())).lock().expect("key health registry mutex poisoned");
    registry.retain(|(owner, _)| owner.strong_count() > 0);
    if let Some((_, state)) = registry.iter().find(|(owner, _)| owner.upgrade().is_some_and(|owner| Arc::ptr_eq(&owner, storage))) {
        return state.clone();
    }
    let state = Arc::new(Mutex::new(ApiKeyPoolState::default()));
    registry.push((Arc::downgrade(storage), state.clone()));
    state
}

use sha2::{Digest, Sha256};
use thiserror::Error;

use crate::data::preferences::ApiPreferences::ApiPreferences;
use crate::data::preferences::FunctionalConfigManager::FunctionalConfigManager;
use crate::data::preferences::ModelSpecResolver::{ModelSpecResolver, ResolvedThinking};
use super::ToolPkgProviderProfiles::Profiles as ToolPkgProfiles;
use crate::plugins::toolpkg::ToolPkgAiProviderRegistry::{
    RegisteredToolPkgAiProvider, ToolPkgAiProviderRegistry,
};
use crate::services::ModelCatalogService;
use crate::services::ToolPkgProviderAuthService::ToolPkgProviderAuthService;
use operit_local_models::LocalEngineManifest::LocalPlatformTarget;
use operit_local_models::LocalModelManifest::LocalModelKind;
use operit_local_models::LocalModelRegistryStore::LocalModelRegistryStore;
use operit_model::ModelCatalog::ModelCatalog;
use operit_model::ModelConfigData::{
    default_deepseek_model, default_deepseek_provider, ApiProviderType,
    AvailableProviderModel, AvailableProviderModelSource, ModelBindingAdjustment,
    ModelCapabilities, ModelCapabilityOverrides, ModelCatalogStatus, ModelConfigDefaults,
    ModelContextSpec, ModelProfile, ModelRequestSpec, ModelSummarySettings,
    ProviderCatalogEntry, ProviderModelSummary, ProviderModelSyncResult, ProviderProfile,
    ResolvedModelConfig,
};
use operit_model::ModelParameter::ModelParameter;
use operit_model::ModelThinking::{
    ModelThinkingSettings, ModelThinkingSpec, ThinkingLevel, ThinkingLevelOption,
};
use operit_providers::chat::llmprovider::ModelConfigConnectionTester::{
    ModelConfigConnectionTester, ModelConnectionTestReport,
};
use operit_providers::chat::enhance::MultiServiceManager::MultiServiceManager;
use operit_providers::chat::llmprovider::AIService::AIService;
use operit_providers::chat::llmprovider::ModelListFetcher::ModelListFetcher;
use operit_providers::chat::llmprovider::ThinkingDialect::ThinkingDialect;
use operit_providers::runtime_support::ProviderRuntimeContext;
use operit_store::PreferencesDataStore::{
    stringPreferencesKey, CoreNodeStateStore, Flow, Preferences, PreferencesDataStore,
    PreferencesDataStoreError,
};
use operit_store::RuntimeStorePaths::RuntimeStorePaths;

/// Error surface for provider and model configuration operations.
#[derive(Debug, Error)]
pub enum ModelConfigError {
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("store error: {0}")]
    Store(#[from] PreferencesDataStoreError),
    #[error("provider not found: {0}")]
    ProviderNotFound(String),
    #[error("provider name already exists: {0}")]
    ProviderNameAlreadyExists(String),
    #[error("model not found: {0}")]
    ModelNotFound(String),
    #[error("model already exists: {providerId}:{modelId}")]
    ModelAlreadyExists { providerId: String, modelId: String },
    #[error("missing model context: {0}")]
    MissingModelContext(String),
    #[error("missing model capabilities: {0}")]
    MissingModelCapabilities(String),
    #[error("missing model request spec: {0}")]
    MissingModelRequestSpec(String),
    #[error("invalid provider type: {0}")]
    InvalidProviderType(String),
    #[error("dynamic provider is unavailable: {0}")]
    DynamicProviderUnavailable(String),
    #[error("invalid provider auth method for {providerTypeId}: {authMethodId}")]
    InvalidProviderAuthMethod { providerTypeId: String, authMethodId: String },
    #[error("provider {0} keeps a single account")]
    ProviderAccountPoolUnsupported(String),
    #[error("ToolPkg provider credential cleanup failed: {0}")]
    ToolPkgProviderAuth(String),
    #[error("ToolPkg provider configuration: {0}")]
    ToolPkgProfileStorage(String),
    #[error("model list fetch error: {0}")]
    ModelListFetch(String),
    #[error("model capability catalog error: {0}")]
    ModelCatalog(String),
    #[error("connection test error: {0}")]
    ConnectionTest(String),
    #[error("local gateway error: {0}")]
    LocalGateway(String),
    #[error("invalid thinking level: {0}")]
    InvalidThinkingLevel(String),
    #[error("API key pool error: {0}")]
    ApiKeyPool(String),
    #[error("functional config error: {0}")]
    FunctionalConfig(String),
}

/// Reports the result of importing model configuration backup data.
#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize)]
#[allow(non_snake_case)]
pub struct ModelConfigImportResult {
    pub new: i32,
    pub updated: i32,
    pub skipped: i32,
    pub total: i32,
}

fn toolPkgAuthIdentityChanged(left: &ProviderProfile, right: &ProviderProfile) -> bool {
    (ApiProviderType::isToolPkgProviderTypeId(&left.providerTypeId)
        || ApiProviderType::isToolPkgProviderTypeId(&right.providerTypeId))
        && (!left.providerTypeId.trim().eq_ignore_ascii_case(right.providerTypeId.trim())
            || left.providerType != right.providerType
            || left.authMethodId != right.authMethodId
            || left.endpoint != right.endpoint)
}

/// The last completed connection check, including errors that prevented it from running.
#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[allow(non_snake_case)]
pub struct ModelConnectionTestResult {
    pub providerId: String,
    pub modelId: String,
    pub report: Option<ModelConnectionTestReport>,
    pub error: Option<String>,
}

#[derive(serde::Deserialize, serde::Serialize)]
struct StoredModelConnectionTest {
    fingerprint: String,
    result: ModelConnectionTestResult,
}

/// Stores provider profiles, model profiles, and resolved model configuration.
#[derive(Clone)]
pub struct ModelConfigManager {
    pub(crate) storage: Arc<dyn operit_host_api::RuntimeStorageHost>,
    modelConfigDataStore: PreferencesDataStore,
    connectionTestDataStore: CoreNodeStateStore,
    keyPoolState: Arc<Mutex<ApiKeyPoolState>>,
}

impl ModelConfigManager {
    /// Returns the runtime storage host this manager is bound to, so callers
    /// can rebuild related managers against the same identity root.
    pub(crate) fn storageHost(&self) -> Arc<dyn operit_host_api::RuntimeStorageHost> {
        self.storage.clone()
    }
    /// Opens this owner's versioned store through the supplied runtime storage host.
    pub(crate) fn preferenceStore(
        storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
        path: impl Into<String>,
    ) -> PreferencesDataStore {
        PreferencesDataStore::newWithStorage(storage, path)
            .withMigration(Self::PREFERENCES_VERSION, |from,context| {
                if from == 3 {
                    operit_store::Transaction::Rule::DropKey {key:"provider_list".into()}.apply(context).map_err(PreferencesDataStoreError::Message)?;
                }
                context.map_preferences(from,&Self::migratePreferences)
            })
    }

    const PREFERENCES_VERSION: u32 = 10;
    pub const DEFAULT_PROVIDER_ID: &'static str = ModelConfigDefaults::DEFAULT_PROVIDER_ID;
    pub const DEFAULT_MODEL_ID: &'static str = ModelConfigDefaults::DEFAULT_MODEL_ID;

    /// Returns the preference key storing provider profile order.
    pub fn PROVIDER_LIST_KEY() -> operit_store::PreferencesDataStore::PreferencesKey {
        stringPreferencesKey("provider_list")
    }

    /// Opens model configuration backed by an explicit runtime storage host.
    pub fn withStorage(storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>) -> Self {
        ModelCatalogService::bindCatalogStorage(storage.clone());
        Self {
            keyPoolState: keyPoolState(&storage),
            modelConfigDataStore: Self::preferenceStore(storage.clone(), operit_util::RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH),
            connectionTestDataStore: CoreNodeStateStore::newWithStorage(storage.clone(), operit_util::RuntimeStorageLayout::RUNTIME_MODEL_CONNECTION_TESTS_PATH),
            storage,
        }
    }
    /// Persists the default provider and model before a default function binding is used.
    pub(crate) fn ensureDefaultModelConfig(&self) -> Result<(), ModelConfigError> {
        let preferences = self.providerPreferences(self.modelConfigDataStore.data()?)?;
        match self.readProviderFromPreferences(&preferences, Self::DEFAULT_PROVIDER_ID) {
            Ok(provider)
                if provider
                    .models
                    .iter()
                    .any(|model| model.id == Self::DEFAULT_MODEL_ID) =>
            {
                return Ok(());
            }
            Ok(_) | Err(ModelConfigError::ProviderNotFound(_)) => {}
            Err(error) => return Err(error),
        }
        self.editConfiguration(|preferences| {
            let mut provider =
                match self.readProviderFromPreferences(preferences, Self::DEFAULT_PROVIDER_ID) {
                    Ok(provider) => provider,
                    Err(ModelConfigError::ProviderNotFound(_)) => default_deepseek_provider(),
                    Err(error) => return Err(error),
                };
            if !provider
                .models
                .iter()
                .any(|model| model.id == Self::DEFAULT_MODEL_ID)
            {
                provider.models.push(default_deepseek_model());
            }
            Self::writeProvider(preferences, &provider)?;
            Ok(())
        })
    }

    /// Observes the ordered provider id list.
    pub fn providerListFlow(&self) -> Result<Flow<Vec<String>>, ModelConfigError> {
        Ok(self.getProviderProfilesFlow()?.map(|profiles| {
            profiles.into_iter().map(|profile| profile.id).collect()
        }))
    }

    /// Reads the ordered provider id list.
    pub fn getProviderIds(&self) -> Result<Vec<String>, ModelConfigError> {
        Ok(self
            .getProviderProfiles()?
            .into_iter()
            .map(|provider| provider.id)
            .collect())
    }

    /// Observes all provider profiles in persisted order.
    pub fn getProviderProfilesFlow(&self) -> Result<Flow<Vec<ProviderProfile>>, ModelConfigError> {
        let manager = self.clone();
        Ok(self.modelConfigDataStore.dataFlow().refreshOnState(
            operit_store::ExtensionStore::catalogRevisionFlow(),
        ).mapResult(move |preferences| {
            manager
                .readProviderProfiles(preferences)
                .map_err(|error| PreferencesDataStoreError::Message(error.to_string()))
        }))
    }

    /// Reads all provider profiles in persisted order.
    pub fn getProviderProfiles(&self) -> Result<Vec<ProviderProfile>, ModelConfigError> {
        self.readProviderProfiles(self.modelConfigDataStore.data()?)
    }

    fn readProviderProfiles(&self, shared: Preferences) -> Result<Vec<ProviderProfile>, ModelConfigError> {
        let preferences = self.providerPreferences(shared)?;
        Self::readProviderList(&preferences)?
            .into_iter()
            .map(|id| self.hydrateLocalProviderModels(self.readProviderFromPreferences(&preferences, &id)?))
            .collect()
    }

    /// Reports the device-only ownership of a saved model provider, independently of enablement.
    pub(crate) fn providerIsDeviceScoped(&self, provider: &ProviderProfile) -> Result<bool, ModelConfigError> {
        if !ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId) {
            return Ok(false);
        }
        let profiles = self.toolPkgProfiles()?;
        let owner = profiles.owner(&provider.providerTypeId).ok_or_else(|| {
            ModelConfigError::DynamicProviderUnavailable(provider.providerTypeId.clone())
        })?;
        Ok(owner.scope == "device")
    }

    /// Reads one provider profile by id.
    pub fn getProviderProfile(
        &self,
        providerId: &str,
    ) -> Result<ProviderProfile, ModelConfigError> {
        let provider = self.loadProviderFromDataStore(providerId)?;
        self.hydrateLocalProviderModels(provider)
    }

    /// Reports capabilities only for an existing model, independently of request-time validation.
    pub(crate) fn configuredModelCapabilities(
        &self,
        providerId: &str,
        modelId: &str,
    ) -> Result<Option<ModelCapabilities>, ModelConfigError> {
        let preferences = self.providerPreferences(self.modelConfigDataStore.data()?)?;
        let Some(value) = preferences.get(&self.providerKey(providerId)) else {
            return Ok(None);
        };
        let provider = self.hydrateLocalProviderModels(serde_json::from_value(value.clone())?)?;
        let Some(model) = provider.models.iter().find(|model| model.id == modelId) else {
            return Ok(None);
        };
        Ok(Some(
            ModelSpecResolver::new(&provider)?.resolve(model).capabilities,
        ))
    }

    /// Builds summary rows for every configured provider model.
    pub fn getAllModelSummaries(&self) -> Result<Vec<ProviderModelSummary>, ModelConfigError> {
        let providers = self.getProviderProfiles()?;
        let mut summaries = Vec::new();
        for provider in providers {
            if provider.models.is_empty() {
                continue;
            }
            let resolver = ModelSpecResolver::new(&provider)?;
            for model in &provider.models {
                let resolved = resolver.resolve(model);
                summaries.push(ProviderModelSummary {
                    providerId: provider.id.clone(),
                    providerName: provider.name.clone(),
                    providerTypeId: provider.providerTypeId.clone(),
                    endpoint: provider.endpoint.clone(),
                    modelId: model.id.clone(),
                    capabilities: resolved.capabilities,
                    context: resolved.context,
                    pricing: resolved.pricing,
                    thinking: resolved.thinking.spec,
                    listedName: model.listed.as_ref().and_then(|listed| listed.name.clone()),
                });
            }
        }
        Ok(summaries)
    }

    /// Reads the built-in provider catalog used by onboarding.
    pub fn getProviderCatalogEntries(
        &self,
    ) -> Result<Vec<ProviderCatalogEntry>, ModelConfigError> {
        ModelCatalog::providers().map_err(ModelConfigError::ModelListFetch)
    }

    /// Validates the selected authentication method against the active package declaration.
    fn validateActiveToolPkgProvider(
        &self,
        providerTypeId: &str,
        authMethodId: Option<&str>,
    ) -> Result<RegisteredToolPkgAiProvider, ModelConfigError> {
        let entry = ToolPkgAiProviderRegistry::entry(&self.storage, providerTypeId).ok_or_else(|| {
            ModelConfigError::DynamicProviderUnavailable(providerTypeId.to_string())
        })?;
        let methods = &entry.definition.authMethods;
        if methods.is_empty()
            || !authMethodId.is_some_and(|method| {
                methods.iter().any(|candidate| candidate.id == method)
            })
        {
            return Err(ModelConfigError::InvalidProviderAuthMethod {
                providerTypeId: providerTypeId.to_string(),
                authMethodId: authMethodId.unwrap_or("").to_string(),
            });
        }
        Ok(entry)
    }

    /// Validates the compatibility enum and dynamic id without accepting a built-in OTHER
    /// adapter for a ToolPkg provider.
    fn validateDynamicProfile(&self, provider: &ProviderProfile) -> Result<(), ModelConfigError> {
        if !ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId) {
            return Ok(());
        }
        if provider.providerType != ApiProviderType::OTHER {
            return Err(ModelConfigError::InvalidProviderType(
                provider.providerTypeId.clone(),
            ));
        }
        self.validateActiveToolPkgProvider(&provider.providerTypeId, provider.authMethodId.as_deref())?;
        Ok(())
    }

    /// Creates a built-in provider profile through the legacy preferences route.
    pub fn createProvider(
        &self,
        name: String,
        providerTypeId: String,
        endpoint: String,
    ) -> Result<String, ModelConfigError> {
        if ApiProviderType::isToolPkgProviderTypeId(&providerTypeId) {
            return Err(ModelConfigError::InvalidProviderType(providerTypeId));
        }
        let providerType = ApiProviderType::fromProviderTypeId(&providerTypeId)
            .ok_or_else(|| ModelConfigError::InvalidProviderType(providerTypeId.clone()))?;
        let provider = ProviderProfile::new(String::new(), name, providerType, endpoint);
        self.createProviderProfile(provider).map(|provider| provider.id)
    }

    /// Saves a fully configured new provider in a single profile write; Core owns the new ID.
    pub fn createProviderProfile(&self, mut provider: ProviderProfile) -> Result<ProviderProfile, ModelConfigError> {
        self.normalizeProviderProfile(&mut provider)?;
        provider.id = self.createProviderId();
        provider.currentKeyIndex = 0;
        provider.models.clear();

        // A Local Gateway binding is a second durable store, so do not create it from inside
        // the preference transaction. Create it first and compensate if the profile commit
        // fails; this prevents a committed gateway profile from becoming runnable without its
        // node-scoped owner binding, while also avoiding side effects during a failed edit.
        let requiresGatewayBinding = provider.providerType == ApiProviderType::LOCAL_GATEWAY;
        if requiresGatewayBinding {
            crate::services::LocalGatewayService::createBinding(self.storage.clone(), &provider)
                .map_err(ModelConfigError::LocalGateway)?;
        }
        let persisted = self.editConfiguration(|preferences| {
            Self::assertProviderNameUniqueInPreferences(preferences, &provider.name, None)?;
            Self::writeProvider(preferences, &provider)?;
            Ok::<(), ModelConfigError>(())
        });
        if let Err(error) = persisted {
            if requiresGatewayBinding {
                let cleanup = operit_store::CoreNodeBindingStore::CoreNodeBindingStore::new(
                    self.storage.clone(),
                )
                .and_then(|store| store.delete(&provider.id));
                if let Err(cleanupError) = cleanup {
                    return Err(ModelConfigError::LocalGateway(format!(
                        "provider creation failed: {error}; gateway binding cleanup failed: {cleanupError}"
                    )));
                }
            }
            return Err(error);
        }
        Ok(provider)
    }

    /// Checks the selected definition and prevents non-API-key methods from storing API keys.
    fn normalizeProviderProfile(&self, provider: &mut ProviderProfile) -> Result<(), ModelConfigError> {
        if ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId) {
            let entry = self.validateActiveToolPkgProvider(
                &provider.providerTypeId,
                provider.authMethodId.as_deref(),
            )?;
            provider.providerTypeId = entry.providerTypeId;
            provider.providerType = ApiProviderType::OTHER;
            if entry.definition.authMethods.iter().any(|method| {
                Some(method.id.as_str()) == provider.authMethodId.as_deref() && method.kind != "api_key"
            }) {
                provider.apiKey.clear();
                provider.apiKeyPool.clear();
                provider.useMultipleApiKeys = false;
                provider.currentKeyIndex = 0;
            }
        } else {
            let providerType = ApiProviderType::fromProviderTypeId(&provider.providerTypeId)
                .ok_or_else(|| ModelConfigError::InvalidProviderType(provider.providerTypeId.clone()))?;
            if providerType != provider.providerType {
                return Err(ModelConfigError::InvalidProviderType(provider.providerTypeId.clone()));
            }
            provider.providerTypeId = providerType.name().to_string();
            provider.authMethodId = None;
            if providerType == ApiProviderType::OPENAI_CODEX {
                provider.endpoint = "https://chatgpt.com/backend-api/codex/responses".to_string();
            }
        }
        provider.keyRotationMode = "STICKY_FAILOVER".to_string();
        Ok(())
    }

    /// Replaces an existing provider profile after validation.
    pub fn updateProviderProfile(
        &self,
        mut provider: ProviderProfile,
    ) -> Result<ProviderProfile, ModelConfigError> {
        self.normalizeProviderProfile(&mut provider)?;
        self.editProviderProfiles(|preferences| {
            self.assertProviderExistsInPreferences(preferences, &provider.id)?;
            let current = self.readProviderFromPreferences(preferences, &provider.id)?;
            let clearToolPkgCredential = toolPkgAuthIdentityChanged(&current, &provider);
            // Credentials belong to the selected provider type/auth method. Never let an
            // editor switch carry a key from the previous dynamic registration into the new
            // one (or into a built-in provider).
            if clearToolPkgCredential
                || !current.providerTypeId.trim().eq_ignore_ascii_case(&provider.providerTypeId)
                || current.authMethodId != provider.authMethodId
            {
                if provider.apiKey == current.apiKey {
                    provider.apiKey.clear();
                }
                provider.apiKeyPool.retain(|entry| {
                    !current.apiKeyPool.iter().any(|saved| saved.key == entry.key)
                });
                if provider.apiKeyPool.is_empty() {
                    provider.useMultipleApiKeys = false;
                }
            }
            if provider.providerType == ApiProviderType::LOCAL_GATEWAY {
                operit_providers::chat::llmprovider::LocalGatewayTransport::protocol(&provider.endpoint)
                    .map_err(ModelConfigError::LocalGateway)?;
                if current.providerType != ApiProviderType::LOCAL_GATEWAY {
                    crate::services::LocalGatewayService::createBinding(self.storage.clone(), &provider)
                        .map_err(ModelConfigError::LocalGateway)?;
                }
            }
            provider.currentKeyIndex = usize::try_from(current.currentKeyIndex)
                .ok()
                .and_then(|index| current.apiKeyPool.get(index))
                .and_then(|selected| provider.apiKeyPool.iter().position(|entry| {
                    entry.id == selected.id && entry.key == selected.key
                }))
                .unwrap_or(0) as i32;
            for entry in &mut provider.apiKeyPool {
                if let Some(saved) = current.apiKeyPool.iter().find(|saved| saved.id == entry.id && saved.key == entry.key) {
                    entry.usageCount = saved.usageCount;
                    entry.lastUsed = saved.lastUsed;
                    entry.errorCount = saved.errorCount;
                    if entry.availabilityStatus != saved.availabilityStatus || (!saved.isEnabled && entry.isEnabled) {
                        self.keyPoolState.lock().expect("key health mutex poisoned").clear(&provider.id, &entry.key);
                    }
                } else {
                    self.keyPoolState.lock().expect("key health mutex poisoned").clear(&provider.id, &entry.key);
                }
            }
            Self::assertProviderNameUniqueInPreferences(
                preferences,
                &provider.name,
                Some(&provider.id),
            )?;
            Self::writeProvider(preferences, &provider)?;
            let staleIds = clearToolPkgCredential.then(|| provider.id.clone()).into_iter().collect();
            Ok(((), staleIds))
        })?;
        Ok(provider)
    }

    /// Orders profile identity changes and secret cleanup against the node's auth operations.
    fn editProviderProfiles<T>(
        &self,
        edit: impl FnOnce(&mut Preferences) -> Result<(T, Vec<String>), ModelConfigError>,
    ) -> Result<T, ModelConfigError> {
        ToolPkgProviderAuthService::editProviderProfiles(&self.storage, || self.editConfiguration(edit))
    }

    /// Reserves and persists one credential under the preference store's atomic edit lock.
    pub(crate) fn reserveProviderApiKey(&self, providerId: &str) -> Result<String, ModelConfigError> {
        self.editConfiguration(|preferences| {
            let mut provider = self.readProviderFromPreferences(preferences, providerId)?;
            let key = self.keyPoolState.lock().expect("key health mutex poisoned")
                .reserve(&mut provider, operit_host_api::TimeUtils::currentTimeMillis())
                .map_err(ModelConfigError::ApiKeyPool)?;
            Self::writeProvider(preferences, &provider)?;
            Ok(key)
        })
    }

    /// Records exact-key feedback without moving affinity back after a late concurrent success.
    pub(crate) fn reportProviderApiKey(&self, providerId: &str, key: &str, startedAt: i64, outcome: ApiKeyOutcome) -> Result<(), ModelConfigError> {
        self.editConfiguration(|preferences| {
            let mut provider = self.readProviderFromPreferences(preferences, providerId)?;
            self.keyPoolState.lock().expect("key health mutex poisoned").report(
                &mut provider, key, startedAt, outcome, operit_host_api::TimeUtils::currentTimeMillis(),
            );
            if outcome != ApiKeyOutcome::Success { Self::writeProvider(preferences, &provider)?; }
            Ok(())
        })
    }

    /// Clears node-local credential blocks and cooldowns after an explicit user action.
    pub fn clearProviderApiKeyFailures(&self, providerId: &str) -> Result<(), ModelConfigError> {
        let provider = self.getProviderProfile(providerId)?;
        let mut state = self.keyPoolState.lock().expect("key health mutex poisoned");
        for entry in &provider.apiKeyPool { state.clear(providerId, &entry.key); }
        Ok(())
    }

    /// Replaces the default provider profile and preserves its id.
    pub fn replaceDefaultProviderProfile(
        &self,
        mut provider: ProviderProfile,
    ) -> Result<ProviderProfile, ModelConfigError> {
        if provider.id != Self::DEFAULT_PROVIDER_ID {
            return Err(ModelConfigError::ProviderNotFound(provider.id));
        }
        if ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId) {
            self.normalizeProviderProfile(&mut provider)?;
        }
        self.editProviderProfiles(|preferences| {
            let clearToolPkgCredential = match self.readProviderFromPreferences(preferences, &provider.id) {
                Ok(current) => toolPkgAuthIdentityChanged(&current, &provider),
                Err(ModelConfigError::ProviderNotFound(_)) => false,
                Err(error) => return Err(error),
            };
            Self::writeProvider(preferences, &provider)?;
            let staleIds = clearToolPkgCredential.then(|| provider.id.clone()).into_iter().collect();
            Ok(((), staleIds))
        })?;
        Ok(provider)
    }

    /// Deletes one provider profile and removes it from provider order.
    pub fn deleteProvider(&self, providerId: &str) -> Result<(), ModelConfigError> {
        let providerKey = self.providerKey(providerId);
        self.editProviderProfiles(|preferences| {
            self.assertProviderExistsInPreferences(preferences, providerId)?;
            let provider = self.readProviderFromPreferences(preferences, providerId)?;
            preferences.remove(&providerKey);
            let staleIds = ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId)
                .then(|| providerId.to_string()).into_iter().collect();
            Ok(((), staleIds))
        })?;
        for (key, stored) in self
            .connectionTestDataStore
            .typedEntries::<StoredModelConnectionTest>()?
        {
            if stored.result.providerId == providerId {
                self.connectionTestDataStore.removeEntry(&key)?;
            }
        }
        Ok(())
    }

    /// Adds another account to a saved profile by joining its API key pool.
    pub fn addProviderAccount(
        &self,
        providerId: &str,
        apiKey: String,
    ) -> Result<ProviderProfile, ModelConfigError> {
        let apiKey = apiKey.trim().to_string();
        if apiKey.is_empty() {
            return Err(ModelConfigError::ApiKeyPool("API key is empty".to_string()));
        }
        self.editProviderProfiles(|preferences| {
            self.assertProviderExistsInPreferences(preferences, providerId)?;
            let mut provider = self.readProviderFromPreferences(preferences, providerId)?;
            if ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId) {
                // Interactive methods keep one node credential per profile; only key methods pool.
                let keyMethod = ToolPkgAiProviderRegistry::entry(&self.storage, &provider.providerTypeId)
                    .ok_or_else(|| ModelConfigError::DynamicProviderUnavailable(provider.providerTypeId.clone()))?
                    .definition
                    .authMethods
                    .iter()
                    .any(|method| method.kind == "api_key" && Some(&method.id) == provider.authMethodId.as_ref());
                if !keyMethod {
                    return Err(ModelConfigError::ProviderAccountPoolUnsupported(provider.name.clone()));
                }
            }
            if provider.apiKey.trim() == apiKey
                || provider.apiKeyPool.iter().any(|entry| entry.key.trim() == apiKey)
            {
                return Err(ModelConfigError::ApiKeyPool(
                    "API key is already in this provider".to_string(),
                ));
            }
            if !provider.useMultipleApiKeys {
                let primary = provider.apiKey.trim().to_string();
                provider.apiKeyPool.retain(|entry| entry.key.trim() != primary);
                if !primary.is_empty() {
                    provider.apiKeyPool.insert(
                        0,
                        operit_model::ApiKeyInfo::ApiKeyInfo::new(
                            uuid::Uuid::new_v4().to_string(),
                            primary,
                        ),
                    );
                }
                provider.useMultipleApiKeys = true;
                provider.currentKeyIndex = 0;
            }
            provider.apiKeyPool.push(operit_model::ApiKeyInfo::ApiKeyInfo::new(
                uuid::Uuid::new_v4().to_string(),
                apiKey,
            ));
            Self::writeProvider(preferences, &provider)?;
            Ok(((), Vec::new()))
        })?;
        self.getProviderProfile(providerId)
    }

    /// Creates a custom model profile under an existing provider from a user-entered model id.
    pub fn createProviderModel(
        &self,
        providerId: &str,
        modelId: String,
    ) -> Result<String, ModelConfigError> {
        let provider = self.getProviderProfile(providerId)?;
        let resolver = ModelSpecResolver::new(&provider)?;
        let builtinTools = resolver
            .catalogSpec(&modelId)
            .map(|spec| spec.builtinTools);
        self.updateProviderInternalResult(providerId, |mut provider| {
            Self::assertProviderModelDoesNotExist(&provider, &modelId)?;
            let mut model = ModelProfile::new(modelId.clone());
            model.custom = true;
            model.builtinToolsOverride = builtinTools.clone();
            resolver.initializeNewModel(&mut model);
            provider.models.push(model);
            Ok(provider)
        })?;
        Ok(modelId)
    }

    /// Lists the provider's live models first, then the other models the catalog lists for it.
    ///
    /// Each model is described using the active catalog without waiting for a models.dev
    /// download. The application refreshes the bundled or previously downloaded data in
    /// the background, so catalog connectivity never blocks model configuration.
    pub fn getAvailableProviderModels(
        &self,
        providerId: &str,
    ) -> impl std::future::Future<Output = Result<Vec<AvailableProviderModel>, ModelConfigError>> + 'static {
        let manager = self.clone();
        let providerId = providerId.to_string();
        async move {
            let provider = manager.getProviderProfile(&providerId)?;
            if ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId) {
                return Err(ModelConfigError::DynamicProviderUnavailable(
                    provider.providerTypeId,
                ));
            }
            if provider.providerType == ApiProviderType::LOCAL_GATEWAY {
                return operit_providers::chat::llmprovider::LocalGatewayTransport::call(
                    "listLocalGatewayModels", serde_json::json!({"bindingKey": provider.id}),
                ).await.map_err(ModelConfigError::ModelListFetch);
            }
            manager.availableProviderModelsLocal(&providerId)
        }
    }

    /// Discovers models through an active ToolPkg provider's runtime service. Built-in
    /// providers deliberately return through the existing HTTP/local entry point so their
    /// behavior and credential rotation remain unchanged.
    pub(crate) async fn getAvailableProviderModelsWithRuntime(
        &self,
        providerId: &str,
        providerRuntimeContext: ProviderRuntimeContext,
    ) -> Result<Vec<AvailableProviderModel>, ModelConfigError> {
        let provider = self.getProviderProfile(providerId)?;
        if !ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId) {
            return self.getAvailableProviderModels(providerId).await;
        }
        self.validateDynamicProfile(&provider)?;
        let resolver = ModelSpecResolver::new(&provider)?;
        let discoveryModel = ModelProfile::new(String::new());
        let config = self.resolveFromProfiles(&provider, &discoveryModel)?;
        let mut service = MultiServiceManager::new(providerRuntimeContext)
            .createServiceForConfig(config)
            .map_err(|error| ModelConfigError::ModelListFetch(error.to_string()))?;
        let remoteModels = service
            .get_models_list()
            .await
            .map_err(|error| ModelConfigError::ModelListFetch(error.to_string()))?;
        service.release();
        let mut seenModelIds = HashSet::new();
        let mut models = Vec::new();
        for remoteModel in remoteModels {
            let modelId = remoteModel.id.trim();
            if modelId.is_empty() || !seenModelIds.insert(modelId.to_ascii_lowercase()) {
                continue;
            }
            models.push(resolver.available(
                modelId.to_string(),
                AvailableProviderModelSource::Remote,
                ModelSpecResolver::listedSpec(&AvailableProviderModel {
                    modelId: modelId.to_string(),
                    source: AvailableProviderModelSource::Remote,
                    catalogModelId: None,
                    pricing: remoteModel.listed.pricing.clone(),
                    context: remoteModel.listed.context.clone(),
                    capabilities: remoteModel.listed.capabilities.clone(),
                    builtinTools: Vec::new(),
                    request: remoteModel.listed.supportsStructuredTools.map(|supportsStructuredTools| ModelRequestSpec {
                        supportsStructuredTools,
                        enableClaude1hPromptCache: false,
                    }),
                    listed: Some(remoteModel.listed.clone()),
                }),
            ));
        }
        Ok(models)
    }

    /// Fetches model inventory only after the gateway route has selected its owner.
    pub(crate) fn availableProviderModelsLocal(&self, providerId: &str)
        -> Result<Vec<AvailableProviderModel>, ModelConfigError> {
        let provider = self.getProviderProfile(providerId)?;
        if ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId) {
            return Err(ModelConfigError::DynamicProviderUnavailable(
                provider.providerTypeId,
            ));
        }
        let resolver = ModelSpecResolver::new(&provider)?;
        if provider.providerType == ApiProviderType::LOCAL_MODEL {
            return Ok(provider
                .models
                .iter()
                .map(|model| resolver.configured(model, AvailableProviderModelSource::Local))
                .collect());
        }
        let mut models: Vec<AvailableProviderModel> = Vec::new();
        let mut seenModelIds = HashSet::new();
        if provider.providerType != ApiProviderType::OPENAI_CODEX {
            let providerCatalog = ModelCatalog::provider(&provider.providerTypeId)
                .map_err(ModelConfigError::ModelListFetch)?;
            let getter = {
                let reserveManager = self.clone();
                let reportManager = self.clone();
                let reserveId = providerId.to_string();
                let reportId = reserveId.clone();
                operit_providers::chat::llmprovider::ApiKeyProvider::KeyGetter::from_callbacks(
                    Arc::new(move || reserveManager.reserveProviderApiKey(&reserveId).map_err(|error| error.to_string())),
                    Arc::new(move |key, started, outcome| reportManager.reportProviderApiKey(&reportId, key, started, outcome).map_err(|error| error.to_string())),
                )
            };
            let mut discoveryProvider = provider.clone();
            if provider.providerType == ApiProviderType::LOCAL_GATEWAY {
                discoveryProvider.providerType = operit_providers::chat::llmprovider::LocalGatewayTransport::protocol(&provider.endpoint)
                    .map_err(ModelConfigError::ModelListFetch)?;
            }
            let remoteModels = ModelListFetcher::fetch(&discoveryProvider, &providerCatalog, getter)
                .map_err(ModelConfigError::ModelListFetch)?;
            for remoteModel in remoteModels {
                if seenModelIds.insert(remoteModel.modelId.to_ascii_lowercase()) {
                    let listed = ModelSpecResolver::listedSpec(&remoteModel);
                    models.push(resolver.available(
                        remoteModel.modelId,
                        AvailableProviderModelSource::Remote,
                        listed,
                    ));
                }
            }
        }
        // The Codex plan serves no model list; its fixed list is what it serves.
        let catalogSource = if provider.providerType == ApiProviderType::OPENAI_CODEX {
            AvailableProviderModelSource::Remote
        } else {
            AvailableProviderModelSource::Catalog
        };
        for modelId in resolver.catalogModelIds() {
            if seenModelIds.insert(modelId.to_ascii_lowercase()) {
                models.push(resolver.available(modelId, catalogSource.clone(), None));
            }
        }
        Ok(models)
    }

    /// Syncs a provider's configured models against its live listing, replacing stale fetched
    /// models while keeping user-added custom models and existing per-model settings.
    pub fn syncProviderModels(
        &self,
        providerId: &str,
    ) -> Result<ProviderModelSyncResult, ModelConfigError> {
        let provider = self.getProviderProfile(providerId)?;
        if ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId) {
            return Err(ModelConfigError::DynamicProviderUnavailable(
                provider.providerTypeId,
            ));
        }
        if provider.providerType == ApiProviderType::LOCAL_MODEL {
            return Err(ModelConfigError::ModelListFetch(
                "local model provider uses installed local models".to_string(),
            ));
        }
        let resolver = ModelSpecResolver::new(&provider)?;
        let liveModels = self.fetchRemoteProviderModels(&provider, &resolver, true)?;
        self.syncProviderModelsWithFetched(providerId, liveModels)
    }

    /// Discovers and syncs a provider through its active ToolPkg runtime service. Built-in
    /// providers reuse the original synchronous HTTP/local implementation.
    pub(crate) async fn syncProviderModelsWithRuntime(
        &self,
        providerId: &str,
        providerRuntimeContext: ProviderRuntimeContext,
    ) -> Result<ProviderModelSyncResult, ModelConfigError> {
        let provider = self.getProviderProfile(providerId)?;
        if !ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId) {
            return self.syncProviderModels(providerId);
        }
        let liveModels = self
            .getAvailableProviderModelsWithRuntime(providerId, providerRuntimeContext)
            .await?;
        self.syncProviderModelsWithFetched(providerId, liveModels)
    }

    /// Fetches the provider's live model listing (or fixed list for Codex).
    fn fetchRemoteProviderModels(
        &self,
        provider: &ProviderProfile,
        resolver: &ModelSpecResolver,
        requireListOperation: bool,
    ) -> Result<Vec<AvailableProviderModel>, ModelConfigError> {
        // The Codex plan serves no model list; its fixed list is what it serves.
        if provider.providerType == ApiProviderType::OPENAI_CODEX {
            return Ok(resolver
                .catalogModelIds()
                .into_iter()
                .map(|modelId| {
                    resolver.available(modelId, AvailableProviderModelSource::Remote, None)
                })
                .collect());
        }
        let providerCatalog = ModelCatalog::provider(&provider.providerTypeId)
            .map_err(ModelConfigError::ModelListFetch)?;
        if requireListOperation
            && !providerCatalog
                .operations
                .iter()
                .any(|operation| operation.operationType == "list_models")
        {
            return Err(ModelConfigError::ModelListFetch(format!(
                "{} does not support fetching a model list",
                provider.providerTypeId
            )));
        }
        let reserveManager = self.clone();
        let reportManager = self.clone();
        let reserveId = provider.id.clone();
        let reportId = reserveId.clone();
        let getter = operit_providers::chat::llmprovider::ApiKeyProvider::KeyGetter::from_callbacks(
            Arc::new(move || {
                reserveManager
                    .reserveProviderApiKey(&reserveId)
                    .map_err(|error| error.to_string())
            }),
            Arc::new(move |key, started, outcome| {
                reportManager
                    .reportProviderApiKey(&reportId, key, started, outcome)
                    .map_err(|error| error.to_string())
            }),
        );
        let remoteModels = ModelListFetcher::fetch(provider, &providerCatalog, getter)
            .map_err(ModelConfigError::ModelListFetch)?;
        let mut seenModelIds = HashSet::new();
        let mut models = Vec::new();
        for remoteModel in remoteModels {
            if seenModelIds.insert(remoteModel.modelId.to_ascii_lowercase()) {
                let listed = ModelSpecResolver::listedSpec(&remoteModel);
                models.push(resolver.available(
                    remoteModel.modelId,
                    AvailableProviderModelSource::Remote,
                    listed,
                ));
            }
        }
        Ok(models)
    }

    pub(crate) fn syncProviderModelsWithFetched(
        &self,
        providerId: &str,
        liveModels: Vec<AvailableProviderModel>,
    ) -> Result<ProviderModelSyncResult, ModelConfigError> {
        let provider = self.getProviderProfile(providerId)?;
        let resolver = ModelSpecResolver::new(&provider)?;
        let mut addedCount = 0i32;
        let mut keptCustomCount = 0i32;
        let mut removedModelIds = Vec::new();

        let updatedProvider = self.updateProviderInternalResult(providerId, |mut provider| {
            addedCount = 0;
            keptCustomCount = 0;
            removedModelIds.clear();

            let mut liveById = HashMap::with_capacity(liveModels.len());
            for model in &liveModels {
                liveById.entry(model.modelId.clone()).or_insert(model);
            }

            let mut existingById = HashMap::with_capacity(provider.models.len());
            let mut customModels = Vec::new();
            for existing in provider.models {
                if existing.custom {
                    customModels.push(existing);
                } else {
                    if !liveById.contains_key(&existing.id) {
                        removedModelIds.push(existing.id.clone());
                    }
                    existingById.insert(existing.id.clone(), existing);
                }
            }

            let mut nextModels = Vec::with_capacity(customModels.len() + liveModels.len());
            let mut seenIds = HashSet::with_capacity(customModels.len() + liveModels.len());

            for mut customModel in customModels {
                if let Some(live) = liveById.get(&customModel.id) {
                    customModel.listed = live.listed.clone();
                }
                if seenIds.insert(customModel.id.clone()) {
                    keptCustomCount += 1;
                    nextModels.push(customModel);
                }
            }

            for live in &liveModels {
                if !seenIds.insert(live.modelId.clone()) {
                    continue;
                }
                if let Some(mut existing) = existingById.remove(&live.modelId) {
                    existing.listed = live.listed.clone();
                    nextModels.push(existing);
                } else {
                    let mut profile = ModelProfile::new(live.modelId.clone());
                    profile.listed = live.listed.clone();
                    profile.builtinToolsOverride = Some(live.builtinTools.clone());
                    resolver.initializeNewModel(&mut profile);
                    addedCount += 1;
                    nextModels.push(profile);
                }
            }

            provider.models = nextModels;
            Ok(provider)
        })?;

        for removedId in &removedModelIds {
            self.connectionTestDataStore
                .removeEntry(&Self::connectionTestKey(providerId, removedId))?;
        }

        let remainingModelIds: Vec<String> = updatedProvider
            .models
            .iter()
            .map(|model| model.id.clone())
            .collect();
        let bindingAdjustments: Vec<ModelBindingAdjustment> = if removedModelIds.is_empty() {
            Vec::new()
        } else {
            let preferredChatModelId = updatedProvider
                .models
                .iter()
                .find(|model| !model.id.to_ascii_lowercase().contains("autoglm"))
                .or_else(|| updatedProvider.models.first())
                .map(|model| model.id.as_str());
            let generalReplacementId = updatedProvider.models.first().map(|model| model.id.as_str());
            FunctionalConfigManager::forModelConfig(self.clone())
                .reconcileRemovedProviderModels(
                    providerId,
                    &remainingModelIds,
                    preferredChatModelId,
                    generalReplacementId,
                )
                .map_err(|error| ModelConfigError::FunctionalConfig(error.to_string()))?
        };

        Ok(ProviderModelSyncResult {
            addedCount,
            removedCount: removedModelIds.len() as i32,
            keptCustomCount,
            totalCount: remainingModelIds.len() as i32,
            bindingAdjustments,
        })
    }

    /// Adds a model chosen from `getAvailableProviderModels`, keeping what the provider's
    /// model list said of it. Its settings follow the model catalog until the user sets them.
    pub fn addProviderModelFromAvailable(
        &self,
        providerId: &str,
        model: AvailableProviderModel,
    ) -> Result<String, ModelConfigError> {
        let modelId = model.modelId.clone();
        let provider = self.getProviderProfile(providerId)?;
        let resolver = ModelSpecResolver::new(&provider)?;
        self.updateProviderInternalResult(providerId, |mut provider| {
            Self::assertProviderModelDoesNotExist(&provider, &modelId)?;
            let mut profile = ModelProfile::new(modelId.clone());
            profile.listed = model.listed.clone();
            profile.builtinToolsOverride = Some(model.builtinTools.clone());
            resolver.initializeNewModel(&mut profile);
            provider.models.push(profile);
            Ok(provider)
        })?;
        Ok(modelId)
    }

    /// Replaces a model profile under an existing provider.
    pub fn updateModelProfile(
        &self,
        providerId: &str,
        model: ModelProfile,
    ) -> Result<ModelProfile, ModelConfigError> {
        self.updateProviderInternal(providerId, |mut provider| {
            for current in &mut provider.models {
                if current.id == model.id {
                    *current = model.clone();
                }
            }
            provider
        })?;
        Ok(model)
    }

    /// Deletes one model profile from a provider.
    pub fn deleteModel(&self, providerId: &str, modelId: &str) -> Result<(), ModelConfigError> {
        self.updateProviderInternal(providerId, |mut provider| {
            provider.models.retain(|model| model.id != modelId);
            provider
        })?;
        self.connectionTestDataStore
            .removeEntry(&Self::connectionTestKey(providerId, modelId))?;
        Ok(())
    }

    /// Reads one model profile from a provider.
    pub fn getModelProfile(
        &self,
        providerId: &str,
        modelId: &str,
    ) -> Result<ModelProfile, ModelConfigError> {
        let (_, model) = self.findModel(providerId, modelId)?;
        Ok(model)
    }

    /// Resolves provider and model profile data into a runtime model config.
    pub fn getResolvedModelConfig(
        &self,
        providerId: &str,
        modelId: &str,
    ) -> Result<ResolvedModelConfig, ModelConfigError> {
        let (provider, model) = self.findModel(providerId, modelId)?;
        self.resolveFromProfiles(&provider, &model)
    }

    /// Reads model parameters for one provider/model pair.
    pub fn getModelParametersForModel(
        &self,
        providerId: &str,
        modelId: &str,
    ) -> Result<Vec<ModelParameter<serde_json::Value>>, ModelConfigError> {
        let (_, model) = self.findModel(providerId, modelId)?;
        Ok(model.parameters)
    }

    /// Updates model parameters for one provider/model pair.
    pub fn updateParametersForModel(
        &self,
        providerId: &str,
        modelId: &str,
        parameters: Vec<ModelParameter<serde_json::Value>>,
    ) -> Result<(), ModelConfigError> {
        let mut model = self.getModelProfile(providerId, modelId)?;
        model.parameters = parameters;
        self.updateModelProfile(providerId, model)?;
        Ok(())
    }

    /// Updates model capabilities for one provider/model pair. A value equal to what the
    /// model inherits is not kept, so that capability keeps following the model catalog.
    pub fn updateCapabilitiesForModel(
        &self,
        providerId: &str,
        modelId: &str,
        capabilities: ModelCapabilities,
    ) -> Result<ModelProfile, ModelConfigError> {
        let (provider, mut model) = self.findModel(providerId, modelId)?;
        let inherited = ModelSpecResolver::new(&provider)?.inherited(&model);
        model.capabilitiesOverride = ModelSpecResolver::capabilityOverrides(&inherited, &capabilities);
        self.updateModelProfile(providerId, model)
    }

    /// Updates the context window for one provider/model pair. The inherited window is not
    /// kept, so the window keeps following the model catalog.
    pub fn updateContextForModel(
        &self,
        providerId: &str,
        modelId: &str,
        context: ModelContextSpec,
    ) -> Result<ModelProfile, ModelConfigError> {
        let (provider, mut model) = self.findModel(providerId, modelId)?;
        let inherited = ModelSpecResolver::new(&provider)?.inherited(&model);
        model.contextOverride = ModelSpecResolver::contextOverride(&inherited, ModelContextSpec {
            maxContextTokens: ModelContextSpec::normalize_tokens(f64::from(context.maxContextTokens)),
        });
        self.updateModelProfile(providerId, model)
    }

    /// Updates built-in tool settings for one provider/model pair.
    pub fn updateBuiltinToolsForModel(
        &self,
        providerId: &str,
        modelId: &str,
        builtinTools: Vec<operit_model::ModelConfigData::ModelBuiltinTool>,
    ) -> Result<ModelProfile, ModelConfigError> {
        let mut model = self.getModelProfile(providerId, modelId)?;
        model.builtinToolsOverride = Some(builtinTools);
        self.updateModelProfile(providerId, model)
    }

    /// Updates request settings for one provider/model pair, keeping the values that differ
    /// from what the model inherits.
    pub fn updateRequestForModel(
        &self,
        providerId: &str,
        modelId: &str,
        request: ModelRequestSpec,
    ) -> Result<ModelProfile, ModelConfigError> {
        let (provider, mut model) = self.findModel(providerId, modelId)?;
        let inherited = ModelSpecResolver::new(&provider)?.inherited(&model);
        model.requestOverride = ModelSpecResolver::requestOverrides(&inherited, &request);
        self.updateModelProfile(providerId, model)
    }

    /// Drops the pricing, context, capability, tool-format and thinking-control values the user
    /// set for one model, so it takes the catalog's again.
    pub fn clearModelSpecOverrides(
        &self,
        providerId: &str,
        modelId: &str,
    ) -> Result<ModelProfile, ModelConfigError> {
        let mut model = self.getModelProfile(providerId, modelId)?;
        Self::clearSpecOverrides(&mut model);
        self.updateModelProfile(providerId, model)
    }

    /// Reports when this device last downloaded the model catalog and whether the last
    /// download failed.
    pub fn getModelCatalogStatus(&self) -> Result<ModelCatalogStatus, ModelConfigError> {
        Ok(ModelCatalogService::catalogStatus())
    }

    /// Downloads the model catalog now and reports the result.
    pub fn refreshModelCatalog(&self) -> Result<ModelCatalogStatus, ModelConfigError> {
        Ok(ModelCatalogService::refreshCatalog())
    }

    /// Updates summary settings for one provider/model pair.
    pub fn updateSummaryForModel(
        &self,
        providerId: &str,
        modelId: &str,
        summary: ModelSummarySettings,
    ) -> Result<ModelProfile, ModelConfigError> {
        let mut model = self.getModelProfile(providerId, modelId)?;
        model.summary = summary;
        self.updateModelProfile(providerId, model)
    }

    /// Describes the thinking levels one model offers and the level its requests use.
    pub fn getThinkingSettingsForModel(
        &self,
        providerId: &str,
        modelId: &str,
    ) -> Result<ModelThinkingSettings, ModelConfigError> {
        let (provider, model) = self.findModel(providerId, modelId)?;
        let thinking = Self::resolvedThinking(&provider, &model)?;
        Ok(Self::thinkingSettings(
            &provider,
            &model,
            thinking,
            self.recentThinkingLevel()?,
        ))
    }

    /// Sets the thinking level of one model. Models the user never set one on carry the level
    /// set last over to the nearest level they offer.
    pub fn setThinkingLevelForModel(
        &self,
        providerId: &str,
        modelId: &str,
        level: ThinkingLevel,
    ) -> Result<ModelThinkingSettings, ModelConfigError> {
        // Resolve catalog readiness before entering the preferences transaction.
        let provider = self.getProviderProfile(providerId)?;
        let resolver = ModelSpecResolver::new(&provider)?;
        self.editConfiguration(|preferences| {
            let provider = self.readProviderFromPreferences(preferences, providerId)?;
            let mut provider = self.hydrateLocalProviderModels(provider)?;
            let index = provider
                .models
                .iter()
                .position(|model| model.id == modelId)
                .ok_or_else(|| {
                    ModelConfigError::ModelNotFound(format!("{providerId}:{modelId}"))
                })?;
            let model = &provider.models[index];
            let thinking = resolver.resolve(model).thinking;
            let offered = Self::thinkingLevels(&provider, model, &thinking.spec);
            if !offered.iter().any(|option| option.level == level) {
                return Err(ModelConfigError::InvalidThinkingLevel(format!(
                    "{providerId}:{modelId} does not take `{}`",
                    level.name()
                )));
            }
            provider.models[index].thinkingLevel = Some(level);
            Self::writeProvider(preferences, &provider)?;
            preferences.set(
                &Self::RECENT_THINKING_LEVEL_KEY(),
                serde_json::to_value(level)?,
            );
            Ok::<(), ModelConfigError>(())
        })?;
        self.getThinkingSettingsForModel(providerId, modelId)
    }

    /// Describes one model's thinking controls in place of what the catalog says, or with
    /// `None` lets the catalog describe them again.
    pub fn setThinkingOverrideForModel(
        &self,
        providerId: &str,
        modelId: &str,
        spec: Option<ModelThinkingSpec>,
    ) -> Result<ModelThinkingSettings, ModelConfigError> {
        let mut model = self.getModelProfile(providerId, modelId)?;
        model.thinkingOverride = spec;
        self.updateModelProfile(providerId, model)?;
        self.getThinkingSettingsForModel(providerId, modelId)
    }

    /// Reads completed checks whose connection settings still match this node's configuration.
    pub fn getModelConnectionTestResults(
        &self,
        providerId: &str,
    ) -> Result<Vec<ModelConnectionTestResult>, ModelConfigError> {
        let provider = self.getProviderProfile(providerId)?;
        let stream = self.connectionTestStreamOutput()?;
        let mut results = Vec::new();
        for (_, stored) in self
            .connectionTestDataStore
            .typedEntries::<StoredModelConnectionTest>()?
        {
            if stored.result.providerId != providerId {
                continue;
            }
            let Some(model) = provider
                .models
                .iter()
                .find(|model| model.id == stored.result.modelId)
            else {
                continue;
            };
            if stored.fingerprint == self.connectionTestFingerprint(&provider, model, stream)? {
                results.push(stored.result);
            }
        }
        Ok(results)
    }

    fn connectionTestKey(providerId: &str, modelId: &str) -> String {
        let identity = format!("{}:{providerId}{modelId}", providerId.len());
        format!("{:x}", Sha256::digest(identity.as_bytes()))
    }

    /// Hash response mode and credentials without copying secrets into the diagnostic record. Key usage
    /// counters and rotation position are deliberately excluded from configuration identity.
    fn connectionTestFingerprint(
        &self,
        provider: &ProviderProfile,
        model: &ModelProfile,
        stream: bool,
    ) -> Result<String, ModelConfigError> {
        let keys = provider
            .apiKeyPool
            .iter()
            .map(|key| (&key.key, key.isEnabled))
            .collect::<Vec<_>>();
        let toolPkgRuntime = if ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId) {
            ToolPkgAiProviderRegistry::entry(&self.storage, &provider.providerTypeId)
                .map(|entry| {
                    serde_json::json!({
                        "package": entry.containerPackageName,
                        "version": entry.version,
                        "listModels": [entry.definition.listModelsHandler.function, entry.definition.listModelsHandler.functionSource],
                        "sendMessage": [entry.definition.sendMessageHandler.function, entry.definition.sendMessageHandler.functionSource],
                        "testConnection": [entry.definition.testConnectionHandler.function, entry.definition.testConnectionHandler.functionSource],
                        "calculateInputTokens": [entry.definition.calculateInputTokensHandler.function, entry.definition.calculateInputTokensHandler.functionSource],
                    })
                })
                .unwrap_or_else(|| serde_json::json!("inactive"))
        } else {
            serde_json::Value::Null
        };
        let connection = serde_json::json!({
            "providerTypeId": provider.providerTypeId,
            "providerType": provider.providerType,
            "authMethodId": provider.authMethodId,
            "toolPkgRuntime": toolPkgRuntime,
            "endpoint": provider.endpoint,
            "apiKey": provider.apiKey,
            "useMultipleApiKeys": provider.useMultipleApiKeys,
            "apiKeyPool": keys,
            "keyRotationMode": provider.keyRotationMode,
            "customHeaders": provider.customHeaders,
            "requestLimitPerMinute": provider.requestLimitPerMinute,
            "maxConcurrentRequests": provider.maxConcurrentRequests,
            "modelId": model.id,
            "request": model.requestOverride,
            "parameters": model.parameters,
            "localRuntime": model.localRuntime,
            "stream": stream,
        });
        Ok(format!("{:x}", Sha256::digest(serde_json::to_vec(&connection)?)))
    }

    fn saveConnectionTestResult(
        &self,
        provider: &ProviderProfile,
        model: &ModelProfile,
        stream: bool,
        outcome: &Result<ModelConnectionTestReport, String>,
    ) -> Result<(), ModelConfigError> {
        let stored = StoredModelConnectionTest {
            fingerprint: self.connectionTestFingerprint(provider, model, stream)?,
            result: ModelConnectionTestResult {
                providerId: provider.id.clone(),
                modelId: model.id.clone(),
                report: outcome.as_ref().ok().cloned(),
                error: outcome.as_ref().err().cloned(),
            },
        };
        self.connectionTestDataStore.setTypedEntry(
            &Self::connectionTestKey(&provider.id, &model.id),
            &stored,
        )?;
        Ok(())
    }

    /// Reads the same persisted streaming preference used by chat generation.
    fn connectionTestStreamOutput(&self) -> Result<bool, ModelConfigError> {
        Ok(!ApiPreferences::withStorage(self.storage.clone()).disableStreamOutputFlow().first()?)
    }

    /// Tests the selected output mode and commits the outcome before returning to any client.
    pub async fn testModelConnection(
        &self,
        providerId: &str,
        modelId: &str,
        providerRuntimeContext: ProviderRuntimeContext,
    ) -> Result<ModelConnectionTestReport, ModelConfigError> {
        let (provider, model) = self.findModel(providerId, modelId)?;
        self.validateDynamicProfile(&provider)?;
        let stream = self.connectionTestStreamOutput()?;
        let outcome = ModelConfigConnectionTester::run(
            providerId,
            modelId,
            providerRuntimeContext,
            stream,
        )
        .await;
        self.saveConnectionTestResult(&provider, &model, stream, &outcome)?;
        outcome.map_err(ModelConfigError::ConnectionTest)
    }

    /// Tests one draft pool entry against the first configured model without saving the draft.
    pub async fn testProviderApiKey(
        &self,
        provider: ProviderProfile,
        keyId: &str,
        providerRuntimeContext: ProviderRuntimeContext,
    ) -> Result<operit_model::ApiKeyInfo::ApiKeyInfo, ModelConfigError> {
        self.validateDynamicProfile(&provider)?;
        let entry = provider.apiKeyPool.iter().find(|entry| entry.id == keyId)
            .ok_or_else(|| ModelConfigError::ApiKeyPool("API key entry not found".to_string()))?.clone();
        if entry.key.trim().is_empty() { return Err(ModelConfigError::ApiKeyPool("API key is empty".to_string())); }
        let model = provider.models.first().ok_or_else(|| ModelConfigError::ApiKeyPool("Configure a model before testing API keys".to_string()))?;
        let config = self.resolveFromProfiles(&provider, model)?;
        Ok(operit_providers::chat::llmprovider::ApiKeyPoolAvailabilityTester::test_pool_entry(entry, config, providerRuntimeContext).await)
    }

    /// Exports all provider profiles as formatted JSON.
    pub fn exportAllProviders(&self) -> Result<String, String> {
        serde_json::to_string_pretty(
            &self
                .getProviderProfiles()
                .map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())
    }

    /// Applies the same explicit retired-type migration to stored profiles and backups.
    fn normalizeRemovedProviderTypes(record: &mut serde_json::Value) {
        for field in ["providerTypeId", "providerType"] {
            if record.get(field).and_then(serde_json::Value::as_str).is_some_and(|value|
                Self::REMOVED_PROVIDER_TYPE_IDS.iter().any(|removed| value.trim().eq_ignore_ascii_case(removed)))
            {
                record[field] = serde_json::json!(ApiProviderType::OTHER.name());
            }
        }
    }

    /// Imports provider profiles, assigning numeric name suffixes to resolve display-name collisions.
    pub fn importAllProvidersFromBackupContent(
        &self,
        jsonContent: &str,
    ) -> Result<ModelConfigImportResult, String> {
        if jsonContent.trim().is_empty() {
            return Err("模型配置备份内容不能为空".to_string());
        }
        let records = serde_json::from_str::<Vec<serde_json::Value>>(jsonContent)
            .map_err(|error| format!("模型配置备份 JSON 格式错误：{error}"))?;
        let mut providers = records.into_iter().enumerate().map(|(index, mut record)| {
            Self::normalizeRemovedProviderTypes(&mut record);
            serde_json::from_value::<ProviderProfile>(record)
                .map_err(|error| format!("模型配置备份第 {} 项无法解析：{error}", index + 1))
        }).collect::<Result<Vec<_>, _>>()?;
        if providers.is_empty() {
            return Err("模型配置备份不包含任何配置".to_string());
        }

        let mut importedProviderIds = HashSet::new();
        let mut importedProviderNames = HashSet::new();
        for provider in &mut providers {
            let providerId = provider.id.trim();
            if providerId.is_empty() {
                return Err("模型配置备份包含缺少 ID 的配置".to_string());
            }
            if !importedProviderIds.insert(providerId.to_string()) {
                return Err(format!("模型配置备份包含重复 ID：{providerId}"));
            }

            let providerName = provider.name.trim();
            if providerName.is_empty() {
                return Err(format!("模型配置备份中的配置「{providerId}」缺少名称"));
            }
            importedProviderNames.insert(providerName.to_string());

            if ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId) {
                if provider.providerType != ApiProviderType::OTHER {
                    return Err(format!(
                        "模型配置备份中的配置「{providerName}」动态类型必须使用 OTHER 兼容编码"
                    ));
                }
                // An imported profile still belongs to a concrete installation on this node.
                let profiles = self.toolPkgProfiles().map_err(|error| error.to_string())?;
                if profiles.owner(&provider.providerTypeId).is_none() {
                    return Err(format!("模型配置「{providerName}」需要先安装供应商插件：{}", provider.providerTypeId));
                }
                if let Some(entry) = ToolPkgAiProviderRegistry::entry(&self.storage, &provider.providerTypeId) {
                    provider.providerTypeId = entry.providerTypeId;
                }
            } else if provider.providerTypeId != provider.providerType.name() {
                return Err(format!(
                    "模型配置备份中的配置「{providerName}」类型不一致：{} 与 {}",
                    provider.providerTypeId,
                    provider.providerType.name(),
                ));
            }

            let mut modelIds = HashSet::new();
            for model in &provider.models {
                let modelId = model.id.trim();
                if modelId.is_empty() {
                    return Err(format!(
                        "模型配置备份中的配置「{providerName}」包含缺少 ID 的模型"
                    ));
                }
                if !modelIds.insert(modelId) {
                    return Err(format!(
                        "模型配置备份中的配置「{providerName}」包含重复模型 ID：{modelId}"
                    ));
                }
            }
        }

        self.editProviderProfiles(|preferences| {
            let providerIds = Self::readProviderList(preferences)?;
            let currentProviderIds = providerIds.iter().cloned().collect::<HashSet<_>>();
            let mut occupiedNames = HashSet::new();
            for currentProviderId in &providerIds {
                if importedProviderIds.contains(currentProviderId.as_str()) {
                    continue;
                }
                let currentProvider = self.readProviderFromPreferences(preferences, currentProviderId)?;
                occupiedNames.insert(currentProvider.name.trim().to_string());
            }

            let mut staleAuthProviderIds = Vec::new();
            let mut newCount = 0;
            let mut updatedCount = 0;
            for provider in &providers {
                let mut provider = provider.clone();
                let originalName = provider.name.trim().to_string();
                if !occupiedNames.insert(originalName.clone()) {
                    for suffix in 1u64.. {
                        let candidate = format!("{originalName}{suffix}");
                        if !importedProviderNames.contains(&candidate)
                            && occupiedNames.insert(candidate.clone())
                        {
                            provider.name = candidate;
                            break;
                        }
                    }
                }
                if currentProviderIds.contains(&provider.id) {
                    let current = self.readProviderFromPreferences(preferences, &provider.id)?;
                    if toolPkgAuthIdentityChanged(&current, &provider) {
                        staleAuthProviderIds.push(provider.id.clone());
                    }
                    updatedCount += 1;
                } else {
                    if ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId) {
                        staleAuthProviderIds.push(provider.id.clone());
                    }
                    newCount += 1;
                }
                Self::writeProvider(preferences, &provider)?;
            }

            Ok((ModelConfigImportResult {
                new: newCount,
                updated: updatedCount,
                skipped: 0,
                total: newCount + updatedCount,
            }, staleAuthProviderIds))
        }).map_err(|error| match error {
            ModelConfigError::ToolPkgProviderAuth(error) => {
                format!("模型配置备份恢复成功，但本地授权凭据清理失败：{error}")
            }
            error => format!("模型配置备份恢复失败：{error}"),
        })
    }

    /// Resolves a model profile against its owning provider profile and the model catalog.
    fn resolveFromProfiles(
        &self,
        provider: &ProviderProfile,
        model: &ModelProfile,
    ) -> Result<ResolvedModelConfig, ModelConfigError> {
        // A saved installation can be disabled; only an active declaration is executable.
        self.validateDynamicProfile(provider)?;
        let resolved = ModelSpecResolver::new(provider)?.resolve(model);
        let pricing = resolved.pricing;
        let context = resolved.context;
        let capabilities = resolved.capabilities;
        let builtinTools = model.builtinToolsOverride.clone().unwrap_or_default();
        let request = resolved.request;
        let thinkingLevel = Self::currentThinkingLevel(
            &Self::thinkingLevels(provider, model, &resolved.thinking.spec),
            model.thinkingLevel,
            self.recentThinkingLevel()?,
        );

        Ok(ResolvedModelConfig {
            providerId: provider.id.clone(),
            providerName: provider.name.clone(),
            modelId: model.id.clone(),
            apiKey: provider.apiKey.clone(),
            apiEndpoint: provider.endpoint.clone(),
            apiProviderType: provider.providerType.clone(),
            apiProviderTypeId: provider.providerTypeId.clone(),
            useMultipleApiKeys: provider.useMultipleApiKeys,
            apiKeyPool: provider.apiKeyPool.clone(),
            currentKeyIndex: provider.currentKeyIndex,
            keyRotationMode: provider.keyRotationMode.clone(),
            customHeaders: provider.customHeaders.clone(),
            requestLimitPerMinute: provider.requestLimitPerMinute,
            maxConcurrentRequests: provider.maxConcurrentRequests,
            pricing,
            context,
            capabilities,
            builtinTools,
            request,
            parameters: model.parameters.clone(),
            thinking: resolved.thinking.spec,
            thinkingLevel,
            summary: model.summary.clone(),
            localRuntime: model.localRuntime.clone(),
        })
    }

    /// Returns the preference key holding the thinking level the user set last, on any model.
    fn RECENT_THINKING_LEVEL_KEY() -> operit_store::PreferencesDataStore::PreferencesKey {
        stringPreferencesKey("thinking_recent_level")
    }

    /// Reads the thinking level the user set last, `None` before the first one.
    fn recentThinkingLevel(&self) -> Result<Option<ThinkingLevel>, ModelConfigError> {
        let preferences = self.modelConfigDataStore.data()?;
        preferences
            .get(&Self::RECENT_THINKING_LEVEL_KEY())
            .map(|value| serde_json::from_value(value.clone()))
            .transpose()
            .map_err(ModelConfigError::from)
    }

    /// Resolves the thinking controls of a configured model.
    fn resolvedThinking(
        provider: &ProviderProfile,
        model: &ModelProfile,
    ) -> Result<ResolvedThinking, ModelConfigError> {
        Ok(ModelSpecResolver::new(provider)?.resolve(model).thinking)
    }

    /// Returns the levels a model offers through the API its provider speaks.
    fn thinkingLevels(
        provider: &ProviderProfile,
        model: &ModelProfile,
        spec: &ModelThinkingSpec,
    ) -> Vec<ThinkingLevelOption> {
        match ThinkingDialect::for_provider(&provider.providerTypeId, &provider.endpoint, &model.id)
        {
            Some(dialect) => dialect.levels(spec),
            None => Vec::new(),
        }
    }

    /// Picks the level requests use: the level set on the model, else the level set last on
    /// any model, else no thinking, each carried to the nearest level the model offers. The
    /// carry-over is the user's choice (2026-11-04) so a level need not be set model by model.
    fn currentThinkingLevel(
        levels: &[ThinkingLevelOption],
        chosen: Option<ThinkingLevel>,
        recent: Option<ThinkingLevel>,
    ) -> Option<ThinkingLevel> {
        let offered = levels.iter().map(|option| option.level).collect::<Vec<_>>();
        let wanted = match (chosen, recent) {
            (Some(level), _) | (None, Some(level)) => level,
            (None, None) => ThinkingLevel::Off,
        };
        wanted.nearestIn(&offered)
    }

    /// Describes a model's thinking for settings and the composer.
    fn thinkingSettings(
        provider: &ProviderProfile,
        model: &ModelProfile,
        thinking: ResolvedThinking,
        recent: Option<ThinkingLevel>,
    ) -> ModelThinkingSettings {
        let levels = Self::thinkingLevels(provider, model, &thinking.spec);
        let current = Self::currentThinkingLevel(&levels, model.thinkingLevel, recent);
        ModelThinkingSettings {
            spec: thinking.spec,
            source: thinking.source,
            catalog: thinking.catalog,
            levels,
            current,
            chosen: model.thinkingLevel.is_some(),
        }
    }

    /// Drops the spec values the user set; the prompt-cache choice has no catalog value and stays.
    fn clearSpecOverrides(model: &mut ModelProfile) {
        model.pricingOverride = None;
        model.contextOverride = None;
        model.capabilitiesOverride = ModelCapabilityOverrides::default();
        model.requestOverride.supportsStructuredTools = None;
        model.thinkingOverride = None;
    }

    fn toolPkgProfiles(&self) -> Result<ToolPkgProfiles, ModelConfigError> {
        ToolPkgProfiles::open(self.storage.clone()).map_err(ModelConfigError::ToolPkgProfileStorage)
    }

    /// Rehomes locally authored legacy profiles and seals the obsolete shared projection.
    pub(crate) fn migrateLegacyToolPkgProfiles(&self) -> Result<(), ModelConfigError> {
        let path = operit_util::RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH;
        if !self.storage.exists(path).map_err(PreferencesDataStoreError::from)? {
            return Ok(());
        }
        let shared = self.modelConfigDataStore.data()?;
        let journal = operit_store::SyncOperationStore::SyncOperationStore::new(
            self.storage.clone(), operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH,
        );
        let history = journal.preferenceHistoryForOwner(path)
            .map_err(|error| ModelConfigError::ToolPkgProfileStorage(error.to_string()))?;
        if legacyToolPkgProviderKeys(&shared).is_empty()
            && !history.iter().any(Self::isLegacyToolPkgProfileOperation)
        {
            return Ok(());
        }
        let current = self.modelConfigDataStore.syncSnapshot()?;
        let origin = format!("{}:preferences", current.node);
        let profiles = self.toolPkgProfiles()?;
        let existing: HashSet<_> = profiles.read().map_err(ModelConfigError::ToolPkgProfileStorage)?
            .into_iter().map(|profile| profile.id).collect();
        let mut retired = Vec::new();
        for (key, value) in &current.data.values {
            if !key.starts_with("provider_") || !isToolPkgProfileValue(value) {
                continue;
            }
            let profile: ProviderProfile = serde_json::from_value(value.clone())?;
            let versionKey = serde_json::to_string(&(key, Vec::<operit_store::Transaction::Path>::new()))?;
            let locallyAuthored = current.data.versions.get(&versionKey)
                .is_some_and(|revision| revision.originDeviceId == origin);
            let legacyOwner = profiles.owner(&profile.providerTypeId)
                .is_some_and(|owner| owner.settings.get("profileOwnerId").is_none());
            if locallyAuthored && legacyOwner && !existing.contains(&profile.id) {
                profiles.write(&profile).map_err(ModelConfigError::ToolPkgProfileStorage)?;
            }
            retired.push(key);
        }
        if !retired.is_empty() {
            self.modelConfigDataStore.try_edit_result(|preferences| {
                for key in &retired {
                    let preferenceKey = stringPreferencesKey(key);
                    if preferences.get(&preferenceKey) != current.data.values.get(key.as_str()) {
                        return Err(ModelConfigError::ToolPkgProfileStorage(
                            "Model configuration changed during legacy ToolPkg profile migration".into(),
                        ));
                    }
                    preferences.remove(&preferenceKey);
                }
                Ok(())
            })?;
            operit_store::ExtensionStore::notifyCatalogChanged();
        }
        if !retired.is_empty() || history.iter().any(|operation| {
            current.covered.contains(&operation.opId) && Self::isLegacyToolPkgProfileOperation(operation)
        }) {
            let clean = self.modelConfigDataStore.syncSnapshot()?;
            let token = clean.token().map_err(ModelConfigError::ToolPkgProfileStorage)?;
            if clean.data.values.iter().any(|(key, value)| key.starts_with("provider_") && isToolPkgProfileValue(value))
                || !self.modelConfigDataStore.repairSyncedSnapshot(&token, &clean)?
            {
                return Err(ModelConfigError::ToolPkgProfileStorage(
                    "Model configuration changed during legacy ToolPkg profile migration".into(),
                ));
            }
        }
        Ok(())
    }

    /// Identifies retired provider records in single writes, transactions, and snapshots.
    pub(crate) fn isLegacyToolPkgProfileOperation(operation: &operit_store::SyncOperationStore::SyncOperation) -> bool {
        let payload = &operation.payload;
        if operation.domain != "preferences"
            || payload["storagePath"].as_str() != Some(operit_util::RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH)
        {
            return false;
        }
        let is_record = |key: &str, value: &serde_json::Value| {
            key.starts_with("provider_") && (isToolPkgProfileValue(value)
                || value.as_str().and_then(|text| serde_json::from_str(text).ok())
                    .as_ref().is_some_and(isToolPkgProfileValue))
        };
        let is_entry = |entry: &serde_json::Value| {
            entry["key"].as_str().is_some_and(|key| is_record(key, &entry["value"]))
        };
        is_entry(payload)
            || payload["entries"].as_array().is_some_and(|entries| entries.iter().any(is_entry))
            || payload.pointer("/initialization/data/values").and_then(serde_json::Value::as_object)
                .is_some_and(|values| values.iter().any(|(key, value)| is_record(key, value)))
    }

    fn providerPreferences(&self, shared: Preferences) -> Result<Preferences, ModelConfigError> {
        let profiles = self.toolPkgProfiles()?;
        Self::projectProviders(shared, &profiles)
    }

    fn projectProviders(mut view: Preferences, profiles: &ToolPkgProfiles) -> Result<Preferences, ModelConfigError> {
        for key in legacyToolPkgProviderKeys(&view) {
            view.remove(&stringPreferencesKey(&key));
        }
        for profile in profiles.read().map_err(ModelConfigError::ToolPkgProfileStorage)? {
            let key = stringPreferencesKey(&format!("provider_{}", profile.id));
            if view.contains(&key) {
                return Err(ModelConfigError::ToolPkgProfileStorage(format!(
                    "Duplicate provider profile id: {}", profile.id,
                )));
            }
            Self::writeProvider(&mut view, &profile)?;
        }
        Ok(view)
    }

    /// Reuses the model editor's atomic edit view without placing installation-owned data in its outbox.
    fn editConfiguration<T>(
        &self,
        edit: impl FnOnce(&mut Preferences) -> Result<T, ModelConfigError>,
    ) -> Result<T, ModelConfigError> {
        let mut scopedChanged = false;
        let result = self.modelConfigDataStore.try_edit_result(|shared| {
            let profiles = self.toolPkgProfiles()?;
            let before = Self::projectProviders(shared.clone(), &profiles)?;
            let mut after = before.clone();
            let result = edit(&mut after)?;
            for (key, value) in after.iterEntries() {
                let key = stringPreferencesKey(key);
                let previous = before.get(&key);
                if previous == Some(value) {
                    continue;
                }
                let old = previous.filter(|value| isToolPkgProfileValue(value))
                    .map(|value| serde_json::from_value::<ProviderProfile>(value.clone()))
                    .transpose()?;
                if isToolPkgProfileValue(value) {
                    let profile: ProviderProfile = serde_json::from_value(value.clone())?;
                    profiles.write(&profile).map_err(ModelConfigError::ToolPkgProfileStorage)?;
                    if let Some(old) = old {
                        if super::ToolPkgProviderProfiles::package_id(&old.providerTypeId)
                            != super::ToolPkgProviderProfiles::package_id(&profile.providerTypeId)
                        {
                            profiles.delete(&old).map_err(ModelConfigError::ToolPkgProfileStorage)?;
                        }
                    }
                    if shared.contains(&key) {
                        shared.remove(&key);
                    }
                    scopedChanged = true;
                } else {
                    if let Some(old) = old {
                        profiles.delete(&old).map_err(ModelConfigError::ToolPkgProfileStorage)?;
                        scopedChanged = true;
                    }
                    shared.set(&key, value.clone());
                }
            }
            for (key, value) in before.iterEntries() {
                let key = stringPreferencesKey(key);
                if after.contains(&key) {
                    continue;
                }
                if isToolPkgProfileValue(value) {
                    let profile: ProviderProfile = serde_json::from_value(value.clone())?;
                    profiles.delete(&profile).map_err(ModelConfigError::ToolPkgProfileStorage)?;
                    scopedChanged = true;
                } else {
                    shared.remove(&key);
                }
            }
            Ok(result)
        });
        if scopedChanged {
            operit_store::ExtensionStore::notifyCatalogChanged();
        }
        result
    }

    /// Derives provider membership from complete records and validates their identities.
    fn readProviderList(
        preferences: &Preferences,
    ) -> Result<Vec<String>, PreferencesDataStoreError> {
        let mut providers = Vec::new();
        for (key, value) in preferences.iterEntries() {
            let Some(id) = key.strip_prefix("provider_") else {
                continue;
            };
            let provider: ProviderProfile = serde_json::from_value(value.clone())?;
            if provider.id != id {
                return Err(PreferencesDataStoreError::Message(format!(
                    "Provider record identity mismatch: {key}"
                )));
            }
            providers.push(provider);
        }
        providers.sort_by(|left, right| {
            left.name
                .cmp(&right.name)
                .then_with(|| left.id.cmp(&right.id))
        });
        Ok(providers.into_iter().map(|provider| provider.id).collect())
    }

    /// Migrates model preferences one schema version at a time.
    fn migratePreferences(
        version: u32,
        preferences: &mut Preferences,
    ) -> Result<(), PreferencesDataStoreError> {
        match version {
            0 => {
                let mut providerIds = preferences
                    .getTyped::<String>(&Self::PROVIDER_LIST_KEY())?
                    .map(|encoded| serde_json::from_str::<Vec<String>>(&encoded))
                    .transpose()?
                    .unwrap_or_default();
                if providerIds.is_empty() {
                    let provider = default_deepseek_provider();
                    preferences.set(
                        &stringPreferencesKey(&format!("provider_{}", provider.id)),
                        serde_json::to_string(&provider)?,
                    );
                    providerIds.push(provider.id);
                }
                preferences.set(
                    &Self::PROVIDER_LIST_KEY(),
                    serde_json::to_string(&providerIds)?,
                );
                Ok(())
            }
            1 => Ok(()),
            // Provider thinking rules lost their provider selectors here; the step from
            // version six drops the rules altogether.
            2 => Ok(()),
            3 => {
                let records = preferences
                    .iterEntries()
                    .filter_map(|(key, value)| {
                        key.strip_prefix("provider_")?;
                        (key != "provider_list").then(|| (key.to_owned(), value.clone()))
                    })
                    .collect::<Vec<_>>();
                for (key, value) in records {
                    let mut record: serde_json::Value = match value {
                        serde_json::Value::String(encoded) => serde_json::from_str(&encoded)?,
                        record => record,
                    };
                    Self::normalizeRemovedProviderTypes(&mut record);
                    let provider: ProviderProfile = serde_json::from_value(record.clone())?;
                    let id = key
                        .strip_prefix("provider_")
                        .expect("provider record prefix");
                    if provider.id != id {
                        return Err(PreferencesDataStoreError::Message(format!(
                            "Provider record identity mismatch: {key}"
                        )));
                    }
                    preferences.set(&stringPreferencesKey(&key), record);
                }
                preferences.remove(&Self::PROVIDER_LIST_KEY());
                Ok(())
            }
            4 => {
                // iFlow was removed as a provider type. A version-four record naming it
                // fails to deserialize in readProviderList, so rewrite it to OTHER here
                // before any later arm or the provider list reads it.
                let records = preferences
                    .iterEntries()
                    .filter_map(|(key, value)| {
                        (key != "provider_list" && key.starts_with("provider_"))
                            .then(|| (key.to_owned(), value.clone()))
                    })
                    .collect::<Vec<_>>();
                for (key, value) in records {
                    let mut record = value;
                    Self::normalizeRemovedProviderTypes(&mut record);
                    preferences.set(&stringPreferencesKey(&key), record);
                }
                Ok(())
            }
            5 => {
                // Pricing, context, capability and request values became what the user set,
                // field by field, over the model catalog. Earlier builds copied them from the
                // catalog when a model was added, so they are dropped and every model takes
                // the catalog's again. The Claude prompt-cache choice has no catalog value
                // and is kept.
                let records = preferences
                    .iterEntries()
                    .filter_map(|(key, value)| {
                        (key != "provider_list" && key.starts_with("provider_"))
                            .then(|| (key.to_owned(), value.clone()))
                    })
                    .collect::<Vec<_>>();
                for (key, mut record) in records {
                    if let Some(models) = record
                        .get_mut("models")
                        .and_then(serde_json::Value::as_array_mut)
                    {
                        for model in models.iter_mut().filter_map(serde_json::Value::as_object_mut) {
                            let promptCache = model
                                .get("requestOverride")
                                .and_then(|request| request.get("enableClaude1hPromptCache"))
                                .and_then(serde_json::Value::as_bool)
                                == Some(true);
                            model.insert("pricingOverride".into(), serde_json::Value::Null);
                            model.insert("contextOverride".into(), serde_json::Value::Null);
                            model.insert("capabilitiesOverride".into(), serde_json::json!({}));
                            model.insert(
                                "requestOverride".into(),
                                if promptCache {
                                    serde_json::json!({ "enableClaude1hPromptCache": true })
                                } else {
                                    serde_json::json!({})
                                },
                            );
                        }
                    }
                    preferences.set(&stringPreferencesKey(&key), record);
                }
                Ok(())
            }
            6 => {
                // Thinking became a level set per model over the controls the catalog
                // describes. Earlier builds kept a rule list and a chosen option per provider;
                // both are dropped.
                let records = preferences
                    .iterEntries()
                    .filter_map(|(key, value)| {
                        (key != "provider_list" && key.starts_with("provider_"))
                            .then(|| (key.to_owned(), value.clone()))
                    })
                    .collect::<Vec<_>>();
                for (key, mut record) in records {
                    if let Some(provider) = record.as_object_mut() {
                        provider.remove("thinkingConfigurations");
                        provider.remove("thinkingOptionId");
                    }
                    preferences.set(&stringPreferencesKey(&key), record);
                }
                Ok(())
            }
            7 => {
                // Remove retired message-count controls from every model, preserving
                // each user's summary switch, token threshold and all other settings.
                let records = preferences
                    .iterEntries()
                    .filter_map(|(key, value)| {
                        (key != "provider_list" && key.starts_with("provider_"))
                            .then(|| (key.to_owned(), value.clone()))
                    })
                    .collect::<Vec<_>>();
                for (key, value) in records {
                    let mut record = match value {
                        serde_json::Value::String(encoded) => serde_json::from_str(&encoded)?,
                        record => record,
                    };
                    if let Some(models) = record
                        .get_mut("models")
                        .and_then(serde_json::Value::as_array_mut)
                    {
                        for model in models {
                            if let Some(summary) = model
                                .get_mut("summary")
                                .and_then(serde_json::Value::as_object_mut)
                            {
                                summary.remove("enableSummaryByMessageCount");
                                summary.remove("summaryMessageCountThreshold");
                            }
                        }
                    }
                    preferences.set(&stringPreferencesKey(&key), record);
                }
                Ok(())
            }
            8 => {
                // Reidentify remote models once so existing installations use the same
                // catalog, context threshold and unknown-model tool defaults as new models.
                let records = preferences
                    .iterEntries()
                    .filter_map(|(key, value)| {
                        (key != "provider_list" && key.starts_with("provider_"))
                            .then(|| (key.to_owned(), value.clone()))
                    })
                    .collect::<Vec<_>>();
                for (key, record) in records {
                    let mut provider: ProviderProfile = serde_json::from_value(record)?;
                    if provider.providerType == ApiProviderType::LOCAL_MODEL
                        || ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId)
                        || provider.models.is_empty()
                    {
                        continue;
                    }
                    let resolver = ModelSpecResolver::new(&provider)
                        .map_err(|error| PreferencesDataStoreError::Message(error.to_string()))?;
                    for model in &mut provider.models {
                        Self::clearSpecOverrides(model);
                        model.listed = None;
                        model.builtinToolsOverride = resolver
                            .catalogSpec(&model.id)
                            .map(|spec| spec.builtinTools);
                        model.summary = ModelSummarySettings::default();
                        resolver.initializeNewModel(model);
                    }
                    preferences.set(&stringPreferencesKey(&key), serde_json::to_value(provider)?);
                }
                Ok(())
            }
            9 => {
                // Context windows became exact tokens instead of decimal kilo-tokens.
                let records = preferences
                    .iterEntries()
                    .filter_map(|(key, value)| {
                        (key != "provider_list" && key.starts_with("provider_"))
                            .then(|| (key.to_owned(), value.clone()))
                    })
                    .collect::<Vec<_>>();
                for (key, value) in records {
                    let mut record = match value {
                        serde_json::Value::String(encoded) => serde_json::from_str(&encoded)?,
                        record => record,
                    };
                    if let Some(models) = record
                        .get_mut("models")
                        .and_then(serde_json::Value::as_array_mut)
                    {
                        for model in models.iter_mut().filter_map(serde_json::Value::as_object_mut) {
                            if let Some(context) = model
                                .get_mut("contextOverride")
                                .and_then(serde_json::Value::as_object_mut)
                            {
                                Self::migrateLegacyContextSpec(context);
                            }
                            if let Some(context) = model
                                .get_mut("listed")
                                .and_then(serde_json::Value::as_object_mut)
                                .and_then(|listed| listed.get_mut("context"))
                                .and_then(serde_json::Value::as_object_mut)
                            {
                                Self::migrateLegacyContextSpec(context);
                            }
                        }
                    }
                    preferences.set(&stringPreferencesKey(&key), record);
                }
                Ok(())
            }
            from => Err(PreferencesDataStoreError::MissingMigration { from, to: from + 1 }),
        }
    }

    /// Rewrites one persisted kilo-token context into exact tokens.
    fn migrateLegacyContextSpec(context: &mut serde_json::Map<String, serde_json::Value>) {
        if context.contains_key("maxContextTokens") {
            context.remove("maxContextLength");
            return;
        }
        let Some(length) = context.remove("maxContextLength") else {
            return;
        };
        let tokens = length
            .as_f64()
            .map(ModelContextSpec::from_kilo_tokens)
            .unwrap_or(ModelConfigDefaults::DEFAULT_MAX_CONTEXT_TOKENS);
        context.insert("maxContextTokens".into(), serde_json::json!(tokens));
    }

    /// Provider type ids that earlier builds could persist but that no longer exist in
    /// `ApiProviderType`. A provider record naming one fails to deserialize, which makes
    /// `readProviderList` reject the whole store. Migrations that can encounter such a
    /// record rewrite its two provider-type fields to the OpenAI-compatible catch-all
    /// before the provider list is read.
    const REMOVED_PROVIDER_TYPE_IDS: [&'static str; 1] = ["IFLOW"];

    /// Loads and decodes one provider profile from preferences.
    fn loadProviderFromDataStore(
        &self,
        providerId: &str,
    ) -> Result<ProviderProfile, ModelConfigError> {
        let preferences = self.providerPreferences(self.modelConfigDataStore.data()?)?;
        self.readProviderFromPreferences(&preferences, providerId)
    }

    /// Saves one provider profile to its owning store.
    fn saveProviderToDataStore(&self, provider: &ProviderProfile) -> Result<(), ModelConfigError> {
        self.editConfiguration(|preferences| {
            Self::writeProvider(preferences, provider)?;
            Ok::<(), ModelConfigError>(())
        })
    }

    fn updateProviderInternal<F>(
        &self,
        providerId: &str,
        transform: F,
    ) -> Result<ProviderProfile, ModelConfigError>
    where
        F: FnOnce(ProviderProfile) -> ProviderProfile,
    {
        self.updateProviderInternalResult(providerId, |provider| Ok(transform(provider)))
    }

    fn updateProviderInternalResult<F>(
        &self,
        providerId: &str,
        transform: F,
    ) -> Result<ProviderProfile, ModelConfigError>
    where
        F: FnOnce(ProviderProfile) -> Result<ProviderProfile, ModelConfigError>,
    {
        self.editConfiguration(|preferences| {
            let provider = self.readProviderFromPreferences(preferences, providerId)?;
            let provider = self.hydrateLocalProviderModels(provider)?;
            let updated = transform(provider)?;
            Self::writeProvider(preferences, &updated)?;
            Ok(updated)
        })
    }

    fn assertProviderModelDoesNotExist(
        provider: &ProviderProfile,
        modelId: &str,
    ) -> Result<(), ModelConfigError> {
        if provider.models.iter().any(|model| model.id == modelId) {
            Err(ModelConfigError::ModelAlreadyExists {
                providerId: provider.id.clone(),
                modelId: modelId.to_string(),
            })
        } else {
            Ok(())
        }
    }

    fn assertProviderExistsInPreferences(
        &self,
        preferences: &Preferences,
        providerId: &str,
    ) -> Result<(), ModelConfigError> {
        let providerIds = Self::readProviderList(preferences)?;
        if providerIds.iter().any(|id| id == providerId) {
            Ok(())
        } else {
            Err(ModelConfigError::ProviderNotFound(providerId.to_string()))
        }
    }

    /// Reads a complete native JSON provider record from the current snapshot.
    fn readProviderFromPreferences(
        &self,
        preferences: &Preferences,
        providerId: &str,
    ) -> Result<ProviderProfile, ModelConfigError> {
        let providerKey = self.providerKey(providerId);
        let providerJson = preferences
            .get(&providerKey)
            .ok_or_else(|| ModelConfigError::ProviderNotFound(providerId.to_string()))?;
        Ok(serde_json::from_value(providerJson.clone())?)
    }

    /// Writes a complete provider into the model editor's preference view.
    fn writeProvider(
        preferences: &mut Preferences,
        provider: &ProviderProfile,
    ) -> Result<(), PreferencesDataStoreError> {
        let providerKey = stringPreferencesKey(&format!("provider_{}", provider.id));
        let encodedProvider = serde_json::to_value(provider)?;
        preferences.set(&providerKey, encodedProvider);
        Ok(())
    }

    /// Checks provider name uniqueness against all stored records.
    fn assertProviderNameUniqueInPreferences(
        preferences: &Preferences,
        name: &str,
        currentProviderId: Option<&str>,
    ) -> Result<(), ModelConfigError> {
        let normalizedName = name.trim();
        let providerIds = Self::readProviderList(preferences)?;
        for providerId in providerIds {
            if currentProviderId == Some(providerId.as_str()) {
                continue;
            }
            let providerKey = stringPreferencesKey(&format!("provider_{}", providerId));
            let Some(providerJson) = preferences.get(&providerKey) else {
                continue;
            };
            let provider: ProviderProfile = serde_json::from_value(providerJson.clone())?;
            if provider.name.trim() == normalizedName {
                return Err(ModelConfigError::ProviderNameAlreadyExists(
                    normalizedName.to_string(),
                ));
            }
        }
        Ok(())
    }
    fn assertProviderExists(&self, providerId: &str) -> Result<(), ModelConfigError> {
        let providerIds = self.getProviderIds()?;
        if providerIds.iter().any(|id| id == providerId) {
            Ok(())
        } else {
            Err(ModelConfigError::ProviderNotFound(providerId.to_string()))
        }
    }

    /// Replaces a LOCAL_MODEL provider's model rows with the installed asset inventory.
    fn hydrateLocalProviderModels(
        &self,
        mut provider: ProviderProfile,
    ) -> Result<ProviderProfile, ModelConfigError> {
        if provider.providerType != ApiProviderType::LOCAL_MODEL {
            return Ok(provider);
        }
        let registry = LocalModelRegistryStore::forRuntimeStorage(self.storage.clone())
            .read()
            .map_err(|error| ModelConfigError::ModelListFetch(error.to_string()))?;
        let platform = LocalPlatformTarget::current().map_err(ModelConfigError::ModelListFetch)?;
        if registry
            .installedModels
            .iter()
            .all(|model| model.manifest.kind != LocalModelKind::Chat)
            && provider
                .models
                .iter()
                .all(|model| model.localRuntime.inferenceBindingKey.is_empty())
        {
            provider.models.clear();
            return Ok(provider);
        }
        let storage = self.storage.clone();
        let identity =
            operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(storage.clone())
                .initialize()
                .map_err(ModelConfigError::ModelListFetch)?;
        let bindings =
            operit_store::CoreNodeBindingStore::CoreNodeBindingStore::new(storage.clone())
                .map_err(ModelConfigError::ModelListFetch)?;
        let mut saved = provider
            .models
            .into_iter()
            .map(|model| (model.id.clone(), model))
            .collect::<std::collections::BTreeMap<_, _>>();
        let mut models = Vec::new();
        for installed in registry.installedModels.into_iter().filter(|installed| {
            installed.manifest.kind == LocalModelKind::Chat
                && installed.manifest.supportsPlatform(&platform.platform)
        }) {
            let id = installed.manifest.registryKey();
            let mut model = saved
                .remove(&id)
                .unwrap_or_else(|| ModelProfile::new(id.clone()));
            let binding_key = &model.localRuntime.inferenceBindingKey;
            let uses_remote_inference = !binding_key.is_empty()
                && bindings
                    .bindingOptional(binding_key)
                    .map_err(ModelConfigError::ModelListFetch)?
                    .is_some_and(|binding| binding.nodeId != identity.nodeId);
            // Installing matching weights here must preserve an explicitly selected remote owner.
            if !uses_remote_inference {
                model.localRuntime.inferenceBindingKey =
                    crate::services::LocalLlmService::ensureLocalLlmBinding(storage.clone(), &id)
                        .map_err(ModelConfigError::ModelListFetch)?;
            }
            if model.contextOverride.is_none() {
                model.contextOverride = Some(ModelContextSpec {
                    maxContextTokens: ModelContextSpec::normalize_tokens(f64::from(
                        model.localRuntime.llamaContextSize,
                    )),
                });
            }
            if model.capabilitiesOverride.toolCall.is_none() {
                model.capabilitiesOverride.toolCall = Some(true);
            }
            if model.requestOverride.supportsStructuredTools.is_none() {
                model.requestOverride.supportsStructuredTools = Some(false);
            }
            models.push(model);
        }
        // Saved references can use another node's model without mirroring its installation inventory.
        for model in saved.into_values() {
            let key = &model.localRuntime.inferenceBindingKey;
            if !key.is_empty()
                && bindings
                    .bindingOptional(key)
                    .map_err(ModelConfigError::ModelListFetch)?
                    .is_some_and(|binding| binding.nodeId != identity.nodeId)
            {
                models.push(model);
            }
        }
        models.sort_by(|left, right| left.id.cmp(&right.id));
        provider.models = models;
        Ok(provider)
    }

    fn findModel(
        &self,
        providerId: &str,
        modelId: &str,
    ) -> Result<(ProviderProfile, ModelProfile), ModelConfigError> {
        let provider = self.getProviderProfile(providerId)?;
        for model in &provider.models {
            if model.id == modelId {
                return Ok((provider.clone(), model.clone()));
            }
        }
        Err(ModelConfigError::ModelNotFound(format!(
            "{providerId}:{modelId}"
        )))
    }

    fn providerKey(&self, providerId: &str) -> operit_store::PreferencesDataStore::PreferencesKey {
        stringPreferencesKey(&format!("provider_{providerId}"))
    }

    /// Allocates a provider identity independently of device clocks and names.
    fn createProviderId(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
}

fn isToolPkgProfileValue(value: &serde_json::Value) -> bool {
    value.get("providerTypeId").and_then(serde_json::Value::as_str)
        .is_some_and(ApiProviderType::isToolPkgProviderTypeId)
}

fn legacyToolPkgProviderKeys(preferences: &Preferences) -> Vec<String> {
    preferences.iterEntries()
        .filter(|(key, value)| key.starts_with("provider_") && isToolPkgProfileValue(value))
        .map(|(key, _)| key.to_owned())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{FunctionalConfigManager, ModelConfigError, ModelConfigManager};
    use operit_host_api::{HostError, HostResult, RuntimeStorageEntry, RuntimeStorageHost};
    use operit_model::ModelConfigData::{ApiProviderType, ModelConfigDefaults};
    use operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost;
    use operit_util::RuntimeStorageLayout::WORKSPACE_DIR_PATH;

    use std::fs;
    use std::path::{Component, Path, PathBuf};
    use std::sync::Arc;
    use std::time::{SystemTime, UNIX_EPOCH};

    /// Plugin databases are absent from these fixtures, so uninstalling never opens SQLite.
    fn sqliteHost() -> std::sync::Arc<dyn operit_host_api::RuntimeSqliteHost> {
        use operit_host_native_storage::NativeRuntimeStorageHost;
        let root = std::env::temp_dir().join(format!("operit-model-config-sqlite-{}", uuid::Uuid::new_v4()));
        std::sync::Arc::new(NativeRuntimeStorageHost::new(root.clone(), root))
    }

    #[test]
    fn legacy_toolpkg_profile_moves_only_on_the_authoring_node() {
        use operit_host_native_storage::NativeRuntimeStorageHost;
        use operit_model::ModelConfigData::{ModelProfile, ProviderProfile};
        use operit_store::ExtensionStore::{recordPath, ExtensionStore};
        use operit_store::SyncOperationStore::SyncOperationStore;
        use operit_util::RuntimeStorageLayout::{MODEL_CONFIGS_PREFERENCES_PATH, RUNTIME_SYNC_DIR_PATH};

        let root = unique_test_root("toolpkg-profile-ownership");
        let author: Arc<dyn RuntimeStorageHost> = Arc::new(NativeRuntimeStorageHost::new(
            root.join("author/runtime"), root.join("author/workspaces"),
        ));
        let peer: Arc<dyn RuntimeStorageHost> = Arc::new(NativeRuntimeStorageHost::new(
            root.join("peer/runtime"), root.join("peer/workspaces"),
        ));
        let package = "com.example.provider";
        let source = "provider.toolpkg";
        for storage in [&author, &peer] {
            let folder = ExtensionStore::root("package", "device").unwrap();
            storage.writeBytes(&format!("{folder}/{source}"), b"archive").unwrap();
            let packages = ExtensionStore::new(Arc::clone(storage));
            packages.registerDevice("package", package, source, serde_json::json!({
                "members": [package], "builtin": false, "enabledNames": [], "disabledNames": [],
                "subpackageStates": {}, "order": 0, "installationId": "0123456789abcdef0123456789abcdef",
            })).unwrap();
            let mut record = packages.record("package", package).unwrap();
            record.settings.as_object_mut().unwrap().remove("profileOwnerId");
            storage.writeBytes(&recordPath("package", package, "device").unwrap(), &serde_json::to_vec(&record).unwrap()).unwrap();
        }
        let author_models = ModelConfigManager::withStorage(author.clone());
        let peer_models = ModelConfigManager::withStorage(peer.clone());
        let mut provider = ProviderProfile::new(
            "legacy".into(), "Legacy Provider".into(), ApiProviderType::OTHER, "https://example.test/v1".into(),
        );
        provider.providerTypeId = format!("toolpkg:{package}:example");
        provider.models.push(ModelProfile::new("test-model".into()));
        author_models.modelConfigDataStore.try_edit_result(|values| {
            ModelConfigManager::writeProvider(values, &provider)
        }).unwrap();
        let author_journal = SyncOperationStore::new(author.clone(), RUNTIME_SYNC_DIR_PATH);
        let history = author_journal.preferenceHistoryForOwner(MODEL_CONFIGS_PREFERENCES_PATH).unwrap();
        assert!(history.iter().any(ModelConfigManager::isLegacyToolPkgProfileOperation));
        operit_store::PreferenceMerge::applyOperations(
            peer.clone(), &super::super::PreferenceSpaceMerge::schema(), &[], &history, |_, _| true,
        ).unwrap();
        assert!(matches!(peer_models.getProviderProfile("legacy"), Err(ModelConfigError::ProviderNotFound(_))));

        author_models.migrateLegacyToolPkgProfiles().unwrap();
        peer_models.migrateLegacyToolPkgProfiles().unwrap();
        assert_eq!(author_models.getProviderProfile("legacy").unwrap(), provider);
        assert!(matches!(peer_models.getProviderProfile("legacy"), Err(ModelConfigError::ProviderNotFound(_))));
        let legacy = author_journal.preferenceHistoryForOwner(MODEL_CONFIGS_PREFERENCES_PATH).unwrap();
        assert!(!legacy.iter().any(ModelConfigManager::isLegacyToolPkgProfileOperation));

        // A fresh device receives only sealed history, so the retired copy never reaches it.
        let newcomer: Arc<dyn RuntimeStorageHost> = Arc::new(NativeRuntimeStorageHost::new(
            root.join("newcomer/runtime"), root.join("newcomer/workspaces"),
        ));
        operit_store::PreferenceMerge::applyOperations(
            newcomer.clone(), &super::super::PreferenceSpaceMerge::schema(), &[], &legacy, |_, _| true,
        ).unwrap();
        let newcomer_models = ModelConfigManager::withStorage(newcomer.clone());
        assert!(matches!(newcomer_models.getProviderProfile("legacy"), Err(ModelConfigError::ProviderNotFound(_))));

        ExtensionStore::new(author.clone()).delete("package", package, sqliteHost()).unwrap();
        assert!(matches!(author_models.getProviderProfile("legacy"), Err(ModelConfigError::ProviderNotFound(_))));
        drop((author_models, peer_models, newcomer_models, author_journal, author, peer, newcomer));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn completed_connection_tests_survive_reopen_and_follow_model_lifecycle() {
        use operit_model::ModelConfigData::{ModelProfile, ProviderProfile};
        use operit_providers::chat::llmprovider::ModelConfigConnectionTester::{
            ModelConnectionTestItem, ModelConnectionTestReport, ModelConnectionTestType,
        };

        let root = unique_test_root("connection_results");
        setup_test_runtime(root.clone());
        {
            let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
            let mut provider = ProviderProfile::new(
                "provider-a".into(),
                "Provider A".into(),
                ApiProviderType::OPENAI,
                "https://example.test/v1".into(),
            );
            provider.apiKey = "test-key-not-for-diagnostic-storage".into();
            provider.models = vec![
                ModelProfile::new("model/a".into()),
                ModelProfile::new("model-b".into()),
            ];
            manager.saveProviderToDataStore(&provider).unwrap();
            let mut other = provider.clone();
            other.id = "provider-b".into();
            other.name = "Provider B".into();
            manager.saveProviderToDataStore(&other).unwrap();
            let report = |provider: &ProviderProfile, success| ModelConnectionTestReport {
                providerId: provider.id.clone(),
                providerName: provider.name.clone(),
                providerType: provider.providerTypeId.clone(),
                modelId: provider.models[0].id.clone(),
                success,
                items: vec![ModelConnectionTestItem {
                    r#type: ModelConnectionTestType::CHAT,
                    success,
                    error: if success {
                        None
                    } else {
                        Some("HTTP 503".into())
                    },
                }],
            };
            let passed = report(&provider, true);
            let failed = report(&other, false);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    manager
                        .saveConnectionTestResult(&provider, &provider.models[0], true, &Ok(passed.clone()))
                        .unwrap();
                });
                scope.spawn(|| {
                    manager
                        .saveConnectionTestResult(
                            &provider,
                            &provider.models[1],
                            true,
                            &Err("Request could not start".into()),
                        )
                        .unwrap();
                });
                scope.spawn(|| {
                    manager
                        .saveConnectionTestResult(&other, &other.models[0], true, &Ok(failed.clone()))
                        .unwrap();
                });
            });
            let encoded = fs::read_to_string(
                root.join(operit_util::RuntimeStorageLayout::RUNTIME_MODEL_CONNECTION_TESTS_PATH),
            )
            .unwrap();
            assert!(!encoded.contains(&provider.apiKey));
            drop(manager);

            let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
            let results = manager
                .getModelConnectionTestResults(&provider.id)
                .unwrap();
            assert_eq!(results.len(), 2);
            assert!(results
                .iter()
                .any(|result| result.report.as_ref() == Some(&passed)));
            assert!(results.iter().any(|result| result.modelId == "model-b"
                && result.error.as_deref() == Some("Request could not start")));
            assert_eq!(
                manager.getModelConnectionTestResults(&other.id).unwrap()[0]
                    .report,
                Some(failed),
            );

            let preferences = super::ApiPreferences::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
            assert!(manager.connectionTestStreamOutput().unwrap());
            preferences.saveDisableStreamOutput(true).unwrap();
            assert!(!manager.connectionTestStreamOutput().unwrap());
            assert!(manager.getModelConnectionTestResults(&provider.id).unwrap().is_empty());
            preferences.saveDisableStreamOutput(false).unwrap();
            assert!(manager.connectionTestStreamOutput().unwrap());
            assert_eq!(manager.getModelConnectionTestResults(&provider.id).unwrap().len(), 2);

            let failed = report(&provider, false);
            manager
                .saveConnectionTestResult(&provider, &provider.models[0], true, &Ok(failed.clone()))
                .unwrap();
            let results = manager
                .getModelConnectionTestResults(&provider.id)
                .unwrap();
            assert_eq!(results.len(), 2);
            assert!(results
                .iter()
                .any(|result| result.report.as_ref() == Some(&failed)));

            provider.models[0].localRuntime.llamaThreadCount += 1;
            manager.saveProviderToDataStore(&provider).unwrap();
            let results = manager
                .getModelConnectionTestResults(&provider.id)
                .unwrap();
            assert_eq!(results.len(), 1);
            assert_eq!(results[0].modelId, "model-b");
            provider.endpoint = "https://changed.example.test/v1".into();
            manager.saveProviderToDataStore(&provider).unwrap();
            assert!(manager
                .getModelConnectionTestResults(&provider.id)
                .unwrap()
                .is_empty());

            manager.deleteModel(&provider.id, "model-b").unwrap();
            manager
                .createProviderModel(&provider.id, "model-b".into())
                .unwrap();
            assert!(manager
                .getModelConnectionTestResults(&provider.id)
                .unwrap()
                .is_empty());
            manager.deleteProvider(&other.id).unwrap();
            assert!(manager
                .connectionTestDataStore
                .typedEntries::<super::StoredModelConnectionTest>()
                .unwrap()
                .iter()
                .all(|(_, stored)| stored.result.providerId != other.id));
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn connection_test_identity_ignores_key_usage_and_applied_capabilities() {
        use operit_model::ApiKeyInfo::{ApiKeyAvailabilityStatus, ApiKeyInfo};
        use operit_model::ModelConfigData::{ModelProfile, ProviderProfile};

        let mut provider = ProviderProfile::new(
            "provider".into(),
            "Provider".into(),
            ApiProviderType::OPENAI,
            "https://example.test/v1".into(),
        );
        provider.apiKeyPool = vec![ApiKeyInfo::new("key-id".into(), "secret".into())];
        let mut model = ModelProfile::new("model".into());
        let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
        let original = manager.connectionTestFingerprint(&provider, &model, true).unwrap();
        assert_ne!(
            original,
            manager.connectionTestFingerprint(&provider, &model, false).unwrap(),
        );
        provider.name = "Renamed".into();
        provider.currentKeyIndex = 1;
        provider.apiKeyPool[0].usageCount = 5;
        provider.apiKeyPool[0].lastUsed = 123;
        provider.apiKeyPool[0].errorCount = 2;
        provider.apiKeyPool[0].availabilityStatus = ApiKeyAvailabilityStatus::AVAILABLE;
        model.capabilitiesOverride.directImage = Some(true);
        model.summary.enableSummary = false;
        assert_eq!(
            original,
            manager.connectionTestFingerprint(&provider, &model, true).unwrap(),
        );
        provider.apiKeyPool[0].key = "changed-secret".into();
        assert_ne!(
            original,
            manager.connectionTestFingerprint(&provider, &model, true).unwrap(),
        );
        provider.apiKeyPool[0].key = "secret".into();
        provider.apiKeyPool[0].isEnabled = false;
        assert_ne!(
            original,
            manager.connectionTestFingerprint(&provider, &model, true).unwrap(),
        );
        assert_ne!(
            ModelConfigManager::connectionTestKey("a:b", "c"),
            ModelConfigManager::connectionTestKey("a", "b:c"),
        );
    }

    /// Starts a persisted version-three file at its appended migration and preserves unindexed providers.
    #[test]
    fn schema_three_migration_does_not_execute_initialization() {
        use operit_model::ModelConfigData::ProviderProfile;
        use operit_store::PreferencesDataStore::{stringPreferencesKey, CoreNodeStateStore};
        let root = unique_test_root("schema_three_native_json");
        let host: Arc<dyn RuntimeStorageHost> =
            Arc::new(TestRuntimeStorageHost { root: root.clone() });
        let path = "runtime/config/model-schema-three.preferences.json";
        let first = ProviderProfile::new(
            "first".into(),
            "First".into(),
            ApiProviderType::OPENAI,
            "https://example.test".into(),
        );
        let second = ProviderProfile::new(
            "unindexed".into(),
            "Unindexed".into(),
            ApiProviderType::OPENAI,
            "https://example.test".into(),
        );
        let legacy = serde_json::json!({
            "__operit_preferences_schema_version": "3",
            "provider_list": "[\"first\"]",
            "provider_first": serde_json::to_string(&first).unwrap(),
            "provider_unindexed": serde_json::to_string(&second).unwrap()
        });
        host.writeBytes(path, &serde_json::to_vec(&legacy).unwrap())
            .unwrap();
        let expectedMigrationStep = std::sync::atomic::AtomicU32::new(3);
        let store = CoreNodeStateStore::newWithStorage(host, path).withSchema(
            ModelConfigManager::PREFERENCES_VERSION,
            move |version, preferences| {
                assert_eq!(
                    version,
                    expectedMigrationStep.load(std::sync::atomic::Ordering::SeqCst),
                    "an existing file must run its migrations in order"
                );
                expectedMigrationStep.store(version + 1, std::sync::atomic::Ordering::SeqCst);
                ModelConfigManager::migratePreferences(version, preferences)
            },
        );
        let migrated = store.data().unwrap();
        assert_eq!(
            ModelConfigManager::readProviderList(&migrated).unwrap(),
            vec!["first", "unindexed"]
        );
        assert!(migrated
            .get(&stringPreferencesKey("provider_first"))
            .unwrap()
            .is_object());
        assert!(migrated
            .get(&stringPreferencesKey("provider_list"))
            .is_none());
        assert_eq!(
            store.schemaVersion().unwrap(),
            ModelConfigManager::PREFERENCES_VERSION
        );
        assert_eq!(store.data().unwrap(), migrated);
    }

    /// Rewrites a persisted iFlow provider to the OpenAI-compatible catch-all so the list stays readable.
    #[test]
    fn iflow_provider_migrates_to_other_provider_type() {
        use operit_model::ModelConfigData::ProviderProfile;
        use operit_store::PreferencesDataStore::{stringPreferencesKey, CoreNodeStateStore};
        let root = unique_test_root("schema_four_iflow");
        let host: Arc<dyn RuntimeStorageHost> =
            Arc::new(TestRuntimeStorageHost { root: root.clone() });
        let path = "runtime/config/model-schema-four.preferences.json";
        let iflow = ProviderProfile::new(
            "iflow".into(),
            "iFlow".into(),
            ApiProviderType::OPENAI,
            "https://apis.iflow.cn/v1/chat/completions".into(),
        );
        let mut record = serde_json::to_value(&iflow).unwrap();
        record["providerTypeId"] = serde_json::json!("IFLOW");
        record["providerType"] = serde_json::json!("IFLOW");
        let openai = ProviderProfile::new(
            "openai".into(),
            "OpenAI".into(),
            ApiProviderType::OPENAI,
            "https://api.openai.com/v1/chat/completions".into(),
        );
        let legacy = serde_json::json!({
            "__operit_preferences_schema_version": "4",
            "provider_iflow": record,
            "provider_openai": serde_json::to_value(&openai).unwrap()
        });
        host.writeBytes(path, &serde_json::to_vec(&legacy).unwrap())
            .unwrap();
        let expectedMigrationStep = std::sync::atomic::AtomicU32::new(4);
        let store = CoreNodeStateStore::newWithStorage(host, path).withSchema(
            ModelConfigManager::PREFERENCES_VERSION,
            move |version, preferences| {
                assert_eq!(
                    version,
                    expectedMigrationStep.load(std::sync::atomic::Ordering::SeqCst),
                    "an existing version-four file starts at its own arm"
                );
                expectedMigrationStep.store(version + 1, std::sync::atomic::Ordering::SeqCst);
                ModelConfigManager::migratePreferences(version, preferences)
            },
        );
        let migrated = store.data().unwrap();
        let iflowRecord = migrated
            .get(&stringPreferencesKey("provider_iflow"))
            .unwrap();
        assert_eq!(iflowRecord["providerTypeId"], "OTHER");
        assert_eq!(iflowRecord["providerType"], "OTHER");
        assert_eq!(iflowRecord["name"], "iFlow");
        let openaiRecord = migrated
            .get(&stringPreferencesKey("provider_openai"))
            .unwrap();
        assert_eq!(openaiRecord["providerTypeId"], "OPENAI");
        assert_eq!(openaiRecord["providerType"], "OPENAI");
        assert_eq!(
            ModelConfigManager::readProviderList(&migrated).unwrap(),
            vec!["openai", "iflow"]
        );
        assert_eq!(
            store.schemaVersion().unwrap(),
            ModelConfigManager::PREFERENCES_VERSION
        );
    }

    /// Cleans an iFlow record on an older file whose arms still parse full provider profiles.
    #[test]
    fn iflow_provider_migrates_from_schema_three() {
        use operit_model::ModelConfigData::ProviderProfile;
        use operit_store::PreferencesDataStore::{stringPreferencesKey, CoreNodeStateStore};
        let root = unique_test_root("schema_three_iflow");
        let host: Arc<dyn RuntimeStorageHost> =
            Arc::new(TestRuntimeStorageHost { root: root.clone() });
        let path = "runtime/config/model-schema-three-iflow.preferences.json";
        let iflow = ProviderProfile::new(
            "iflow".into(),
            "iFlow".into(),
            ApiProviderType::OPENAI,
            "https://apis.iflow.cn/v1/chat/completions".into(),
        );
        let mut record = serde_json::to_value(&iflow).unwrap();
        record["providerTypeId"] = serde_json::json!("IFLOW");
        record["providerType"] = serde_json::json!("IFLOW");
        let legacy = serde_json::json!({
            "__operit_preferences_schema_version": "3",
            "provider_list": "[\"iflow\"]",
            "provider_iflow": serde_json::to_string(&record).unwrap()
        });
        host.writeBytes(path, &serde_json::to_vec(&legacy).unwrap())
            .unwrap();
        let expectedMigrationStep = std::sync::atomic::AtomicU32::new(3);
        let store = CoreNodeStateStore::newWithStorage(host, path).withSchema(
            ModelConfigManager::PREFERENCES_VERSION,
            move |version, preferences| {
                assert_eq!(
                    version,
                    expectedMigrationStep.load(std::sync::atomic::Ordering::SeqCst),
                    "an older file must run its migrations in order"
                );
                expectedMigrationStep.store(version + 1, std::sync::atomic::Ordering::SeqCst);
                ModelConfigManager::migratePreferences(version, preferences)
            },
        );
        let migrated = store.data().unwrap();
        let iflowRecord = migrated
            .get(&stringPreferencesKey("provider_iflow"))
            .unwrap();
        assert_eq!(iflowRecord["providerTypeId"], "OTHER");
        assert_eq!(iflowRecord["providerType"], "OTHER");
        assert_eq!(
            ModelConfigManager::readProviderList(&migrated).unwrap(),
            vec!["iflow"]
        );
        assert_eq!(
            store.schemaVersion().unwrap(),
            ModelConfigManager::PREFERENCES_VERSION
        );
    }

    #[test]
    fn default_ids_are_model_ids() {
        assert_eq!(
            ModelConfigManager::DEFAULT_MODEL_ID,
            ModelConfigDefaults::DEFAULT_MODEL_ID
        );
    }

    #[test]
    fn local_llm_settings_and_remote_inference_references_survive_hydration() {
        use operit_local_models::{
            LocalModelCatalog::LocalModelCatalog,
            LocalModelRegistry::{InstalledLocalModel, LocalModelRegistrySnapshot},
            LocalModelRegistryStore::LocalModelRegistryStore,
        };
        use operit_model::ModelConfigData::ModelProfile;
        let root = unique_test_root("local_llm_settings");
        setup_test_runtime(root.clone());
        {
            let storage = operit_store::RuntimeStorageHost::defaultRuntimeStorageHost();
            let registry_store = LocalModelRegistryStore::forRuntimeStorage(storage.clone());
            let manifest = LocalModelCatalog::qwen3LlamaCpp();
            let model_id = manifest.registryKey();
            let mut registry = LocalModelRegistrySnapshot::empty();
            registry.installedModels.push(InstalledLocalModel {
                manifest,
                storagePath: "runtime/models/local/chat/qwen".into(),
                installedAtMs: 1,
                verifiedAtMs: Some(1),
            });
            registry_store.write(&registry).unwrap();
            let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
            let provider_id = local_provider(&manager);
            let mut model = manager.getModelProfile(&provider_id, &model_id).unwrap();
            assert!(!model.localRuntime.inferenceBindingKey.is_empty());
            model.localRuntime.llamaThreadCount = 7;
            model.localRuntime.llamaContextSize = 4096;
            manager
                .updateModelProfile(&provider_id, model.clone())
                .unwrap();
            assert_eq!(
                manager
                    .getModelProfile(&provider_id, &model_id)
                    .unwrap()
                    .localRuntime,
                model.localRuntime
            );
            operit_store::CoreNodeBindingStore::CoreNodeBindingStore::new(storage)
                .unwrap()
                .create("remote-llm", "model-device")
                .unwrap();
            let mut provider = manager.getProviderProfile(&provider_id).unwrap();
            let mut remote = ModelProfile::new("remote-model@revision".into());
            remote.localRuntime.inferenceBindingKey = "remote-llm".into();
            provider.models.push(remote.clone());
            manager.saveProviderToDataStore(&provider).unwrap();
            registry.installedModels.clear();
            registry_store.write(&registry).unwrap();
            let models = manager.getProviderProfile(&provider_id).unwrap().models;
            assert_eq!(models, vec![remote]);
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn local_model_installation_preserves_an_explicit_remote_inference_binding() {
        use operit_local_models::{
            LocalModelCatalog::LocalModelCatalog,
            LocalModelRegistry::{InstalledLocalModel, LocalModelRegistrySnapshot},
            LocalModelRegistryStore::LocalModelRegistryStore,
        };
        let root = unique_test_root("local_remote_model_collision");
        setup_test_runtime(root.clone());
        {
            let storage = operit_store::RuntimeStorageHost::defaultRuntimeStorageHost();
            let registry_store = LocalModelRegistryStore::forRuntimeStorage(storage.clone());
            let manifest = LocalModelCatalog::qwen3LlamaCpp();
            let model_id = manifest.registryKey();
            let mut registry = LocalModelRegistrySnapshot::empty();
            registry.installedModels.push(InstalledLocalModel {
                manifest,
                storagePath: "runtime/models/local/chat/qwen".into(),
                installedAtMs: 1,
                verifiedAtMs: Some(1),
            });
            registry_store.write(&registry).unwrap();
            let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
            let provider_id = local_provider(&manager);
            let local = manager.getModelProfile(&provider_id, &model_id).unwrap();
            assert!(!local.localRuntime.inferenceBindingKey.is_empty());
            operit_store::CoreNodeBindingStore::CoreNodeBindingStore::new(storage)
                .unwrap()
                .create("remote-same-model", "remote-model-device")
                .unwrap();
            let mut remote = local.clone();
            remote.localRuntime.inferenceBindingKey = "remote-same-model".into();
            remote.localRuntime.llamaThreadCount = 7;
            remote.localRuntime.llamaContextSize = 4096;
            manager
                .updateModelProfile(&provider_id, remote.clone())
                .unwrap();

            // A fresh read must preserve the selected device even with identical local weights.
            let reloaded = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
            assert_eq!(
                reloaded.getModelProfile(&provider_id, &model_id).unwrap(),
                remote
            );

            // Removing and reinstalling this node's weights must not change the remote reference.
            registry_store
                .write(&LocalModelRegistrySnapshot::empty())
                .unwrap();
            assert_eq!(
                reloaded.getModelProfile(&provider_id, &model_id).unwrap(),
                remote
            );
            registry_store.write(&registry).unwrap();
            assert_eq!(
                reloaded.getModelProfile(&provider_id, &model_id).unwrap(),
                remote
            );

            // An explicit change back to this node remains possible.
            reloaded
                .updateModelProfile(&provider_id, local.clone())
                .unwrap();
            assert_eq!(
                reloaded.getModelProfile(&provider_id, &model_id).unwrap(),
                local
            );
        }
        fs::remove_dir_all(root).unwrap();
    }

    /// Verifies local provider hydration does not create a nested HTTP runtime.
    #[test]
    fn local_provider_hydration_runs_inside_tokio_runtime() {
        let root = unique_test_root("local_provider_tokio_runtime");
        setup_test_runtime(root.clone());
        let runtime = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("build Tokio runtime");
        runtime.block_on(async {
            let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
            let provider_id = local_provider(&manager);
            let providers = manager.getProviderProfiles().expect("provider profiles");
            assert!(providers.iter().any(|provider| provider.id == provider_id));
        });
        fs::remove_dir_all(root).expect("remove model config test root");
    }

    #[test]
    fn create_local_provider_with_empty_endpoint() {
        let root = unique_test_root("create_local_provider_with_empty_endpoint");
        setup_test_runtime(root.clone());
        {
            let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
            // A fresh install lists no local models until the user adds the provider.
            assert!(manager
                .getProviderProfiles()
                .expect("provider profiles")
                .iter()
                .all(|provider| provider.providerType != ApiProviderType::LOCAL_MODEL));
            let provider_id = manager
                .createProvider(
                    "Additional Local Models".to_string(),
                    ApiProviderType::LOCAL_MODEL.name().to_string(),
                    String::new(),
                )
                .expect("create local provider");

            let provider = manager
                .getProviderProfile(&provider_id)
                .expect("created local provider");
            assert_eq!(provider.providerType, ApiProviderType::LOCAL_MODEL);
            assert!(provider.endpoint.is_empty());
            let ids = manager.getProviderIds().expect("provider ids");
            assert!(ids.contains(&provider_id));

        }
        fs::remove_dir_all(root).expect("remove model config test root");
    }

    #[test]
    fn delete_and_recreate_local_provider() {
        let root = unique_test_root("delete_and_recreate_local_provider");
        setup_test_runtime(root.clone());
        {
            let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
            let original_id = local_provider(&manager);
            manager
                .deleteProvider(&original_id)
                .expect("delete first local provider");
            assert!(matches!(
                manager.getProviderProfile(&original_id),
                Err(ModelConfigError::ProviderNotFound(_))
            ));

            let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
            assert!(!manager
                .getProviderIds()
                .expect("provider ids after reload")
                .contains(&original_id));
            let provider_id = manager
                .createProvider(
                    "Local Models".to_string(),
                    ApiProviderType::LOCAL_MODEL.name().to_string(),
                    String::new(),
                )
                .expect("recreate local provider");
            let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
            let provider = manager
                .getProviderProfile(&provider_id)
                .expect("recreated local provider after reload");
            assert_eq!(provider.name, "Local Models");
            assert_eq!(provider.providerType, ApiProviderType::LOCAL_MODEL);
            manager
                .deleteProvider(&provider_id)
                .expect("delete recreated local provider");
            assert!(!manager
                .getProviderIds()
                .expect("provider ids after deletion")
                .contains(&provider_id));
            assert!(matches!(
                manager.getProviderProfile(&provider_id),
                Err(ModelConfigError::ProviderNotFound(_))
            ));

        }
        fs::remove_dir_all(root).expect("remove model config test root");
    }

    /// Verifies concurrent requests retain affinity and stale drafts preserve fault-driven selection.
    #[test]
    fn api_key_pool_reservations_are_atomic_and_survive_editor_save() {
        use operit_model::ApiKeyInfo::ApiKeyInfo;
        let root = unique_test_root("api_key_pool_atomic");
        setup_test_runtime(root.clone());
        let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
        let id = ModelConfigManager::DEFAULT_PROVIDER_ID;
        let mut provider = manager.getProviderProfile(id).unwrap();
        provider.useMultipleApiKeys = true;
        provider.apiKeyPool = (0..3).map(|i| ApiKeyInfo::new(i.to_string(), format!("fixture-{i}"))).collect();
        let stale_editor = manager.updateProviderProfile(provider).unwrap();
        let workers: Vec<_> = (0..12).map(|_| {
            let manager = manager.clone();
            std::thread::spawn(move || manager.reserveProviderApiKey(id).unwrap())
        }).collect();
        let mut keys: Vec<_> = workers.into_iter().map(|worker| worker.join().unwrap()).collect();
        keys.sort();
        assert!(keys.iter().all(|key| key == "fixture-0"));
        manager.reportProviderApiKey(id, "fixture-0", 0, super::ApiKeyOutcome::Authentication).unwrap();
        assert_eq!(manager.reserveProviderApiKey(id).unwrap(), "fixture-1");
        manager.updateProviderProfile(stale_editor).unwrap();
        let saved = manager.getProviderProfile(id).unwrap();
        assert_eq!(saved.currentKeyIndex, 1);
        assert_eq!(saved.apiKeyPool.iter().map(|key| key.usageCount).sum::<i64>(), 13);
        assert_eq!(manager.reserveProviderApiKey(id).unwrap(), "fixture-1");
        manager.reportProviderApiKey(id, "fixture-0", 0, super::ApiKeyOutcome::Success).unwrap();
        assert_eq!(manager.reserveProviderApiKey(id).unwrap(), "fixture-1");
        let mut edited = manager.getProviderProfile(id).unwrap();
        edited.apiKeyPool[2].isEnabled = false;
        edited.apiKeyPool.insert(0, ApiKeyInfo::new("new".into(), "fixture-new".into()));
        manager.updateProviderProfile(edited).unwrap();
        let another_manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
        assert_eq!(another_manager.reserveProviderApiKey(id).unwrap(), "fixture-1");
        assert_eq!(another_manager.getProviderProfile(id).unwrap().currentKeyIndex, 2);
        another_manager.reportProviderApiKey(id, "fixture-1", 0, super::ApiKeyOutcome::Authentication).unwrap();
        assert_eq!(manager.reserveProviderApiKey(id).unwrap(), "fixture-new");
        assert_eq!(manager.getProviderProfile(id).unwrap().apiKeyPool[1].errorCount, 1);
    }

    #[test]
    fn provider_model_update_keeps_existing_api_key() {
        let root = unique_test_root("provider_internal_update_keeps_latest_api_key");
        setup_test_runtime(root.clone());
        let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());

        let mut provider = manager
            .getProviderProfile(ModelConfigManager::DEFAULT_PROVIDER_ID)
            .expect("default provider");
        provider.apiKey = "sk-latest".to_string();
        manager
            .updateProviderProfile(provider)
            .expect("update api key");

        manager
            .createProviderModel(
                ModelConfigManager::DEFAULT_PROVIDER_ID,
                "provider-model-update-test".to_string(),
            )
            .expect("create provider model");

        let provider = manager
            .getProviderProfile(ModelConfigManager::DEFAULT_PROVIDER_ID)
            .expect("provider after model update");
        assert_eq!(provider.apiKey, "sk-latest");

        let _ = fs::remove_dir_all(root);
    }

    /// Restores only explicitly retired provider types and rejects unknown types with an item index.
    #[test]
    fn import_all_providers_normalizes_retired_types_only() {
        let root = unique_test_root("import_retired_provider");
        setup_test_runtime(root.clone());
        let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
        let mut provider = manager.getProviderProfile(ModelConfigManager::DEFAULT_PROVIDER_ID).unwrap();
        provider.id = "restored-iflow".into();
        let mut backup = serde_json::to_value(vec![provider]).unwrap();
        backup[0]["providerType"] = serde_json::json!("IFLOW");
        backup[0]["providerTypeId"] = serde_json::json!("IFLOW");
        assert_eq!(manager.importAllProvidersFromBackupContent(&backup.to_string()).unwrap().new, 1);
        assert_eq!(manager.getProviderProfile("restored-iflow").unwrap().providerType, ApiProviderType::OTHER);
        backup[0]["providerType"] = serde_json::json!("UNKNOWN_PROVIDER");
        assert!(manager.importAllProvidersFromBackupContent(&backup.to_string()).unwrap_err().contains("第 1 项"));
        let _ = fs::remove_dir_all(root);
    }

    /// Verifies exported provider JSON restores a new provider with its API key.
    #[test]
    fn import_all_providers_from_backup_content_restores_provider() {
        use operit_model::ModelConfigData::{ModelSummarySettings, ProviderProfile};
        let root = unique_test_root("import_all_providers_from_backup_content_restores_provider");
        setup_test_runtime(root.clone());
        let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
        let mut provider = manager
            .getProviderProfile(ModelConfigManager::DEFAULT_PROVIDER_ID)
            .expect("default provider");
        provider.id = "restored_provider".to_string();
        provider.name = "Restored provider".to_string();
        provider.apiKey = "sk-restored".to_string();
        let mut backup = serde_json::to_value(vec![provider]).expect("serialize backup");
        backup[0]["models"][0]["summary"] = serde_json::json!({
            "enableSummary": false, "summaryTokenThreshold": 0.92,
            "enableSummaryByMessageCount": true, "summaryMessageCountThreshold": 1
        });
        let backup = backup.to_string();

        let result = manager
            .importAllProvidersFromBackupContent(&backup)
            .expect("import model configuration backup");

        assert_eq!(result.new, 1);
        assert_eq!(result.updated, 0);
        assert_eq!(result.skipped, 0);
        assert_eq!(result.total, 1);
        assert_eq!(
            manager
                .getProviderProfile("restored_provider")
                .expect("restored provider")
                .apiKey,
            "sk-restored"
        );
        let restored = manager.getProviderProfile("restored_provider").unwrap();
        assert_eq!(
            serde_json::to_value(&restored.models[0].summary).unwrap(),
            serde_json::to_value(ModelSummarySettings {
                enableSummary: false,
                summaryTokenThreshold: 0.92,
            }).unwrap()
        );
        let exported: Vec<ProviderProfile> = serde_json::from_str(
            &manager.exportAllProviders().expect("export imported settings")
        ).unwrap();
        let exported = exported.iter().find(|provider| provider.id == "restored_provider").unwrap();
        assert_eq!(exported.models[0].summary, restored.models[0].summary);

        let _ = fs::remove_dir_all(root);
    }

    /// Resolves backup and target name collisions without changing provider data or reimport identities.
    #[test]
    fn import_all_providers_assigns_numeric_suffixes_to_duplicate_names() {
        let root = unique_test_root("import_provider_name_collisions");
        setup_test_runtime(root.clone());
        let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
        let template = manager.getProviderProfile(ModelConfigManager::DEFAULT_PROVIDER_ID).unwrap();
        let retainedId = manager.createProvider(
            "Shared".to_string(), "OPENAI".to_string(), "https://retained.invalid/v1".to_string(),
        ).unwrap();
        manager.createProvider(
            "Shared1".to_string(), "OPENAI".to_string(), "https://retained.invalid/v1".to_string(),
        ).unwrap();
        let retainedBefore = serde_json::to_value(manager.getProviderProfile(&retainedId).unwrap()).unwrap();
        let mut providers = Vec::new();
        for (id, name) in [
            ("import-a", "Shared"),
            ("import-b", " Shared "),
            ("import-c", "Shared2"),
            ("import-d", "Untouched"),
            ("import-e", "Untouched"),
        ] {
            let mut provider = template.clone();
            provider.id = id.to_string();
            provider.name = name.to_string();
            provider.apiKey = format!("secret-{id}");
            providers.push(provider);
        }
        let backup = serde_json::to_string(&providers).unwrap();
        let result = manager.importAllProvidersFromBackupContent(&backup).unwrap();
        assert_eq!((result.new, result.updated, result.skipped, result.total), (5, 0, 0, 5));
        for (source, expectedName) in providers.iter().zip(["Shared3", "Shared4", "Shared2", "Untouched", "Untouched1"]) {
            let imported = manager.getProviderProfile(&source.id).unwrap();
            let mut expected = source.clone();
            expected.name = expectedName.to_string();
            assert_eq!(serde_json::to_value(&imported).unwrap(), serde_json::to_value(&expected).unwrap());
        }
        assert_eq!(serde_json::to_value(manager.getProviderProfile(&retainedId).unwrap()).unwrap(), retainedBefore);
        let beforeReimport = manager.exportAllProviders().unwrap();
        let result = manager.importAllProvidersFromBackupContent(&backup).unwrap();
        assert_eq!((result.new, result.updated, result.skipped, result.total), (0, 5, 0, 5));
        assert_eq!(manager.exportAllProviders().unwrap(), beforeReimport);
    }

    /// Keeps identity collisions invalid even when duplicate display names can be renamed.
    #[test]
    fn import_all_providers_rejects_duplicate_ids_before_writing() {
        let root = unique_test_root("import_provider_duplicate_ids");
        setup_test_runtime(root.clone());
        let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
        let provider = manager.getProviderProfile(ModelConfigManager::DEFAULT_PROVIDER_ID).unwrap();
        let beforeImport = manager.exportAllProviders().unwrap();
        let backup = serde_json::to_string(&vec![provider.clone(), provider]).unwrap();
        assert!(manager.importAllProvidersFromBackupContent(&backup).unwrap_err().starts_with("模型配置备份包含重复 ID："));
        assert_eq!(manager.exportAllProviders().unwrap(), beforeImport);
    }

    /// Verifies provider UUID allocation and rejects an occupied display name.
    #[test]
    fn create_provider_rejects_duplicate_name() {
        let root = unique_test_root("create_provider_rejects_duplicate_name");
        setup_test_runtime(root.clone());
        let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());

        let providerId = manager
            .createProvider(
                "Same provider name".to_string(),
                "OPENAI".to_string(),
                "https://api.openai.com/v1".to_string(),
            )
            .expect("first provider with this name");
        assert!(uuid::Uuid::parse_str(&providerId).is_ok());
        let error = manager
            .createProvider(
                "Same provider name".to_string(),
                "OPENAI".to_string(),
                "https://api.openai.com/v1".to_string(),
            )
            .expect_err("duplicate provider name should be rejected");
        assert!(matches!(
            error,
            ModelConfigError::ProviderNameAlreadyExists(name) if name == "Same provider name"
        ));

        let _ = fs::remove_dir_all(root);
    }

    /// Verifies renaming a provider onto an occupied name is rejected.
    #[test]
    fn update_provider_profile_rejects_duplicate_name() {
        let root = unique_test_root("update_provider_profile_rejects_duplicate_name");
        setup_test_runtime(root.clone());
        let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());

        let providerId = manager
            .createProvider(
                "First provider".to_string(),
                "OPENAI".to_string(),
                "https://api.openai.com/v1".to_string(),
            )
            .expect("first provider");
        manager
            .createProvider(
                "Second provider".to_string(),
                "OPENAI".to_string(),
                "https://api.openai.com/v1".to_string(),
            )
            .expect("second provider");

        let mut provider = manager
            .getProviderProfile(&providerId)
            .expect("created provider");
        provider.name = "Second provider".to_string();
        let error = manager
            .updateProviderProfile(provider)
            .expect_err("duplicate provider name should be rejected");
        assert!(matches!(
            error,
            ModelConfigError::ProviderNameAlreadyExists(name) if name == "Second provider"
        ));

        let _ = fs::remove_dir_all(root);
    }

    /// Applies catalog context defaults and enables tools for manually entered unknown models.
    #[test]
    fn new_model_defaults_apply_to_manual_models() {
        let root = unique_test_root("new_model_defaults_manual");
        setup_test_runtime(root);
        let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
        let providerId = manager
            .createProvider(
                "Codex defaults".into(),
                "OPENAI_CODEX".into(),
                "https://chatgpt.com/backend-api/codex/responses".into(),
            )
            .unwrap();
        for (modelId, expectedThreshold) in [
            ("gpt-5.3-codex-spark", 0.85),
            ("gpt-5.4", 0.28),
            ("unknown-manual-model", 0.85),
        ] {
            manager
                .createProviderModel(&providerId, modelId.into())
                .unwrap();
            let resolved = manager
                .getResolvedModelConfig(&providerId, modelId)
                .unwrap();
            assert!((resolved.summary.summaryTokenThreshold - expectedThreshold).abs() < 1e-6);
            assert!(resolved.summary.enableSummary);
            assert!(resolved.capabilities.toolCall);
            assert!(resolved.request.supportsStructuredTools);
            let profile = manager.getModelProfile(&providerId, modelId).unwrap();
            assert_eq!(
                profile.capabilitiesOverride.toolCall,
                (modelId == "unknown-manual-model").then_some(true)
            );
        }
    }

    /// Covers context boundaries, whole-percent rounding, and explicit provider tool capabilities.
    #[test]
    fn new_model_defaults_apply_to_available_models() {
        use operit_model::ModelConfigData::{ModelCapabilities, ModelContextSpec, ModelListedSpec};
        let root = unique_test_root("new_model_defaults_available");
        setup_test_runtime(root);
        let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
        let providerId = ModelConfigManager::DEFAULT_PROVIDER_ID;
        for (index, (context, expectedThreshold)) in [
            (128_000, 0.85),
            (300_000, 0.85),
            (301_000, 0.99),
            (400_000, 0.75),
            (1_000_000, 0.30),
            (1_048_576, 0.28),
            (2_000_000, 0.15),
        ]
        .into_iter()
        .enumerate()
        {
            let modelId = format!("unknown-listed-model-{index}");
            manager
                .addProviderModelFromAvailable(
                    providerId,
                    available_model(
                        &modelId,
                        Some(ModelListedSpec {
                            context: Some(ModelContextSpec {
                                maxContextTokens: context,
                            }),
                            ..ModelListedSpec::default()
                        }),
                    ),
                )
                .unwrap();
            let resolved = manager
                .getResolvedModelConfig(providerId, &modelId)
                .unwrap();
            assert!((resolved.summary.summaryTokenThreshold - expectedThreshold).abs() < 1e-6);
            assert!(resolved.capabilities.toolCall);
            assert!(resolved.request.supportsStructuredTools);
        }
        manager
            .addProviderModelFromAvailable(
                providerId,
                available_model(
                    "explicitly-no-tools",
                    Some(ModelListedSpec {
                        capabilities: Some(ModelCapabilities::default()),
                        supportsStructuredTools: Some(false),
                        ..ModelListedSpec::default()
                    }),
                ),
            )
            .unwrap();
        let resolved = manager
            .getResolvedModelConfig(providerId, "explicitly-no-tools")
            .unwrap();
        assert!(!resolved.capabilities.toolCall);
        assert!(!resolved.request.supportsStructuredTools);
        let profile = manager
            .getModelProfile(providerId, "explicitly-no-tools")
            .unwrap();
        assert!(profile.capabilitiesOverride.isEmpty());
        assert_eq!(profile.requestOverride.supportsStructuredTools, None);
    }

    #[test]
    fn create_provider_model_rejects_existing_model_id() {
        let root = unique_test_root("create_provider_model_rejects_existing_model_id");
        setup_test_runtime(root.clone());
        let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());

        let error = manager
            .createProviderModel(
                ModelConfigManager::DEFAULT_PROVIDER_ID,
                ModelConfigManager::DEFAULT_MODEL_ID.to_string(),
            )
            .expect_err("duplicate model id should be rejected");
        assert!(matches!(error, ModelConfigError::ModelAlreadyExists { .. }));

        let provider = manager
            .getProviderProfile(ModelConfigManager::DEFAULT_PROVIDER_ID)
            .expect("default provider");
        let count = provider
            .models
            .iter()
            .filter(|model| model.id == ModelConfigManager::DEFAULT_MODEL_ID)
            .count();
        assert_eq!(count, 1);

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn add_provider_model_from_available_rejects_existing_model_id() {
        let root = unique_test_root("add_provider_model_from_available_rejects_existing_model_id");
        setup_test_runtime(root.clone());
        let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());

        let error = manager
            .addProviderModelFromAvailable(
                ModelConfigManager::DEFAULT_PROVIDER_ID,
                available_model(ModelConfigManager::DEFAULT_MODEL_ID, None),
            )
            .expect_err("duplicate available model id should be rejected");
        assert!(matches!(error, ModelConfigError::ModelAlreadyExists { .. }));

        let provider = manager
            .getProviderProfile(ModelConfigManager::DEFAULT_PROVIDER_ID)
            .expect("default provider");
        let count = provider
            .models
            .iter()
            .filter(|model| model.id == ModelConfigManager::DEFAULT_MODEL_ID)
            .count();
        assert_eq!(count, 1);

        let _ = fs::remove_dir_all(root);
    }

    /// Keeps only the capability values that differ from what the provider list said.
    #[test]
    fn capability_updates_keep_only_values_that_differ_from_inherited() {
        use operit_model::ModelConfigData::{ModelCapabilities, ModelListedSpec};
        let root = unique_test_root("capability_updates_keep_only_differing_values");
        setup_test_runtime(root.clone());
        let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
        let listed = ModelListedSpec {
            capabilities: Some(ModelCapabilities {
                directImage: true,
                toolCall: true,
                ..ModelCapabilities::default()
            }),
            ..ModelListedSpec::default()
        };
        manager
            .addProviderModelFromAvailable(
                ModelConfigManager::DEFAULT_PROVIDER_ID,
                available_model("listed-test-model", Some(listed)),
            )
            .expect("add listed model");

        let model = manager
            .updateCapabilitiesForModel(
                ModelConfigManager::DEFAULT_PROVIDER_ID,
                "listed-test-model",
                ModelCapabilities {
                    directImage: true,
                    toolCall: false,
                    ..ModelCapabilities::default()
                },
            )
            .expect("update capabilities");
        assert_eq!(model.capabilitiesOverride.directImage, None);
        assert_eq!(model.capabilitiesOverride.toolCall, Some(false));

        let resolved = manager
            .getResolvedModelConfig(ModelConfigManager::DEFAULT_PROVIDER_ID, "listed-test-model")
            .expect("resolve listed model");
        assert!(resolved.capabilities.directImage);
        assert!(!resolved.capabilities.toolCall);

        let model = manager
            .clearModelSpecOverrides(ModelConfigManager::DEFAULT_PROVIDER_ID, "listed-test-model")
            .expect("clear overrides");
        assert!(!model.hasSpecOverrides());

        let _ = fs::remove_dir_all(root);
    }

    /// Drops the spec values earlier builds copied from the catalog and keeps the prompt-cache choice.
    #[test]
    fn schema_five_migration_drops_copied_model_specs() {
        use operit_model::ModelConfigData::ProviderProfile;
        use operit_store::PreferencesDataStore::{stringPreferencesKey, CoreNodeStateStore};
        let root = unique_test_root("schema_five_model_specs");
        let host: Arc<dyn RuntimeStorageHost> =
            Arc::new(TestRuntimeStorageHost { root: root.clone() });
        let path = "runtime/config/model-schema-five.preferences.json";
        let provider = ProviderProfile::new(
            "anthropic".into(),
            "Anthropic".into(),
            ApiProviderType::ANTHROPIC,
            "https://api.anthropic.com/v1/messages".into(),
        );
        let mut record = serde_json::to_value(&provider).unwrap();
        record["models"] = serde_json::json!([{
            "id": "claude-sonnet-5",
            "pricingOverride": null,
            "contextOverride": {"maxContextLength": 200.0},
            "capabilitiesOverride": {"directImage": false, "directAudio": false, "directVideo": false, "toolCall": false},
            "builtinToolsOverride": [],
            "requestOverride": {"supportsStructuredTools": false, "enableClaude1hPromptCache": true},
            "parameters": [],
            "summary": serde_json::to_value(
                operit_model::ModelConfigData::ModelSummarySettings::default()
            ).unwrap(),
            "localRuntime": serde_json::to_value(
                operit_model::ModelConfigData::LocalModelRuntimeSettings::default()
            ).unwrap()
        }]);
        let legacy = serde_json::json!({
            "__operit_preferences_schema_version": "5",
            "provider_anthropic": record
        });
        host.writeBytes(path, &serde_json::to_vec(&legacy).unwrap())
            .unwrap();
        let expectedMigrationStep = std::sync::atomic::AtomicU32::new(5);
        let store = CoreNodeStateStore::newWithStorage(host, path).withSchema(
            6,
            move |version, preferences| {
                assert_eq!(
                    version,
                    expectedMigrationStep.load(std::sync::atomic::Ordering::SeqCst),
                    "a version-five file starts at the spec reset"
                );
                expectedMigrationStep.store(version + 1, std::sync::atomic::Ordering::SeqCst);
                ModelConfigManager::migratePreferences(version, preferences)
            },
        );
        let migrated = store.data().unwrap();
        let record = migrated
            .get(&stringPreferencesKey("provider_anthropic"))
            .unwrap();
        let provider: ProviderProfile = serde_json::from_value(record.clone()).unwrap();
        let model = &provider.models[0];
        assert!(!model.hasSpecOverrides());
        assert_eq!(model.requestOverride.enableClaude1hPromptCache, Some(true));
        assert_eq!(store.schemaVersion().unwrap(), 6);
        let _ = fs::remove_dir_all(root);
    }

    /// Context windows saved as decimal kilo-tokens become exact tokens once.
    #[test]
    fn schema_nine_migration_rewrites_context_windows_as_tokens() {
        use operit_model::ModelConfigData::{
            ModelContextSpec, ModelListedSpec, ModelProfile, ProviderProfile,
        };
        use operit_store::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore};
        let root = unique_test_root("schema_nine_context_tokens");
        let host: Arc<dyn RuntimeStorageHost> =
            Arc::new(TestRuntimeStorageHost { root: root.clone() });
        let path = "runtime/config/model-schema-nine.preferences.json";
        let mut model = ModelProfile::new("context-model".into());
        model.contextOverride = Some(ModelContextSpec {
            maxContextTokens: 1_048_576,
        });
        model.listed = Some(ModelListedSpec {
            context: Some(ModelContextSpec {
                maxContextTokens: 4_000,
            }),
            ..ModelListedSpec::default()
        });
        let mut provider = ProviderProfile::new(
            "p".into(),
            "P".into(),
            ApiProviderType::OTHER,
            String::new(),
        );
        provider.models.push(model);
        let mut record = serde_json::to_value(provider).unwrap();
        let model = record["models"][0].as_object_mut().unwrap();
        let to_kilo = |value: &mut serde_json::Value| {
            let context = value.as_object_mut().unwrap();
            let tokens = context
                .remove("maxContextTokens")
                .unwrap()
                .as_i64()
                .unwrap();
            context.insert(
                "maxContextLength".into(),
                serde_json::json!(tokens as f64 / 1000.0),
            );
        };
        to_kilo(model.get_mut("contextOverride").unwrap());
        to_kilo(model.get_mut("listed").unwrap().get_mut("context").unwrap());
        let legacy = serde_json::json!({
            "__operit_preferences_schema_version": "9",
            "provider_p": record
        });
        host.writeBytes(path, &serde_json::to_vec(&legacy).unwrap())
            .unwrap();

        let store = PreferencesDataStore::newWithStorage(host, path)
            .withSchema(10, ModelConfigManager::migratePreferences);
        let migrated = store.data().unwrap();
        let record = migrated.get(&stringPreferencesKey("provider_p")).unwrap();
        assert_eq!(
            record["models"][0]["contextOverride"]["maxContextTokens"],
            serde_json::json!(1_048_576)
        );
        assert!(record["models"][0]["contextOverride"]
            .get("maxContextLength")
            .is_none());
        assert_eq!(
            record["models"][0]["listed"]["context"]["maxContextTokens"],
            serde_json::json!(4_000)
        );
        let provider: ProviderProfile = serde_json::from_value(record.clone()).unwrap();
        assert_eq!(
            provider.models[0]
                .contextOverride
                .as_ref()
                .unwrap()
                .maxContextTokens,
            1_048_576
        );
        assert_eq!(store.schemaVersion().unwrap(), 10);
        let _ = fs::remove_dir_all(root);
    }

    /// Tests the historical summary cleanup independently of later model resets.
    #[test]
    fn schema_seven_migration_removes_retired_summary_controls() {
        use operit_store::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore};
        let root = unique_test_root("schema_seven_summary_controls");
        let host: Arc<dyn RuntimeStorageHost> =
            Arc::new(TestRuntimeStorageHost { root: root.clone() });
        let path = "runtime/config/model-schema-seven.preferences.json";
        let provider = serde_json::json!({
            "id": "custom",
            "apiKey": "preserved-test-key",
            "models": [
                {"id": "enabled", "summary": {
                    "enableSummary": true, "summaryTokenThreshold": 0.92,
                    "enableSummaryByMessageCount": true, "summaryMessageCountThreshold": 1
                }},
                {"id": "disabled", "summary": {
                    "enableSummary": false, "summaryTokenThreshold": 70,
                    "enableSummaryByMessageCount": false, "summaryMessageCountThreshold": 16
                }},
                {"id": "without-summary"}
            ]
        });
        let legacy = serde_json::json!({
            "__operit_preferences_schema_version": "7",
            "provider_custom": provider,
            "provider_unindexed": provider.to_string(),
            "unrelated_preference": "preserved"
        });
        host.writeBytes(path, &serde_json::to_vec(&legacy).unwrap()).unwrap();
        let store = PreferencesDataStore::newWithStorage(host.clone(), path).withSchema(
            8,
            ModelConfigManager::migratePreferences,
        );
        let migrated = store.data().unwrap();
        let mut expected = provider;
        for summary in expected["models"].as_array_mut().unwrap().iter_mut()
            .filter_map(|model| model.get_mut("summary"))
        {
            let summary = summary.as_object_mut().unwrap();
            summary.remove("enableSummaryByMessageCount");
            summary.remove("summaryMessageCountThreshold");
        }
        for key in ["provider_custom", "provider_unindexed"] {
            assert_eq!(migrated.get(&stringPreferencesKey(key)), Some(&expected));
        }
        assert_eq!(
            migrated.get(&stringPreferencesKey("unrelated_preference")),
            Some(&serde_json::json!("preserved"))
        );
        assert_eq!(store.schemaVersion().unwrap(), 8);
        let reopened = PreferencesDataStore::newEncryptedWithStorage(host, path).withMigration(
            8,
            |_, _| panic!("a migrated store must not run migration again"),
        );
        assert_eq!(
            reopened.data().unwrap().get(&stringPreferencesKey("provider_custom")),
            Some(&expected)
        );
        let _ = fs::remove_dir_all(root);
    }

    fn available_model(
        modelId: &str,
        listed: Option<operit_model::ModelConfigData::ModelListedSpec>,
    ) -> operit_model::ModelConfigData::AvailableProviderModel {
        operit_model::ModelConfigData::AvailableProviderModel {
            modelId: modelId.to_string(),
            source: operit_model::ModelConfigData::AvailableProviderModelSource::Remote,
            catalogModelId: None,
            pricing: None,
            context: None,
            capabilities: None,
            builtinTools: Vec::new(),
            request: None,
            listed,
        }
    }

    /// Creates a provider of installed local models, as the user does from New provider.
    fn local_provider(manager: &ModelConfigManager) -> String {
        manager
            .createProvider(
                "Local Models".to_string(),
                ApiProviderType::LOCAL_MODEL.name().to_string(),
                String::new(),
            )
            .expect("create local provider")
    }

    #[test]
    fn thinking_levels_stay_per_model_and_carry_to_unset_models() {
        use operit_model::ModelThinking::{ModelThinkingSpec, ThinkingLevel::*, ThinkingSpecSource};
        let root = unique_test_root("thinking_levels_per_model");
        setup_test_runtime(root.clone());
        {
            let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
            let provider = ModelConfigManager::DEFAULT_PROVIDER_ID;
            let graded = ModelConfigManager::DEFAULT_MODEL_ID;
            let switch = manager
                .createProviderModel(provider, "switch-only".to_string())
                .expect("second model");
            manager
                .setThinkingOverrideForModel(
                    provider,
                    graded,
                    Some(ModelThinkingSpec {
                        supported: true,
                        toggle: true,
                        efforts: vec![Low, High, Max],
                        budget: None,
                    }),
                )
                .expect("describe graded model");
            let described = manager
                .setThinkingOverrideForModel(provider, &switch, Some(ModelThinkingSpec::switchable()))
                .expect("describe switch-only model");
            assert_eq!(described.source, ThinkingSpecSource::Declared);

            // Nothing set yet: no thinking.
            let fresh = manager.getThinkingSettingsForModel(provider, graded).unwrap();
            assert_eq!(
                fresh.levels.iter().map(|option| option.level).collect::<Vec<_>>(),
                vec![Off, Low, High, Max]
            );
            assert_eq!((fresh.current, fresh.chosen), (Some(Off), false));

            // A level set on one model carries to a model never set, as its nearest level.
            let graded_high = manager
                .setThinkingLevelForModel(provider, graded, High)
                .expect("set high");
            assert_eq!((graded_high.current, graded_high.chosen), (Some(High), true));
            let carried = manager.getThinkingSettingsForModel(provider, &switch).unwrap();
            assert_eq!((carried.current, carried.chosen), (Some(Enabled), false));

            // A level set on the second model stays there and leaves the first alone.
            manager
                .setThinkingLevelForModel(provider, &switch, Off)
                .expect("turn off");
            assert_eq!(
                manager
                    .getResolvedModelConfig(provider, &switch)
                    .unwrap()
                    .thinkingLevel,
                Some(Off)
            );
            assert_eq!(
                manager
                    .getResolvedModelConfig(provider, graded)
                    .unwrap()
                    .thinkingLevel,
                Some(High)
            );

            // A level the model does not offer is refused.
            assert!(matches!(
                manager.setThinkingLevelForModel(provider, graded, Medium),
                Err(ModelConfigError::InvalidThinkingLevel(_))
            ));

            // Clearing the description leaves a model the catalog does not know without levels.
            let cleared = manager
                .setThinkingOverrideForModel(provider, &switch, None)
                .expect("clear description");
            assert!(cleared.levels.is_empty());
            assert_eq!(cleared.current, None);
        }
        fs::remove_dir_all(root).expect("remove model config test root");
    }

    #[test]
    fn local_models_switch_thinking_on_and_off() {
        use operit_model::ModelConfigData::{ModelProfile, ProviderProfile};
        use operit_model::ModelThinking::{ThinkingLevel::*, ThinkingSpecSource};
        let provider = ProviderProfile::new(
            "local".to_string(),
            "Local Models".to_string(),
            ApiProviderType::LOCAL_MODEL,
            String::new(),
        );
        let model = ModelProfile::new("qwen3@v1".to_string());
        let thinking = ModelConfigManager::resolvedThinking(&provider, &model).unwrap();
        assert_eq!(thinking.source, ThinkingSpecSource::LocalRuntime);
        assert_eq!(
            ModelConfigManager::thinkingLevels(&provider, &model, &thinking.spec)
                .iter()
                .map(|option| option.level)
                .collect::<Vec<_>>(),
            vec![Off, Enabled]
        );
    }

    #[test]
    fn sync_provider_models_replaces_stale_keeps_custom_and_preserves_overrides() {
        use operit_model::ModelConfigData::{ModelContextSpec, ModelListedSpec, ModelProfile};
        use operit_model::ModelThinking::ThinkingLevel;

        let root = unique_test_root("sync_replaces_stale_keeps_custom");
        setup_test_runtime(root.clone());
        {
            let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
            let providerId = manager
                .createProvider(
                    "Sync Test Provider".to_string(),
                    ApiProviderType::OPENAI.name().to_string(),
                    "https://api.openai.com/v1/chat/completions".to_string(),
                )
                .expect("create provider");

            let mut legacyValue = serde_json::to_value(ModelProfile::new(
                "legacy-no-custom-field".to_string(),
            ))
            .expect("serialize legacy model");
            legacyValue.as_object_mut().unwrap().remove("custom");
            let legacyNoCustomField: ModelProfile = serde_json::from_value(legacyValue)
                .expect("deserialize legacy model without custom field");
            assert!(!legacyNoCustomField.custom);

            let mut keptModel = ModelProfile::new("gpt-kept".to_string());
            keptModel.thinkingLevel = Some(ThinkingLevel::High);
            keptModel.capabilitiesOverride.toolCall = Some(false);

            manager
                .updateProviderInternal(&providerId, |mut provider| {
                    provider.models = vec![
                        ModelProfile::new("legacy-stale".to_string()),
                        legacyNoCustomField,
                        keptModel.clone(),
                    ];
                    provider
                })
                .expect("seed non-custom models");

            manager
                .createProviderModel(&providerId, "user-custom-1".to_string())
                .expect("create first custom model");
            manager
                .createProviderModel(&providerId, "user-custom-listed".to_string())
                .expect("create second custom model");

            manager
                .connectionTestDataStore
                .setTypedEntry(
                    &ModelConfigManager::connectionTestKey(&providerId, "legacy-stale"),
                    &serde_json::json!({"stale": true}),
                )
                .expect("seed stale test record");
            manager
                .connectionTestDataStore
                .setTypedEntry(
                    &ModelConfigManager::connectionTestKey(&providerId, "gpt-kept"),
                    &serde_json::json!({"kept": true}),
                )
                .expect("seed kept test record");

            let keptListed = ModelListedSpec {
                context: Some(ModelContextSpec {
                    maxContextTokens: 128_000,
                }),
                name: Some("GPT Kept".to_string()),
                ..ModelListedSpec::default()
            };
            let newListed = ModelListedSpec {
                context: Some(ModelContextSpec {
                    maxContextTokens: 256_000,
                }),
                name: Some("GPT New".to_string()),
                ..ModelListedSpec::default()
            };
            let customListed = ModelListedSpec {
                context: Some(ModelContextSpec {
                    maxContextTokens: 64_000,
                }),
                ..ModelListedSpec::default()
            };

            let result = manager
                .syncProviderModelsWithFetched(
                    &providerId,
                    vec![
                        available_model("gpt-kept", Some(keptListed.clone())),
                        available_model("gpt-new", Some(newListed.clone())),
                        available_model("user-custom-listed", Some(customListed.clone())),
                    ],
                )
                .expect("sync provider models");

            assert_eq!(result.addedCount, 1);
            assert_eq!(result.removedCount, 2);
            assert_eq!(result.keptCustomCount, 2);
            assert_eq!(result.totalCount, 4);
            assert!(result.bindingAdjustments.is_empty());

            let updated = manager.getProviderProfile(&providerId).expect("updated provider");
            let ids: Vec<&str> = updated.models.iter().map(|m| m.id.as_str()).collect();
            assert_eq!(
                ids,
                vec!["user-custom-1", "user-custom-listed", "gpt-kept", "gpt-new"]
            );

            assert!(updated.models[0].custom);
            assert!(updated.models[1].custom);
            assert_eq!(updated.models[1].listed, Some(customListed));

            assert!(!updated.models[2].custom);
            assert_eq!(updated.models[2].thinkingLevel, Some(ThinkingLevel::High));
            assert_eq!(updated.models[2].capabilitiesOverride.toolCall, Some(false));
            assert_eq!(updated.models[2].listed, Some(keptListed));

            assert!(!updated.models[3].custom);
            assert_eq!(updated.models[3].listed, Some(newListed));

            // the names the provider's list gave ride along to the summaries the UI lists
            let named: Vec<(&str, Option<&str>)> = manager
                .getAllModelSummaries()
                .expect("summaries")
                .iter()
                .filter(|summary| summary.providerId == providerId)
                .map(|summary| (summary.modelId.as_str(), summary.listedName.as_deref()))
                .collect();
            assert!(named.contains(&("gpt-kept", Some("GPT Kept"))), "{named:?}");
            assert!(named.contains(&("gpt-new", Some("GPT New"))), "{named:?}");
            assert!(named.contains(&("user-custom-1", None)), "{named:?}");

            let storedEntries: Vec<String> = manager
                .connectionTestDataStore
                .typedEntries::<serde_json::Value>()
                .expect("read test entries")
                .into_iter()
                .map(|(key, _)| key)
                .collect();
            assert!(!storedEntries.contains(&ModelConfigManager::connectionTestKey(&providerId, "legacy-stale")));
            assert!(storedEntries.contains(&ModelConfigManager::connectionTestKey(&providerId, "gpt-kept")));
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn sync_provider_models_reconciles_chat_and_function_bindings() {
        use operit_model::FunctionType::FunctionType;
        use operit_model::ModelConfigData::ModelProfile;

        let root = unique_test_root("sync_reconciles_bindings");
        setup_test_runtime(root.clone());
        {
            let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
            let functional = FunctionalConfigManager::forModelConfig(manager.clone());
            let providerId = manager
                .createProvider(
                    "Binding Sync Provider".to_string(),
                    ApiProviderType::OPENAI.name().to_string(),
                    "https://api.openai.com/v1/chat/completions".to_string(),
                )
                .expect("create provider");

            manager
                .updateProviderInternal(&providerId, |mut provider| {
                    provider.models = vec![
                        ModelProfile::new("old-chat".to_string()),
                        ModelProfile::new("old-summary".to_string()),
                        ModelProfile::new("autoglm-vision".to_string()),
                        ModelProfile::new("kept-chat".to_string()),
                    ];
                    provider
                })
                .expect("seed models");

            functional
                .setModelForFunction(
                    FunctionType::CHAT,
                    providerId.clone(),
                    "old-chat".to_string(),
                )
                .expect("bind chat");
            functional
                .setFunctionFollowChat(FunctionType::MEMORY)
                .expect("memory follows chat");
            functional
                .setModelForFunction(
                    FunctionType::SUMMARY,
                    providerId.clone(),
                    "old-summary".to_string(),
                )
                .expect("bind summary");

            let result = manager
                .syncProviderModelsWithFetched(
                    &providerId,
                    vec![
                        available_model("autoglm-vision", None),
                        available_model("kept-chat", None),
                    ],
                )
                .expect("sync remaining models");

            assert_eq!(result.removedCount, 2);
            assert_eq!(result.totalCount, 2);

            let chatBinding = functional
                .getModelBindingForFunction(FunctionType::CHAT)
                .expect("chat binding");
            assert_eq!(chatBinding.modelId, "kept-chat");

            let memoryBinding = functional
                .getModelBindingForFunction(FunctionType::MEMORY)
                .expect("memory binding");
            assert_eq!(memoryBinding.modelId, "kept-chat");

            let summaryBinding = functional
                .getModelBindingForFunction(FunctionType::SUMMARY)
                .expect("summary binding");
            assert_eq!(summaryBinding.modelId, "autoglm-vision");

            assert!(result.bindingAdjustments.iter().any(|item| {
                item.functionType == FunctionType::CHAT
                    && item.previousModelId == "old-chat"
                    && item.newModelId.as_deref() == Some("kept-chat")
            }));
            assert!(result.bindingAdjustments.iter().any(|item| {
                item.functionType == FunctionType::SUMMARY
                    && item.previousModelId == "old-summary"
                    && item.newModelId.as_deref() == Some("autoglm-vision")
            }));

            let emptyResult = manager
                .syncProviderModelsWithFetched(&providerId, Vec::new())
                .expect("sync empty models");
            assert_eq!(emptyResult.totalCount, 0);
            assert_eq!(emptyResult.removedCount, 2);
            assert!(emptyResult
                .bindingAdjustments
                .iter()
                .all(|item| item.newModelId.is_none()));
        }
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn sync_provider_models_handles_fixed_codex_and_rejects_unsupported() {
        let root = unique_test_root("sync_codex_and_rejects_unsupported");
        setup_test_runtime(root.clone());
        {
            let manager = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
            let localId = local_provider(&manager);
            assert!(matches!(
                manager.syncProviderModels(&localId),
                Err(ModelConfigError::ModelListFetch(_))
            ));

            let baiduId = manager
                .createProvider(
                    "Baidu Provider".to_string(),
                    ApiProviderType::BAIDU.name().to_string(),
                    "https://aip.baidubce.com/rpc/2.0/ai_custom/v1/wenxinworkshop/chat/completions".to_string(),
                )
                .expect("create baidu provider");
            assert!(matches!(
                manager.syncProviderModels(&baiduId),
                Err(ModelConfigError::ModelListFetch(_))
            ));

            let codexId = manager
                .createProvider(
                    "Codex Provider".to_string(),
                    ApiProviderType::OPENAI_CODEX.name().to_string(),
                    "https://chatgpt.com/backend-api/codex/responses".to_string(),
                )
                .expect("create codex provider");
            manager
                .createProviderModel(&codexId, "custom-codex".to_string())
                .expect("create custom codex model");

            let syncResult = manager
                .syncProviderModels(&codexId)
                .expect("sync fixed codex catalog");
            assert!(syncResult.addedCount > 0);
            assert_eq!(syncResult.keptCustomCount, 1);

            let codex = manager.getProviderProfile(&codexId).expect("codex profile");
            assert!(codex.models.iter().any(|m| m.id == "custom-codex" && m.custom));
            assert!(codex.models.iter().any(|m| !m.custom));

            let pooled = manager
                .addProviderAccount(&codexId, "first-account".to_string())
                .expect("add first account");
            assert!(pooled.useMultipleApiKeys);
            let pooled = manager
                .addProviderAccount(&codexId, "second-account".to_string())
                .expect("add second account");
            assert_eq!(pooled.apiKeyPool.len(), 2);
            assert_eq!(pooled.apiKeyPool[0].key, "first-account");
            assert_eq!(pooled.apiKeyPool[1].key, "second-account");
            assert!(matches!(
                manager.addProviderAccount(&codexId, "second-account".to_string()),
                Err(ModelConfigError::ApiKeyPool(_))
            ));
            assert!(matches!(
                manager.addProviderAccount(&codexId, "  ".to_string()),
                Err(ModelConfigError::ApiKeyPool(_))
            ));
        }
        let _ = fs::remove_dir_all(root);
    }

    fn unique_test_root(name: &str) -> std::path::PathBuf {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("system time")
            .as_nanos();
        std::env::temp_dir().join(format!("operit_model_config_test_{name}_{now}"))
    }

    /// Seeds a downloaded catalog so configuration tests never depend on network access.
    fn setup_test_runtime(root: PathBuf) {
        let catalogDir = root.join(
            operit_util::RuntimeStorageLayout::RUNTIME_MODELS_DEV_CACHE_DIR_PATH,
        );
        fs::create_dir_all(&catalogDir).unwrap();
        fs::write(catalogDir.join("api.json"), br#"{"fixture":{"models":{}}}"#).unwrap();
        fs::write(catalogDir.join("models.json"), b"{}").unwrap();
        fs::write(catalogDir.join("downloaded.json"), br#"{"updatedAt":1}"#).unwrap();

        setDefaultRuntimeStorageHost(Arc::new(TestRuntimeStorageHost { root }));
    }

    struct TestRuntimeStorageHost {
        root: PathBuf,
    }

    impl TestRuntimeStorageHost {
        fn resolve(&self, path: &str) -> HostResult<PathBuf> {
            let path = Path::new(path);
            if path.is_absolute() {
                return Err(HostError::new(format!(
                    "runtime storage path must be relative: {}",
                    path.display()
                )));
            }
            let mut resolved = self.root.clone();
            for component in path.components() {
                match component {
                    Component::Normal(segment) => resolved.push(segment),
                    Component::CurDir => {}
                    _ => {
                        return Err(HostError::new(format!(
                            "invalid runtime storage path: {}",
                            path.display()
                        )));
                    }
                }
            }
            Ok(resolved)
        }
    }

    impl RuntimeStorageHost for TestRuntimeStorageHost {
        fn openTransactionDatabase(&self, path: &str) -> HostResult<Box<dyn operit_host_api::RuntimeSqliteConnection>> {
            operit_host_native_storage::NativeRuntimeStorageHost::new(self.root.join("runtime"), self.root.join(WORKSPACE_DIR_PATH))
                .openTransactionDatabase(path)
        }

        /// Flushes the existing test file through its backing filesystem.
        fn flushFile(&self, path: &str) -> operit_host_api::HostResult<()> {
            std::fs::OpenOptions::new().write(true).open(self.resolve(path)?)?.sync_all()?;
            Ok(())
        }

        /// Returns the temporary runtime root.
        fn runtimeRootDir(&self) -> Option<PathBuf> {
            Some(self.root.join("runtime"))
        }

        /// Returns the temporary workspace collection root.
        fn workspaceRootDir(&self) -> Option<PathBuf> {
            Some(self.root.join(WORKSPACE_DIR_PATH))
        }

        fn readBytes(&self, path: &str) -> HostResult<Vec<u8>> {
            Ok(fs::read(self.resolve(path)?)?)
        }

        /// Atomically publishes one complete in-memory test entry.
        fn writeBytesAtomically(&self, path: &str, content: &[u8]) -> operit_host_api::HostResult<()> {
            self.writeBytes(path, content)
        }

        fn writeBytes(&self, path: &str, content: &[u8]) -> HostResult<()> {
            let path = self.resolve(path)?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(path, content)?;
            Ok(())
        }

        /// Appends bytes to the temporary runtime root.
        fn appendBytes(&self, path: &str, content: &[u8]) -> HostResult<()> {
            let path = self.resolve(path)?;
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut file = fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)?;
            std::io::Write::write_all(&mut file, content)?;
            Ok(())
        }

        fn delete(&self, path: &str, recursive: bool) -> HostResult<()> {
            let path = self.resolve(path)?;
            if !path.exists() {
                return Ok(());
            }
            if path.is_dir() {
                if recursive {
                    fs::remove_dir_all(path)?;
                } else {
                    fs::remove_dir(path)?;
                }
            } else {
                fs::remove_file(path)?;
            }
            Ok(())
        }

        fn exists(&self, path: &str) -> HostResult<bool> {
            Ok(self.resolve(path)?.exists())
        }

        fn list(&self, prefix: &str) -> HostResult<Vec<RuntimeStorageEntry>> {
            let root = self.resolve(prefix)?;
            if !root.exists() {
                return Ok(Vec::new());
            }
            let mut entries = Vec::new();
            for entry in fs::read_dir(root)? {
                let entry = entry?;
                let metadata = entry.metadata()?;
                entries.push(RuntimeStorageEntry {
                    path: entry.path().to_string_lossy().replace('\\', "/"),
                    isDirectory: metadata.is_dir(),
                    size: metadata.len() as i64,
                });
            }
            Ok(entries)
        }
    }
}
