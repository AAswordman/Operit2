#![allow(non_snake_case)]

use operit_host_api::TimeUtils::currentTimeMillis;
use operit_local_models::LocalEngineManifest::LocalPlatformTarget;
use operit_local_models::LocalModelManifest::LocalModelKind;
use operit_local_models::LocalModelRegistryStore::LocalModelRegistryStore;
use operit_model::SttCatalog::SttCatalog;
use operit_model::SttConfig::{
    AvailableSttModel, SttConfig, SttHttpHeader, SttProviderCatalogEntry, SttProviderType,
};
use operit_store::PreferencesDataStore::{
    stringPreferencesKey, Flow, Preferences, PreferencesDataStore, PreferencesDataStoreError,
};
use operit_store::RuntimeStorePaths::RuntimeStorePaths;
use uuid::Uuid;

#[derive(Clone)]
/// Stores speech-to-text provider profiles and the current provider selection.
pub struct SttConfigManager {
    paths: RuntimeStorePaths,
    dataStore: PreferencesDataStore,
    storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
}

impl SttConfigManager {
    /// Opens this owner's versioned store through the supplied runtime storage host.
    pub(crate) fn preferenceStore(
        storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
        path: impl Into<String>,
    ) -> PreferencesDataStore {
        PreferencesDataStore::newWithStorage(storage, path)
            .withMigration(Self::PREFERENCES_VERSION, Self::migration)
    }

    const PREFERENCES_VERSION: u32 = 2;
    /// Creates an STT configuration manager backed by explicit runtime paths.
    ///
    /// Process-default entry: reads the ambient runtime storage host registered by
    /// `OperitApplication`. Production callers that hold a host pass it to [`Self::newWithStorage`].
    pub fn new(paths: RuntimeStorePaths) -> Self {
        Self::newWithStorage(
            paths,
            operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(),
        )
    }

    /// Creates an STT configuration manager backed by an explicit runtime storage host.
    pub fn newWithStorage(
        paths: RuntimeStorePaths,
        storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
    ) -> Self {
        Self {
            dataStore: Self::preferenceStore(
                storage.clone(),
                operit_store::RuntimeStorageHost::runtimeStoragePath(&paths.stt_configs_preferences_path()),
            ),
            paths,
            storage,
        }
    }

    /// Creates an STT configuration manager using default runtime paths.
    pub fn getInstance() -> Self {
        Self::new(RuntimeStorePaths::default())
    }

    /// Returns the preference key for ordered STT configuration ids.
    fn configListKey() -> operit_store::PreferencesDataStore::PreferencesKey {
        stringPreferencesKey("stt_config_list")
    }

    /// Returns the preference key for the current STT configuration id.
    fn currentConfigIdKey() -> operit_store::PreferencesDataStore::PreferencesKey {
        stringPreferencesKey("current_stt_config_id")
    }

    /// Observes the ordered list of STT configuration ids.
    pub fn sttConfigListFlow(&self) -> Flow<Vec<String>> {
        self.dataStore
            .dataFlow()
            .mapResult(|preferences| readConfigList(&preferences))
    }

    /// Reads every configured STT provider profile.
    pub fn getAllSttConfigs(&self) -> Result<Vec<SttConfig>, String> {
        let ids = self
            .sttConfigListFlow()
            .first()
            .map_err(|error| error.to_string())?;
        ids.into_iter().map(|id| self.getSttConfig(&id)).collect()
    }

    /// Reads one STT configuration by id.
    pub fn getSttConfig(&self, id: &str) -> Result<SttConfig, String> {
        let preferences = self.dataStore.data().map_err(|error| error.to_string())?;
        readExistingConfig(&preferences, id).map_err(|error| error.to_string())
    }

    /// Reads the current STT configuration id.
    pub fn getCurrentSttConfigId(&self) -> Result<String, String> {
        self.getSelectedSttConfigId()?
            .ok_or_else(|| "current STT config is not selected".to_string())
    }

    /// Reads the selected STT configuration id when a selection exists.
    pub fn getSelectedSttConfigId(&self) -> Result<Option<String>, String> {
        let preferences = self.dataStore.data().map_err(|error| error.to_string())?;
        let Some(id) = preferences
            .getTyped::<String>(&Self::currentConfigIdKey())
            .map_err(|error| error.to_string())?
        else {
            return Ok(None);
        };
        if id.trim().is_empty() {
            return Err("selected STT config id is empty".to_string());
        }
        self.getSttConfig(&id)?;
        Ok(Some(id.to_string()))
    }

