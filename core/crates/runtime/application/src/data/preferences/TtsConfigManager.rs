
use operit_store::PreferencesDataStore::{
    stringPreferencesKey, Flow, Preferences, PreferencesDataStore, PreferencesDataStoreError,
};
use operit_store::RuntimeStorePaths::RuntimeStorePaths;
use uuid::Uuid;
use operit_util::TtsCleaner::TtsCleaner;

use operit_local_models::LocalEngineManifest::LocalPlatformTarget;
use operit_local_models::LocalModelManifest::{LocalModelDriver, LocalModelKind};
use operit_local_models::LocalModelRegistryStore::LocalModelRegistryStore;
use operit_model::TtsCatalog::TtsCatalog;
use operit_model::TtsConfig::{
    AvailableTtsVoice, TtsConfig, TtsHttpHeader, TtsHttpResponsePipelineStep,
    TtsProviderCatalogEntry, TtsProviderType,
};
use operit_providers::tts::TtsVoiceListFetcher::TtsVoiceListFetcher;

const DEFAULT_SYSTEM_TTS_CONFIG_ID: &str = "system_tts_default";

#[derive(Clone)]
pub struct TtsConfigManager {
    dataStore: PreferencesDataStore,
    storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
}

impl TtsConfigManager {
    /// Reads the global speech rules, preserving an explicitly empty editor.
    #[allow(non_snake_case)]
    pub fn getTtsCleanerRules(&self) -> Result<String, String> {
        let preferences = self.dataStore.dataFlow().first().map_err(|e| e.to_string())?;
        let rules = preferences.getTyped::<String>(&stringPreferencesKey("tts_cleaner_rules"))
            .map_err(|e| e.to_string())?;
        Ok(rules.unwrap_or_else(|| TtsCleaner::DEFAULT_RULES.to_owned()))
    }

    /// Returns the built-in Markdown rules for the editor's reset action.
    #[allow(non_snake_case)]
    pub fn getDefaultTtsCleanerRules(&self) -> String {
        TtsCleaner::DEFAULT_RULES.to_owned()
    }