    /// Reads the current STT configuration.
    pub fn getCurrentSttConfig(&self) -> Result<SttConfig, String> {
        let id = self.getCurrentSttConfigId()?;
        self.getSttConfig(&id)
    }

    /// Selects the current STT configuration by id.
    pub fn setCurrentSttConfigId(&self, id: &str) -> Result<String, String> {
        let id = id.trim();
        if id.is_empty() {
            return Err("current STT config id is empty".to_string());
        }
        self.getSttConfig(id)?;
        self.dataStore
            .edit(|preferences| {
                preferences.set(&Self::currentConfigIdKey(), id.to_string());
            })
            .map_err(|error| error.to_string())?;
        Ok(id.to_string())
    }

    /// Creates and persists one STT provider configuration.
    pub fn createSttConfig(&self, config: SttConfig) -> Result<SttConfig, String> {
        let now = currentTimeMillis();
        let config = normalizeConfig(SttConfig {
            id: Uuid::new_v4().to_string(),
            createdAt: now,
            updatedAt: now,
            ..config
        })?;
        self.validateLocalModelSelection(&config)?;
        self.dataStore
            .try_edit_result(|preferences| -> Result<(), PreferencesDataStoreError> {
                writeConfig(preferences, &config)?;
                Ok(())
            })
            .map_err(|error| error.to_string())?;
        Ok(config)
    }

    /// Updates one existing STT provider configuration.
    pub fn updateSttConfig(&self, config: SttConfig) -> Result<SttConfig, String> {
        let existing = self.getSttConfig(&config.id)?;
        let config = normalizeConfig(SttConfig {
            createdAt: existing.createdAt,
            updatedAt: currentTimeMillis(),
            ..config
        })?;
        self.validateLocalModelSelection(&config)?;
        self.dataStore
            .try_edit_result(|preferences| -> Result<(), PreferencesDataStoreError> {
                writeConfig(preferences, &config)
            })
            .map_err(|error| error.to_string())?;
        Ok(config)
    }

    /// Deletes one STT provider configuration.
    pub fn deleteSttConfig(&self, id: &str) -> Result<bool, String> {
        let id = id.trim();
        self.getSttConfig(id)?;
        self.dataStore
            .try_edit_result(|preferences| -> Result<(), PreferencesDataStoreError> {
                preferences.remove(&configKey(id));
                if preferences
                    .getTyped::<String>(&Self::currentConfigIdKey())?
                    .as_deref()
                    == Some(id)
                {
                    preferences.remove(&Self::currentConfigIdKey());
                }
                Ok(())
            })
            .map_err(|error| error.to_string())?;
        Ok(true)
    }

    /// Initializes schema bookkeeping and migrates encoded STT records in version one.
    fn migration(
        from: u32,
        context: &mut operit_store::Transaction::migration::Context,
    ) -> Result<(), PreferencesDataStoreError> {
        if from == 1 {
            operit_store::Transaction::Rule::DropKey {
                key: "stt_config_list".into(),
            }
            .apply(context)
            .map_err(PreferencesDataStoreError::Message)?;
        }
        context.map_preferences(from, &|version, preferences| match version {
            0 => Ok(()),
            1 => {
                let records = preferences
                    .iterEntries()
                    .filter_map(|(key, value)| {
                        key.strip_prefix("stt_config_")?.strip_suffix("_json")?;
                        Some((key.to_owned(), value.clone()))
                    })
                    .collect::<Vec<_>>();
                for (key, value) in records {
                    let encoded = serde_json::from_value::<String>(value)?;
                    let record: serde_json::Value = serde_json::from_str(&encoded)?;
                    let config: SttConfig = serde_json::from_value(record.clone())?;
                    let id = key
                        .strip_prefix("stt_config_")
                        .and_then(|id| id.strip_suffix("_json"))
                        .expect("configuration record key selected by this migration");
                    if config.id != id {
                        return Err(PreferencesDataStoreError::Message(format!(
                            "Configuration record identity mismatch: {key}"
                        )));
                    }
                    preferences.set(&stringPreferencesKey(&key), record);
                }
                Ok(())
            }
            from => Err(PreferencesDataStoreError::MissingMigration { from, to: from + 1 }),
        })
    }