    /// Validates the entire draft with the speech engine before committing it.
    #[allow(non_snake_case)]
    pub async fn setTtsCleanerRules(&self, rules: &str) -> Result<(), String> {
        TtsCleaner::new(rules)?;
        let rules = rules.to_owned();
        self.dataStore.edit(|preferences| {
            preferences.set(&stringPreferencesKey("tts_cleaner_rules"), rules);
        }).await.map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Applies the current global rules to a single utterance.
    pub(crate) fn clean_speech(&self, text: &str) -> Result<String, String> {
        Ok(TtsCleaner::new(&self.getTtsCleanerRules()?)?.clean(text))
    }

    /// Opens this owner's versioned store through the supplied runtime storage host.
    pub(crate) fn preferenceStore(
        storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
        path: impl Into<String>,
    ) -> PreferencesDataStore {
        PreferencesDataStore::newWithStorage(storage, path)
            .withMigration(Self::PREFERENCES_VERSION, Self::migration)
    }

    const PREFERENCES_VERSION: u32 = 3;

    /// Creates a text-to-speech configuration manager backed by an explicit runtime storage host.
    pub fn newWithStorage(
        paths: RuntimeStorePaths,
        storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
    ) -> Self {
        Self {
            dataStore: Self::preferenceStore(
                storage.clone(),
                operit_store::RuntimeStorageHost::runtimeStoragePath(&paths.tts_configs_preferences_path()),
            ),
            storage,
        }
    }

    #[allow(non_snake_case)]
    fn CURRENT_TTS_CONFIG_ID() -> operit_store::PreferencesDataStore::PreferencesKey {
        stringPreferencesKey("current_tts_config_id")
    }

    #[allow(non_snake_case)]
    /// Observes the ordered list of text-to-speech configuration identifiers.
    pub fn ttsConfigListFlow(&self) -> Flow<Vec<String>> {
        self.dataStore
            .dataFlow()
            .mapResult(|preferences| readConfigList(&preferences))
    }

    #[allow(non_snake_case)]
    /// Observes the identifier of the currently selected text-to-speech configuration.
    pub fn currentTtsConfigIdFlow(&self) -> Flow<String> {
        self.dataStore
            .dataFlow()
            .mapResult(|preferences| readCurrentTtsConfigId(&preferences))
    }

    #[allow(non_snake_case)]
    /// Reads the currently selected text-to-speech configuration identifier.
    pub fn getCurrentTtsConfigId(&self) -> Result<String, String> {
        self.currentTtsConfigIdFlow()
            .first()
            .map_err(|error| error.to_string())
    }

    #[allow(non_snake_case)]
    /// Reads the currently selected text-to-speech configuration.
    pub fn getCurrentTtsConfig(&self) -> Result<TtsConfig, String> {
        let id = self.getCurrentTtsConfigId()?;
        self.getTtsConfig(&id)
    }

    #[allow(non_snake_case)]
    /// Selects the active text-to-speech configuration by identifier.
    pub async fn setCurrentTtsConfigId(&self, id: &str) -> Result<String, String> {
        let id = id.trim().to_string();
        if id.is_empty() {
            return Err("current tts config id is empty".to_string());
        }
        self.getTtsConfig(&id)?;
        self.dataStore
            .edit(|preferences| {
                preferences.set(&TtsConfigManager::CURRENT_TTS_CONFIG_ID(), id.clone());
            }).await
            .map_err(|error| error.to_string())?;
        Ok(id)
    }

    #[allow(non_snake_case)]
    /// Reads every configured text-to-speech provider or voice profile.
    pub async fn getAllTtsConfigs(&self) -> Result<Vec<TtsConfig>, String> {
        let preferences = self.dataStore.data().await.map_err(|error| error.to_string())?;
        readConfigRecords(&preferences)
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(normalizeConfig)
            .collect()
    }

    #[allow(non_snake_case)]
    /// Reads the built-in catalog of supported text-to-speech provider presets.
    pub fn getProviderCatalogEntries(&self) -> Result<Vec<TtsProviderCatalogEntry>, String> {
        TtsCatalog::providers()
    }

    #[allow(non_snake_case)]
    /// Reads one text-to-speech configuration by identifier.
    pub fn getTtsConfig(&self, id: &str) -> Result<TtsConfig, String> {
        self.getTtsConfigFlow(id)
            .first()
            .map_err(|error| error.to_string())
    }

    #[allow(non_snake_case)]
    /// Observes one text-to-speech configuration by identifier.
    pub fn getTtsConfigFlow(&self, id: &str) -> Flow<TtsConfig> {
        let id = id.trim().to_string();
        self.dataStore
            .dataFlow()
            .mapResult(move |preferences| readExistingTtsConfig(&preferences, &id))
    }

    #[allow(non_snake_case)]
    /// Creates a text-to-speech configuration and assigns store timestamps.
    pub async fn createTtsConfig(&self, config: TtsConfig) -> Result<TtsConfig, String> {
        let now = currentTimeMillis();
        let id = Uuid::new_v4().to_string();
        let config = normalizeConfig(TtsConfig {
            id: id.clone(),
            createdAt: now,
            updatedAt: now,
            ..config
        })?;
        self.validateLocalModelSelection(&config)?;
        self.dataStore
            .try_edit_result(|preferences| -> Result<(), PreferencesDataStoreError> {
                assertTtsConfigVoiceDoesNotExist(preferences, &config, None)?;
                writeTtsConfig(preferences, &config);
                Ok(())
            }).await
            .map_err(|error| error.to_string())?;
        Ok(config)
    }

    #[allow(non_snake_case)]
    /// Lists available voices reported by a provider configuration.
    pub async fn getAvailableTtsVoices(
        &self,
        providerConfigId: &str,
    ) -> Result<Vec<AvailableTtsVoice>, String> {
        let providerConfig = self.getTtsConfig(providerConfigId)?;
        self.availableTtsVoicesForProvider(&providerConfig).await
    }

    #[allow(non_snake_case)]
    /// Creates a voice configuration from one provider-reported voice entry.
    pub async fn addTtsVoiceFromAvailable(
        &self,
        providerConfigId: &str,
        model: String,
        voice: String,
    ) -> Result<TtsConfig, String> {
        let providerConfig = self.getTtsConfig(providerConfigId)?;
        let voiceConfig = self.findAvailableTtsVoice(&providerConfig, &model, &voice).await?;
        self.createTtsVoiceFromProvider(
            providerConfig,
            voiceConfig.model,
            voiceConfig.voice,
            voiceConfig.responseFormat,
            voiceConfig.speed,
        ).await
    }

    #[allow(non_snake_case)]
    /// Creates a voice configuration from custom model and voice values.
    pub async fn createCustomTtsVoice(
        &self,
        providerConfigId: &str,
        model: String,
        voice: String,
    ) -> Result<TtsConfig, String> {
        let providerConfig = self.getTtsConfig(providerConfigId)?;
        let model = model.trim().to_string();
        let voice = voice.trim().to_string();
        if model.is_empty() && voice.is_empty() {
            return Err("tts custom voice model and voice are empty".to_string());
        }
        self.createTtsVoiceFromProvider(
            providerConfig.clone(),
            model,
            voice,
            providerConfig.responseFormat.clone(),
            providerConfig.speed,
        ).await
    }

    #[allow(non_snake_case)]
    /// Copies provider settings while replacing the selected model and voice.
    async fn createTtsVoiceFromProvider(
        &self,
        providerConfig: TtsConfig,
        model: String,
        voice: String,
        responseFormat: String,
        speed: f64,
    ) -> Result<TtsConfig, String> {
        self.createTtsConfig(TtsConfig {
            id: String::new(),
            model,
            voice,
            responseFormat,
            speed,
            createdAt: 0,
            updatedAt: 0,
            ..providerConfig
        }).await
    }

    /// Lists voices exposed by one configured TTS provider.
    async fn availableTtsVoicesForProvider(
        &self,
        providerConfig: &TtsConfig,
    ) -> Result<Vec<AvailableTtsVoice>, String> {
        let providerType = TtsProviderType::normalize(&providerConfig.providerType);
        if providerType == TtsProviderType::LOCAL_MODEL {
            return self.localModelTtsVoices(providerConfig);
        }
        availableTtsVoicesForProvider(providerConfig).await
    }

    /// Finds one exact voice exposed by a configured TTS provider.
    async fn findAvailableTtsVoice(
        &self,
        providerConfig: &TtsConfig,
        model: &str,
        voice: &str,
    ) -> Result<AvailableTtsVoice, String> {
        self.availableTtsVoicesForProvider(providerConfig).await?
            .into_iter()
            .find(|candidate| candidate.model == model.trim() && candidate.voice == voice.trim())
            .ok_or_else(|| format!("tts provider voice not found: {model}:{voice}"))
    }

    /// Builds voice rows only for the configured local model and version.
    fn localModelTtsVoices(
        &self,
        providerConfig: &TtsConfig,
    ) -> Result<Vec<AvailableTtsVoice>, String> {
        let platform = LocalPlatformTarget::current()?.platform;
        let registry = LocalModelRegistryStore::forRuntimeStorage(self.storage.clone())
            .read()
            .map_err(|error| error.to_string())?;
        let installed = registry.installedModels.iter().find(|model| {
            model.manifest.registryKey() == providerConfig.model
                && model.manifest.kind == LocalModelKind::TextToSpeech
                && model.manifest.supportsPlatform(&platform)
        }).ok_or_else(|| format!("local TTS model is not installed or platform-compatible: {}", providerConfig.model))?;
        let speakerCount = match installed.manifest.driver.as_ref() {
            Some(LocalModelDriver::SherpaOnnxVits { speakerCount, .. }
                | LocalModelDriver::SherpaOnnxMatcha { speakerCount, .. }
                | LocalModelDriver::SherpaOnnxKitten { speakerCount, .. }) => *speakerCount,
            _ => return Err(format!("local TTS model driver is unsupported: {}", providerConfig.model)),
        };
        Ok((0..speakerCount).map(|speakerId| AvailableTtsVoice {
            model: installed.manifest.registryKey(),
            voice: speakerId.to_string(),
            displayName: format!("{} Speaker {speakerId}", installed.manifest.displayName),
            description: installed.manifest.description.clone(),
            responseFormat: "wav".to_string(),
            speed: providerConfig.speed,
        }).collect())
    }

    /// Validates one LOCAL_MODEL TTS model and speaker against installed inventory.
    fn validateLocalModelSelection(&self, config: &TtsConfig) -> Result<(), String> {
        if config.providerType != TtsProviderType::LOCAL_MODEL {
            return Ok(());
        }
        if self.localModelTtsVoices(config)?
            .iter()
            .any(|voice| voice.voice == config.voice)
        {
            return Ok(());
        }
        Err(format!(
            "LOCAL_MODEL TTS model or speaker is not installed or platform-compatible: {}:{}",
            config.model, config.voice
        ))
    }

    #[allow(non_snake_case)]
    /// Updates a text-to-speech configuration and preserves its creation timestamp.
    pub async fn updateTtsConfig(&self, config: TtsConfig) -> Result<TtsConfig, String> {
        let id = config.id.trim().to_string();
        if id.is_empty() {
            return Err("tts config id is empty".to_string());
        }
        let current = self.getTtsConfig(&id)?;
        let now = currentTimeMillis();
        let config = normalizeConfig(TtsConfig {
            id: id.clone(),
            updatedAt: now,
            ..config
        })?;
        self.validateLocalModelSelection(&config)?;
        self.dataStore
            .try_edit_result(|preferences| -> Result<(), PreferencesDataStoreError> {
                assertTtsConfigVoiceDoesNotExist(preferences, &config, Some(id.as_str()))?;
                writeTtsConfig(
                    preferences,
                    &TtsConfig {
                        createdAt: current.createdAt,
                        ..config.clone()
                    },
                );
                Ok(())
            }).await
            .map_err(|error| error.to_string())?;
        self.getTtsConfig(&id)
    }

    #[allow(non_snake_case)]
    /// Deletes a text-to-speech configuration and reports whether it existed.
    pub async fn deleteTtsConfig(&self, id: &str) -> Result<bool, String> {
        let id = id.trim().to_string();
        if id.is_empty() {
            return Err("tts config id is empty".to_string());
        }
        let currentConfigId = self
            .dataStore
            .dataFlow()
            .first()
            .map_err(|error| error.to_string())?
            .getTyped::<String>(&TtsConfigManager::CURRENT_TTS_CONFIG_ID())
            .map_err(|error| error.to_string())?
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        if currentConfigId.as_deref() == Some(id.as_str()) {
            return Err("current tts config cannot be deleted".to_string());
        }
        self.dataStore
            .try_edit_result(|preferences| -> Result<bool, PreferencesDataStoreError> {
                if preferences
                    .getTyped::<String>(&Self::CURRENT_TTS_CONFIG_ID())?
                    .as_deref()
                    == Some(id.as_str())
                {
                    return Err(PreferencesDataStoreError::Message(
                        "current tts config cannot be deleted".into(),
                    ));
                }
                let existed = preferences.contains(&configJsonKey(&id));
                preferences.remove(&configJsonKey(&id));
                Ok(existed)
            }).await
            .map_err(|error| error.to_string())
    }

    /// Migrates legacy TTS preferences and creates the default system profile once.
    fn migration(
        from: u32,
        context: &mut operit_store::Transaction::migration::Context,
    ) -> Result<(), PreferencesDataStoreError> {
        if from == 1 {
            operit_store::Transaction::Rule::DropKey {
                key: "tts_config_list".into(),
            }
            .apply(context)
            .map_err(PreferencesDataStoreError::Message)?;
        }
        context.map_preferences(from, &|version, preferences| match version {
            0 => {
                // The system profile is independent of the selected custom profile.
                // This makes initialization the same projection before and after any edit.
                let config = defaultSystemTtsConfig(0);
                let key = configJsonKey(&config.id);
                if !preferences.contains(&key) {
                    preferences.set(&key, serde_json::to_string(&config)?);
                }
                let hasCurrentConfig = preferences
                    .getTyped::<String>(&Self::CURRENT_TTS_CONFIG_ID())?
                    .is_some_and(|value| !value.trim().is_empty());
                if !hasCurrentConfig {
                    preferences.set(&Self::CURRENT_TTS_CONFIG_ID(), config.id);
                }
                Ok(())
            }
            1 => {
                let records = preferences
                    .iterEntries()
                    .filter_map(|(key, value)| {
                        key.strip_prefix("tts_config_")?.strip_suffix("_json")?;
                        Some((key.to_owned(), value.clone()))
                    })
                    .collect::<Vec<_>>();
                for (key, value) in records {
                    let record: serde_json::Value = match value {
                        serde_json::Value::String(encoded) => serde_json::from_str(&encoded)?,
                        record => record,
                    };
                    let config: TtsConfig = serde_json::from_value(record.clone())?;
                    let id = key
                        .strip_prefix("tts_config_")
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
            2 => {
                let key = configJsonKey(DEFAULT_SYSTEM_TTS_CONFIG_ID);
                if let Some(value) = preferences.get(&key) {
                    let mut config: TtsConfig = serde_json::from_value(value.clone())?;
                    config.createdAt = 0;
                    config.updatedAt = 0;
                    let normalized = serde_json::to_value(&config)?;
                    if normalized == serde_json::to_value(defaultSystemTtsConfig(0))? {
                        preferences.set(&key, normalized);
                    }
                }
                Ok(())
            }
            from => Err(PreferencesDataStoreError::MissingMigration { from, to: from + 1 }),
        })
    }
}

/// Derives TTS membership directly from complete records and validates their identities.
fn readConfigList(preferences: &Preferences) -> Result<Vec<String>, PreferencesDataStoreError> {
    Ok(readConfigRecords(preferences)?.into_iter().map(|config| config.id).collect())
}

/// Decodes and validates each record once, preserving the public identifier order.
fn readConfigRecords(preferences: &Preferences) -> Result<Vec<TtsConfig>, PreferencesDataStoreError> {
    let mut configs = Vec::new();
    for (key, value) in preferences.iterEntries() {
        let Some(id) = key
            .strip_prefix("tts_config_")
            .and_then(|id| id.strip_suffix("_json"))
        else {
            continue;
        };
        let config: TtsConfig = serde_json::from_value(value.clone())?;
        if config.id != id {
            return Err(PreferencesDataStoreError::Message(format!(
                "TTS record identity mismatch: {key}"
            )));
        }
        configs.push(config);
    }
    configs.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(configs)
}

/// Reads the selected TTS identity and verifies its record exists.
fn readCurrentTtsConfigId(preferences: &Preferences) -> Result<String, PreferencesDataStoreError> {
    let raw = preferences
        .getTyped::<String>(&TtsConfigManager::CURRENT_TTS_CONFIG_ID())?
        .ok_or_else(|| {
            PreferencesDataStoreError::Message("current tts config id missing".to_string())
        })?;
    let id = raw.trim().to_string();
    if id.is_empty() {
        return Err(PreferencesDataStoreError::Message(
            "current tts config id is empty".to_string(),
        ));
    }
    let list = readConfigList(preferences)?;
    if !list.iter().any(|entry| entry == &id) {
        return Err(PreferencesDataStoreError::Message(format!(
            "current tts config not found: {id}"
        )));
    }
    Ok(id)
}

/// Loads and validates a complete native JSON TTS configuration.
fn readExistingTtsConfig(
    preferences: &Preferences,
    id: &str,
) -> Result<TtsConfig, PreferencesDataStoreError> {
    let id = id.trim();
    if id.is_empty() {
        return Err(PreferencesDataStoreError::Message(
            "tts config id is empty".to_string(),
        ));
    }
    let config = readConfigRecords(preferences)?
        .into_iter()
        .find(|config| config.id == id)
        .ok_or_else(|| PreferencesDataStoreError::Message(format!("tts config not found: {id}")))?;
    normalizeConfig(config).map_err(PreferencesDataStoreError::Message)
}

fn assertTtsConfigVoiceDoesNotExist(
    preferences: &Preferences,
    config: &TtsConfig,
    currentId: Option<&str>,
) -> Result<(), PreferencesDataStoreError> {
    for existing in readConfigRecords(preferences)? {
        if currentId.is_some_and(|currentId| currentId == existing.id) {
            continue;
        }
        let existing = normalizeConfig(existing).map_err(PreferencesDataStoreError::Message)?;
        if existing.providerType == config.providerType
            && existing.endpoint == config.endpoint
            && existing.model == config.model
            && existing.voice == config.voice
        {
            return Err(PreferencesDataStoreError::Message(format!(
                "tts voice already exists: providerType={} endpoint={} model={} voice={}",
                config.providerType, config.endpoint, config.model, config.voice
            )));
        }
    }
    Ok(())
}

/// Writes the complete native JSON TTS configuration.
fn writeTtsConfig(preferences: &mut Preferences, config: &TtsConfig) {
    preferences.set(
        &configJsonKey(&config.id),
        serde_json::to_value(config).expect("tts config must serialize"),
    );
}

#[allow(non_snake_case)]
async fn availableTtsVoicesForProvider(
    providerConfig: &TtsConfig,
) -> Result<Vec<AvailableTtsVoice>, String> {
    let mut voices = TtsCatalog::voicesForProvider(
        &providerConfig.providerType,
        &providerConfig.model,
        &providerConfig.responseFormat,
        providerConfig.speed,
    )?;
    let remoteVoices = TtsVoiceListFetcher::fetch(providerConfig).await?;
    for remoteVoice in remoteVoices {
        if voices
            .iter()
            .any(|voice| voice.model == remoteVoice.model && voice.voice == remoteVoice.voice)
        {
            continue;
        }
        voices.push(remoteVoice);
    }
    Ok(voices)
}

#[allow(non_snake_case)]
fn defaultSystemTtsConfig(now: i64) -> TtsConfig {
    TtsConfig {
        id: DEFAULT_SYSTEM_TTS_CONFIG_ID.to_string(),
        name: "系统 TTS".to_string(),
        providerType: TtsProviderType::SYSTEM_TTS.to_string(),
        endpoint: String::new(),
        apiKey: String::new(),
        model: String::new(),
        voice: String::new(),
        responseFormat: "wav".to_string(),
        speed: 1.0,
        httpMethod: "POST".to_string(),
        requestBody: String::new(),
        contentType: "application/json".to_string(),
        headers: Vec::new(),
        responsePipeline: Vec::new(),
        createdAt: now,
        updatedAt: now,
    }
}

fn configJsonKey(id: &str) -> operit_store::PreferencesDataStore::PreferencesKey {
    stringPreferencesKey(&format!("tts_config_{id}_json"))
}

#[allow(non_snake_case)]
/// Validates and canonicalizes a TTS configuration before storage or import matching.
pub(crate) fn normalizeConfig(config: TtsConfig) -> Result<TtsConfig, String> {
    let name = config.name.trim().to_string();
    if name.is_empty() {
        return Err("tts config name is empty".to_string());
    }
    let providerType = TtsProviderType::normalize(&config.providerType);
    let providerCatalog = TtsCatalog::provider(&providerType)?;
    let endpoint = catalogText(&config.endpoint, &providerCatalog.defaultEndpoint);
    let model = match providerType.as_str() {
        TtsProviderType::LOCAL_MODEL => config.model.trim().to_string(),
        _ => catalogText(&config.model, &providerCatalog.defaultModel),
    };
    let usesHttpProvider =
        providerType != TtsProviderType::SYSTEM_TTS && providerType != TtsProviderType::LOCAL_MODEL;
    if usesHttpProvider {
        if endpoint.is_empty() {
            return Err("tts config endpoint is empty".to_string());
        }
        validateHttpUrl(&endpoint)?;
    }
    let voice = config.voice.trim().to_string();
    let responseFormat = catalogText(
        &config.responseFormat,
        &providerCatalog.defaultResponseFormat,
    );
    let httpMethod = catalogText(&config.httpMethod, &providerCatalog.defaultHttpMethod);
    let httpMethod = normalizeHttpMethod(&httpMethod)?;
    let contentType = catalogText(&config.contentType, &providerCatalog.defaultContentType);
    let requestBody = catalogText(&config.requestBody, &providerCatalog.defaultRequestBody);
    let headers = catalogHeaders(config.headers, &providerCatalog);
    let responsePipeline = catalogPipeline(config.responsePipeline, &providerCatalog);
    if usesHttpProvider && templateUsesModel(&endpoint, &requestBody, &headers) {
        if model.is_empty() {
            return Err("tts config model is empty".to_string());
        }
    }
    if usesHttpProvider && templateUsesVoice(&endpoint, &requestBody, &headers) {
        if voice.is_empty() {
            return Err("tts config voice is empty".to_string());
        }
    }
    if usesHttpProvider && templateUsesApiKey(&endpoint, &requestBody, &headers) {
        if config.apiKey.trim().is_empty() {
            return Err("tts config api key is empty".to_string());
        }
    }
    if responseFormat.is_empty() {
        return Err("tts config response format is empty".to_string());
    }
    if config.speed <= 0.0 {
        return Err("tts config speed must be positive".to_string());
    }
    if providerType == TtsProviderType::HTTP_TTS {
        if httpMethod == "POST" && requestBody.is_empty() {
            return Err("http tts request body is empty".to_string());
        }
        let template = if httpMethod == "GET" {
            endpoint.as_str()
        } else {
            requestBody.as_str()
        };
        if !templateHasTextPlaceholder(template) {
            return Err("http tts text placeholder is missing".to_string());
        }
    }
    if usesHttpProvider
        && httpMethod == "POST"
        && !requestBody.is_empty()
        && !templateHasTextPlaceholder(&requestBody)
    {
        return Err("tts request body text placeholder is missing".to_string());
    }
    if providerType == TtsProviderType::LOCAL_MODEL {
        validateLocalModelTtsConfig(&endpoint, &config.apiKey, &model, &voice, &responseFormat)?;
    }
    let headers = normalizeHeaders(headers)?;
    let responsePipeline = normalizePipeline(responsePipeline)?;
    Ok(TtsConfig {
        id: config.id.trim().to_string(),
        name,
        providerType,
        endpoint,
        apiKey: config.apiKey.trim().to_string(),
        model,
        voice,
        responseFormat,
        speed: config.speed,
        httpMethod,
        requestBody,
        contentType,
        headers,
        responsePipeline,
        createdAt: config.createdAt,
        updatedAt: config.updatedAt,
    })
}

/// Validates fields owned by the LOCAL_MODEL TTS provider contract.
#[allow(non_snake_case)]
fn validateLocalModelTtsConfig(
    endpoint: &str,
    apiKey: &str,
    model: &str,
    voice: &str,
    responseFormat: &str,
) -> Result<(), String> {
    if !endpoint.is_empty() {
        return Err("LOCAL_MODEL TTS endpoint must be empty".to_string());
    }
    if !apiKey.trim().is_empty() {
        return Err("LOCAL_MODEL TTS api key must be empty".to_string());
    }
    let (modelId, version) = model
        .split_once('@')
        .ok_or_else(|| "LOCAL_MODEL TTS model must use modelId@version".to_string())?;
    if modelId.is_empty() || version.is_empty() {
        return Err("LOCAL_MODEL TTS model must use non-empty modelId@version".to_string());
    }
    if voice.is_empty() {
        return Err("LOCAL_MODEL TTS voice is empty".to_string());
    }
    if responseFormat != "wav" {
        return Err("LOCAL_MODEL TTS response format must be wav".to_string());
    }
    Ok(())
}

#[allow(non_snake_case)]
fn catalogText(value: &str, catalogValue: &str) -> String {
    let value = value.trim();
    if value.is_empty() {
        catalogValue.trim().to_string()
    } else {
        value.to_string()
    }
}

#[allow(non_snake_case)]
fn catalogHeaders(
    headers: Vec<TtsHttpHeader>,
    providerCatalog: &TtsProviderCatalogEntry,
) -> Vec<TtsHttpHeader> {
    if headers.is_empty() {
        providerCatalog.defaultHeaders.clone()
    } else {
        headers
    }
}

#[allow(non_snake_case)]
fn catalogPipeline(
    responsePipeline: Vec<TtsHttpResponsePipelineStep>,
    providerCatalog: &TtsProviderCatalogEntry,
) -> Vec<TtsHttpResponsePipelineStep> {
    if responsePipeline.is_empty() {
        providerCatalog.defaultResponsePipeline.clone()
    } else {
        responsePipeline
    }
}

#[allow(non_snake_case)]
fn templateUsesModel(endpoint: &str, requestBody: &str, headers: &[TtsHttpHeader]) -> bool {
    templateHasPlaceholder(endpoint, "model")
        || templateHasPlaceholder(requestBody, "model")
        || headers
            .iter()
            .any(|header| templateHasPlaceholder(&header.value, "model"))
}

#[allow(non_snake_case)]
fn templateUsesVoice(endpoint: &str, requestBody: &str, headers: &[TtsHttpHeader]) -> bool {
    templateHasPlaceholder(endpoint, "voice")
        || templateHasPlaceholder(requestBody, "voice")
        || headers
            .iter()
            .any(|header| templateHasPlaceholder(&header.value, "voice"))
}

#[allow(non_snake_case)]
fn templateUsesApiKey(endpoint: &str, requestBody: &str, headers: &[TtsHttpHeader]) -> bool {
    templateHasPlaceholder(endpoint, "apiKey")
        || templateHasPlaceholder(requestBody, "apiKey")
        || headers
            .iter()
            .any(|header| templateHasPlaceholder(&header.value, "apiKey"))
}

#[allow(non_snake_case)]
fn normalizeHttpMethod(method: &str) -> Result<String, String> {
    let trimmed = method.trim();
    if trimmed.eq_ignore_ascii_case("GET") {
        Ok("GET".to_string())
    } else if trimmed.eq_ignore_ascii_case("POST") {
        Ok("POST".to_string())
    } else {
        Err(format!("unsupported http tts method: {trimmed}"))
    }
}

#[allow(non_snake_case)]
fn validateHttpUrl(endpoint: &str) -> Result<(), String> {
    let url =
        url::Url::parse(endpoint).map_err(|error| format!("invalid http tts url: {error}"))?;
    match url.scheme() {
        "http" | "https" => Ok(()),
        scheme => Err(format!("unsupported http tts url scheme: {scheme}")),
    }
}

#[allow(non_snake_case)]
fn normalizeHeaders(headers: Vec<TtsHttpHeader>) -> Result<Vec<TtsHttpHeader>, String> {
    let mut result = Vec::new();
    for header in headers {
        let name = header.name.trim().to_string();
        let value = header.value.trim().to_string();
        if name.is_empty() {
            return Err("http tts header name is empty".to_string());
        }
        result.push(TtsHttpHeader { name, value });
    }
    Ok(result)
}

#[allow(non_snake_case)]
fn normalizePipeline(
    steps: Vec<TtsHttpResponsePipelineStep>,
) -> Result<Vec<TtsHttpResponsePipelineStep>, String> {
    let mut result = Vec::new();
    for step in steps {
        let stepType = normalizePipelineStepType(&step.stepType)?;
        let headers = normalizeHeaders(step.headers)?;
        result.push(TtsHttpResponsePipelineStep {
            stepType,
            path: step.path.trim().to_string(),
            headers,
        });
    }
    Ok(result)
}

#[allow(non_snake_case)]
fn normalizePipelineStepType(stepType: &str) -> Result<String, String> {
    let trimmed = stepType.trim();
    let normalized = trimmed.to_ascii_lowercase();
    match normalized.as_str() {
        "parse_json"
        | "pick"
        | "parse_json_string"
        | "http_get"
        | "http_request_from_object"
        | "base64_decode"
        | "hex_decode" => Ok(normalized),
        _ => Err(format!(
            "unsupported http tts response pipeline step: {trimmed}"
        )),
    }
}

#[allow(non_snake_case)]
fn templateHasPlaceholder(template: &str, name: &str) -> bool {
    let needle = format!("{{{name}}}");
    template.match_indices(&needle).next().is_some()
}

#[allow(non_snake_case)]
fn templateHasTextPlaceholder(template: &str) -> bool {
    templateHasPlaceholder(template, "text") || templateHasPlaceholder(template, "textXml")
}

/// Returns the current Unix time through the platform-compatible host clock.
#[allow(non_snake_case)]
fn currentTimeMillis() -> i64 {
    operit_host_api::TimeUtils::currentTimeMillis()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(id: &str, voice: &str) -> TtsConfig {
        TtsConfig { id: id.into(), voice: voice.into(), ..defaultSystemTtsConfig(1) }
    }

    #[test]
    fn record_scan_preserves_order_and_checks_other_record_identities() {
        let mut preferences = Preferences::default();
        writeTtsConfig(&mut preferences, &config("b", "second"));
        writeTtsConfig(&mut preferences, &config("a", "first"));
        assert_eq!(readConfigList(&preferences).unwrap(), vec!["a", "b"]);
        assert_eq!(readExistingTtsConfig(&preferences, " a ").unwrap().voice, "first");
        preferences.set(&configJsonKey("broken"), serde_json::to_value(config("different", "third")).unwrap());
        assert!(readExistingTtsConfig(&preferences, "a").unwrap_err().to_string().contains("identity mismatch"));
    }

    #[test]
    fn duplicate_voice_check_normalizes_records_and_excludes_the_updated_identity() {
        let mut preferences = Preferences::default();
        writeTtsConfig(&mut preferences, &config("a", " first "));
        writeTtsConfig(&mut preferences, &config("b", "second"));
        let incoming = config("new", "first");
        assert!(assertTtsConfigVoiceDoesNotExist(&preferences, &incoming, None).unwrap_err().to_string().contains("already exists"));
        assertTtsConfigVoiceDoesNotExist(&preferences, &incoming, Some("a")).unwrap();
        assertTtsConfigVoiceDoesNotExist(&preferences, &config("new", "third"), None).unwrap();
    }

    #[tokio::test]
    /// Checks record validation and exact local model isolation against stored inventory.
    async fn full_query_validates_records_and_local_voices_are_scoped_to_model_version() {
        let root = std::env::temp_dir().join(format!("operit-tts-query-{}", Uuid::new_v4()));
        let host = std::sync::Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
        let store = PreferencesDataStore::newWithStorage(host.clone(), "runtime/tts.json");
        store.edit(|preferences| {
            writeTtsConfig(preferences, &config("b", " second "));
            writeTtsConfig(preferences, &config("a", "first"));
        }).await.unwrap();
        let manager = TtsConfigManager {
            dataStore: store,
            storage: host,
        };
        let configs = manager.getAllTtsConfigs().await.unwrap();
        assert_eq!(configs.iter().map(|config| config.id.as_str()).collect::<Vec<_>>(), vec!["a", "b"]);
        assert_eq!(configs[1].voice, "second");
        manager.dataStore.edit(|preferences| writeTtsConfig(preferences, &TtsConfig { name: String::new(), ..config("c", "third") })).await.unwrap();
        assert!(manager.getAllTtsConfigs().await.unwrap_err().contains("name is empty"));
        let mut manifest = operit_local_models::LocalModelCatalog::LocalModelCatalog::sherpaOnnxVitsTts();
        let selected = manifest.registryKey();
        let mut registry = operit_local_models::LocalModelRegistry::LocalModelRegistrySnapshot::empty();
        for version in [manifest.version.clone(), "other-version".into()] {
            manifest.version = version;
            registry.upsert(operit_local_models::LocalModelRegistry::InstalledLocalModel {
                manifest: manifest.clone(), storagePath: String::new(), installedAtMs: 0, verifiedAtMs: None,
            });
        }
        manifest.id = "other-model".into();
        manifest.driver = None;
        registry.installedModels.push(operit_local_models::LocalModelRegistry::InstalledLocalModel {
            manifest, storagePath: String::new(), installedAtMs: 0, verifiedAtMs: None,
        });
        LocalModelRegistryStore::forRuntimeStorage(manager.storage.clone()).write(&registry).await.unwrap();
        let mut local = TtsConfig { providerType: TtsProviderType::LOCAL_MODEL.into(), model: selected, ..config("local", "0") };
        let voices = manager.localModelTtsVoices(&local).unwrap();
        assert_eq!(voices.len(), 174);
        assert!(voices.iter().all(|voice| voice.model == local.model));
        manager.validateLocalModelSelection(&local).unwrap();
        local.voice = "174".into();
        assert!(manager.validateLocalModelSelection(&local).is_err());
        local.model = "missing@version".into();
        assert!(manager.localModelTtsVoices(&local).is_err());
        assert!(manager.validateLocalModelSelection(&local).is_err());
        let _ = std::fs::remove_dir_all(root);
    }
}