    /// Returns every built-in STT provider catalog entry.
    pub fn getProviderCatalogEntries(&self) -> Result<Vec<SttProviderCatalogEntry>, String> {
        SttCatalog::providers()
    }

    /// Returns models exposed by one STT provider type.
    pub fn getAvailableSttModels(
        &self,
        providerTypeId: String,
    ) -> Result<Vec<AvailableSttModel>, String> {
        let providerTypeId = SttProviderType::normalize(&providerTypeId);
        SttCatalog::provider(&providerTypeId)?;
        if providerTypeId == SttProviderType::LOCAL_MODEL {
            return self.getInstalledLocalSttModels();
        }
        SttCatalog::modelsForProvider(&providerTypeId)
    }

    /// Returns installed local speech-to-text models as provider model entries.
    fn getInstalledLocalSttModels(&self) -> Result<Vec<AvailableSttModel>, String> {
        let platform = LocalPlatformTarget::current()?.platform;
        let registry = LocalModelRegistryStore::forRuntimeStorage(self.storage.clone())
            .read()
            .map_err(|error| error.to_string())?;
        let mut models = registry
            .installedModels
            .into_iter()
            .filter(|model| {
                model.manifest.kind == LocalModelKind::SpeechToText
                    && model.manifest.supportsPlatform(&platform)
            })
            .map(|model| AvailableSttModel {
                model: model.manifest.registryKey(),
                displayName: model.manifest.displayName,
                description: model.manifest.description,
                languages: model.manifest.languages,
            })
            .collect::<Vec<_>>();
        models.sort_by(|left, right| left.model.cmp(&right.model));
        Ok(models)
    }

    /// Validates that one LOCAL_MODEL config references an installed STT model.
    fn validateLocalModelSelection(&self, config: &SttConfig) -> Result<(), String> {
        if config.providerType != SttProviderType::LOCAL_MODEL {
            return Ok(());
        }
        let models = self.getInstalledLocalSttModels()?;
        if models.iter().any(|model| model.model == config.model) {
            return Ok(());
        }
        Err(format!(
            "LOCAL_MODEL STT model is not installed or platform-compatible: {}",
            config.model
        ))
    }
}

/// Validates and normalizes one STT provider configuration.
fn normalizeConfig(config: SttConfig) -> Result<SttConfig, String> {
    let providerType = SttProviderType::normalize(&config.providerType);
    SttCatalog::provider(&providerType)?;
    let name = requiredText(&config.name, "STT config name")?;
    let model = if providerType == SttProviderType::LOCAL_MODEL
        || !config.modelFieldName.trim().is_empty()
    {
        requiredText(&config.model, "STT model")?
    } else {
        config.model.trim().to_string()
    };
    if providerType == SttProviderType::LOCAL_MODEL {
        if !config.endpoint.trim().is_empty() {
            return Err("LOCAL_MODEL STT endpoint must be empty".to_string());
        }
        if !config.apiKey.trim().is_empty() {
            return Err("LOCAL_MODEL STT api key must be empty".to_string());
        }
        let (modelId, version) = model
            .split_once('@')
            .ok_or_else(|| "LOCAL_MODEL STT model must use modelId@version".to_string())?;
        if modelId.is_empty() || version.is_empty() {
            return Err("LOCAL_MODEL STT model must use non-empty modelId@version".to_string());
        }
    } else {
        validateRemoteConfig(&config)?;
    }
    Ok(SttConfig {
        id: config.id.trim().to_string(),
        name,
        providerType,
        endpoint: config.endpoint.trim().to_string(),
        apiKey: config.apiKey.trim().to_string(),
        model,
        fileFieldName: config.fileFieldName.trim().to_string(),
        modelFieldName: config.modelFieldName.trim().to_string(),
        languageFieldName: config.languageFieldName.trim().to_string(),
        responseTextJsonPath: config.responseTextJsonPath.trim().to_string(),
        headers: normalizeHeaders(config.headers)?,
        createdAt: config.createdAt,
        updatedAt: config.updatedAt,
    })
}

/// Validates one remote multipart STT provider configuration.
fn validateRemoteConfig(config: &SttConfig) -> Result<(), String> {
    let endpoint = requiredText(&config.endpoint, "STT endpoint")?;
    let url =
        url::Url::parse(&endpoint).map_err(|error| format!("invalid STT endpoint: {error}"))?;
    match url.scheme() {
        "http" | "https" => {}
        scheme => return Err(format!("unsupported STT endpoint scheme: {scheme}")),
    }
    requiredText(&config.fileFieldName, "STT file field name")?;
    requiredText(&config.responseTextJsonPath, "STT response text JSON path")?;
    Ok(())
}

/// Normalizes and validates custom STT request headers.
fn normalizeHeaders(headers: Vec<SttHttpHeader>) -> Result<Vec<SttHttpHeader>, String> {
    headers
        .into_iter()
        .map(|header| {
            let name = requiredText(&header.name, "STT header name")?;
            Ok(SttHttpHeader {
                name,
                value: header.value.trim().to_string(),
            })
        })
        .collect()
}

/// Returns one required trimmed text value.
fn requiredText(value: &str, label: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(format!("{label} is empty"));
    }
    Ok(value.to_string())
}

/// Builds the preference key for one STT configuration.
fn configKey(id: &str) -> operit_store::PreferencesDataStore::PreferencesKey {
    stringPreferencesKey(&format!("stt_config_{}_json", id.trim()))
}

/// Derives STT membership from complete records and validates their identities.
fn readConfigList(preferences: &Preferences) -> Result<Vec<String>, PreferencesDataStoreError> {
    let mut configs = Vec::new();
    for (key, value) in preferences.iterEntries() {
        let Some(id) = key
            .strip_prefix("stt_config_")
            .and_then(|id| id.strip_suffix("_json"))
        else {
            continue;
        };
        let config: SttConfig = serde_json::from_value(value.clone())?;
        if config.id != id {
            return Err(PreferencesDataStoreError::Message(format!(
                "STT record identity mismatch: {key}"
            )));
        }
        configs.push(config);
    }
    configs.sort_by(|left, right| {
        left.createdAt
            .cmp(&right.createdAt)
            .then_with(|| left.id.cmp(&right.id))
    });
    Ok(configs.into_iter().map(|config| config.id).collect())
}

/// Reads one existing STT configuration from preferences.
fn readExistingConfig(
    preferences: &Preferences,
    id: &str,
) -> Result<SttConfig, PreferencesDataStoreError> {
    let id = id.trim();
    let encoded = preferences
        .get(&configKey(id))
        .ok_or_else(|| PreferencesDataStoreError::Message(format!("STT config not found: {id}")))?;
    serde_json::from_value(encoded.clone()).map_err(Into::into)
}

/// Writes one STT configuration to preferences.
fn writeConfig(
    preferences: &mut Preferences,
    config: &SttConfig,
) -> Result<(), PreferencesDataStoreError> {
    preferences.set(&configKey(&config.id), serde_json::to_value(config)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Creates an unsaved STT configuration from its production catalog entry.
    fn catalogConfig(provider: &str) -> SttConfig {
        let entry = SttCatalog::provider(provider).unwrap();
        SttConfig {
            id: String::new(),
            name: entry.displayName,
            providerType: entry.providerTypeId,
            endpoint: entry.defaultEndpoint,
            apiKey: "test-key".into(),
            model: entry.defaultModel,
            fileFieldName: entry.defaultFileFieldName,
            modelFieldName: entry.defaultModelFieldName,
            languageFieldName: entry.defaultLanguageFieldName,
            responseTextJsonPath: entry.defaultResponseTextJsonPath,
            headers: entry.defaultHeaders,
            createdAt: 0,
            updatedAt: 0,
        }
    }

    /// Accepts file-only recognition while retaining required models for other providers.
    #[test]
    fn validatesModelAccordingToDeclaredMultipartField() {
        let deepseek = normalizeConfig(catalogConfig("DEEPSEEK_STT")).unwrap();
        assert!(deepseek.model.is_empty());
        assert!(deepseek.modelFieldName.is_empty());
        assert!(deepseek.languageFieldName.is_empty());
        for provider in [
            "OPENAI_COMPATIBLE", "GROQ_STT", "SILICONFLOW_STT", "ZHIPU_STT",
        ] {
            let mut config = catalogConfig(provider);
            assert!(normalizeConfig(config.clone()).is_ok(), "{provider}");
            config.model.clear();
            assert_eq!(
                normalizeConfig(config).unwrap_err(),
                "STT model is empty",
                "{provider}"
            );
        }
    }
}
