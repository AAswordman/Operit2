use super::ThemeConfigManager::{validateConfig, ThemeConfig, THEME_CONFIG_PREFIX};
use super::ThemePreferenceSnapshot::{migrateLegacyThemePreferences, migrateLegacyThemeSnapshot};
use operit_host_api::RuntimeStorageHost;
use operit_store::PreferencesDataStore::{
    stringPreferencesKey, CoreNodeStateStore, Flow, Preferences, PreferencesDataStore,
    PreferencesDataStoreError,
};
use operit_util::LocaleUtils::LanguageCodes;
use operit_util::OperitPaths;
use operit_providers::chat::config::SummaryPrompt::SummaryPromptConfig;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone)]
pub struct UserPreferencesManager {
    dataStore: CoreNodeStateStore,
    userStore: PreferencesDataStore,
}

#[derive(Clone)]
pub struct PreferencesManager {
    inner: UserPreferencesManager,
}

const SUMMARY_PROMPT_KEY: &str = "conversation_summary_prompt";
const SUMMARY_PROMPT_CARDS_KEY: &str = "conversation_summary_prompt_cards";

/// Distinguishes the saved draft from the current built-in template for reset.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SummaryPromptSettings {
    pub defaults: SummaryPromptConfig,
    pub current: SummaryPromptConfig,
}

/// Reports one character card's custom summary prompt binding and effective draft.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CardSummaryPromptSettings {
    pub defaults: SummaryPromptConfig,
    pub current: SummaryPromptConfig,
    /// True when this card stores its own prompt instead of following the global default.
    pub custom: bool,
}

/// Only persist differences so untouched fields follow future template updates.
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SummaryOverrides {
    globalRules: String,
    sections: BTreeMap<String, SectionOverride>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SectionOverride {
    enabled: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    instruction: Option<String>,
}

/// Rejects malformed drafts before saving, previewing or sending them.
fn validateSummary(config: &SummaryPromptConfig) -> Result<(), PreferencesDataStoreError> {
    let defaults = SummaryPromptConfig::current_defaults();
    if config.sections.iter().map(|s| &s.id).ne(defaults.sections.iter().map(|s| &s.id))
        || config.sections.iter().any(|s| {
            s.title.contains(['\n', '\r'])
                || (s.enabled && (s.title.trim().is_empty() || s.instruction.trim().is_empty()))
        })
    {
        return Err(PreferencesDataStoreError::Message("Invalid conversation summary sections".into()));
    }
    Ok(())
}

/// Applies sparse overrides onto the active built-in template.
fn applySummaryOverrides(
    defaults: &SummaryPromptConfig,
    overrides: &SummaryOverrides,
) -> SummaryPromptConfig {
    let mut config = defaults.clone();
    config.globalRules = overrides.globalRules.clone();
    for section in &mut config.sections {
        if let Some(changes) = overrides.sections.get(&section.id) {
            section.enabled = changes.enabled;
            if let Some(title) = &changes.title {
                section.title = title.clone();
            }
            if let Some(instruction) = &changes.instruction {
                section.instruction = instruction.clone();
            }
        }
    }
    config
}

/// Persists only differences from the active built-in template.
fn buildSummaryOverrides(config: &SummaryPromptConfig) -> SummaryOverrides {
    let mut changes = SummaryOverrides {
        globalRules: config.globalRules.trim().into(),
        sections: BTreeMap::new(),
    };
    for (section, default) in config.sections.iter().zip(SummaryPromptConfig::current_defaults().sections) {
        let title = section.title.trim();
        let instruction = section.instruction.trim();
        if !section.enabled || title != default.title || instruction != default.instruction {
            changes.sections.insert(section.id.clone(), SectionOverride {
                enabled: section.enabled,
                title: (title != default.title).then(|| title.to_owned()),
                instruction: (instruction != default.instruction).then(|| instruction.to_owned()),
            });
        }
    }
    changes
}

impl UserPreferencesManager {
    /// Loads fresh preferences for both manual and automatic summary generation.
    pub(crate) async fn summaryPrompt(&self) -> Result<SummaryPromptConfig, PreferencesDataStoreError> {
        let mut config = SummaryPromptConfig::current_defaults();
        if let Some(mut saved) = self.userStore.data().await?.getTyped::<SummaryOverrides>(
            &stringPreferencesKey(SUMMARY_PROMPT_KEY),
        )? {
            config.globalRules = saved.globalRules;
            for section in &mut config.sections {
                if let Some(changes) = saved.sections.remove(&section.id) {
                    section.enabled = changes.enabled;
                    if let Some(title) = changes.title {
                        section.title = title;
                    }
                    if let Some(instruction) = changes.instruction {
                        section.instruction = instruction;
                    }
                }
            }
            validateSummary(&config)?;
        }
        Ok(config)
    }

    /// Reads this card's sparse overrides without creating a custom binding.
    async fn readCardSummaryOverrides(
        &self,
    ) -> Result<BTreeMap<String, SummaryOverrides>, PreferencesDataStoreError> {
        Ok(self
            .userStore
            .data()
            .await?
            .getTyped::<BTreeMap<String, SummaryOverrides>>(&stringPreferencesKey(
                SUMMARY_PROMPT_CARDS_KEY,
            ))?
            .unwrap_or_default())
    }

    /// Writes the complete per-card override map or removes the key when empty.
    async fn writeCardSummaryOverrides(
        &self,
        overrides: BTreeMap<String, SummaryOverrides>,
    ) -> Result<(), PreferencesDataStoreError> {
        let key = stringPreferencesKey(SUMMARY_PROMPT_CARDS_KEY);
        if overrides.is_empty() {
            self.userStore.edit(|preferences| { preferences.remove(&key); }).await
        } else {
            let value = serde_json::to_value(overrides)?;
            self.userStore.edit(|preferences| { preferences.set(&key, value) }).await
        }
    }

    /// Resolves the effective summary prompt for one optional character card.
    /// A malformed card override falls back to the global prompt instead of failing summary.
    pub(crate) async fn summaryPromptForCard(
        &self,
        cardId: Option<&str>,
    ) -> Result<SummaryPromptConfig, PreferencesDataStoreError> {
        if let Some(cardId) = cardId.map(str::trim).filter(|id| !id.is_empty()) {
            if let Ok(overrides) = self.readCardSummaryOverrides().await {
                if let Some(saved) = overrides.get(cardId) {
                    let defaults = SummaryPromptConfig::current_defaults();
                    let config = applySummaryOverrides(&defaults, saved);
                    if validateSummary(&config).is_ok() {
                        return Ok(config);
                    }
                }
            }
        }
        self.summaryPrompt().await
    }

    /// Opens the summary editor for one character card with its effective prompt.
    pub async fn getSummaryPromptSettingsForCard(
        &self,
        cardId: String,
    ) -> Result<CardSummaryPromptSettings, PreferencesDataStoreError> {
        let defaults = SummaryPromptConfig::current_defaults();
        let overrides = self.readCardSummaryOverrides().await?;
        let id = cardId.trim();
        let custom = overrides.contains_key(id);
        let current = if let Some(saved) = overrides.get(id) {
            let config = applySummaryOverrides(&defaults, saved);
            validateSummary(&config)?;
            config
        } else {
            self.summaryPrompt().await?
        };
        Ok(CardSummaryPromptSettings { defaults, current, custom })
    }

    /// Commits one character card's custom summary prompt together with its binding.
    pub async fn saveSummaryPromptForCard(
        &self,
        cardId: String,
        config: SummaryPromptConfig,
    ) -> Result<(), PreferencesDataStoreError> {
        let id = cardId.trim();
        if id.is_empty() {
            return Err(PreferencesDataStoreError::Message(
                "Conversation summary prompt card id is empty".into(),
            ));
        }
        validateSummary(&config)?;
        let mut overrides = self.readCardSummaryOverrides().await?;
        overrides.insert(id.to_string(), buildSummaryOverrides(&config));
        self.writeCardSummaryOverrides(overrides).await
    }

    /// Returns one character card to the global summary prompt.
    pub async fn clearSummaryPromptForCard(&self, cardId: String) -> Result<(), PreferencesDataStoreError> {
        let mut overrides = self.readCardSummaryOverrides().await?;
        if overrides.remove(cardId.trim()).is_some() {
            self.writeCardSummaryOverrides(overrides).await?;
        }
        Ok(())
    }

    /// Opens the summary editor with the exact template used by this runtime.
    pub async fn getSummaryPromptSettings(&self) -> Result<SummaryPromptSettings, PreferencesDataStoreError> {
        Ok(SummaryPromptSettings {
            defaults: SummaryPromptConfig::current_defaults(),
            current: self.summaryPrompt().await?,
        })
    }

    /// Renders an unsaved draft with the same composer as the final summary turn.
    pub fn previewSummaryPrompt(&self, config: SummaryPromptConfig) -> Result<String, PreferencesDataStoreError> {
        validateSummary(&config)?;
        Ok(config.instruction(false))
    }

    /// Commits all edits together or removes the preference on reset.
    pub async fn saveSummaryPrompt(&self, config: SummaryPromptConfig) -> Result<(), PreferencesDataStoreError> {
        validateSummary(&config)?;
        let changes = buildSummaryOverrides(&config);
        let key = stringPreferencesKey(SUMMARY_PROMPT_KEY);
        if changes.sections.is_empty() && changes.globalRules.is_empty() {
            self.userStore.edit(|preferences| { preferences.remove(&key); }).await
        } else {
            let value = serde_json::to_value(changes)?;
            self.userStore.edit(|preferences| preferences.set(&key, value)).await
        }
    }

    pub const DEFAULT_LANGUAGE: &'static str = LanguageCodes::AUTO;

    /// Opens application language backed by an explicit runtime storage host.
    pub fn withStorage(storage: Arc<dyn RuntimeStorageHost>) -> Self {
        Self {
            userStore: Self::store(storage.clone()),
            dataStore: Self::languageStore(storage),
        }
    }

    /// Opens device-local language storage without creating Space sync operations.
    pub(crate) fn languageStore(storage: Arc<dyn RuntimeStorageHost>) -> CoreNodeStateStore {
        CoreNodeStateStore::newWithStorage(
            storage,
            operit_util::RuntimeStorageLayout::APP_LANGUAGE_PREFERENCES_PATH,
        )
    }

    /// Opens the single versioned owner of global user and appearance preferences.
    pub(crate) fn store(storage: Arc<dyn RuntimeStorageHost>) -> PreferencesDataStore {
        PreferencesDataStore::newWithStorage(storage, OperitPaths::USER_PREFERENCES_PATH)
            .withMigration(5, Self::migration)
    }

    /// Applies user preference migrations through the shared transaction context.
    fn migration(
        from: u32,
        context: &mut operit_store::Transaction::migration::Context,
    ) -> Result<(), PreferencesDataStoreError> {
        if from == 2 {
            operit_store::Transaction::Rule::SplitRecords {
                key: "theme_configs".into(),
                prefix: THEME_CONFIG_PREFIX.into(),
                identity: "id".into(),
            }
            .apply(context)
            .map_err(PreferencesDataStoreError::Message)
        } else {
            context.map_preferences(from, &Self::migratePreferences)
        }
    }

    /// Applies each versioned migration owned by the user preferences file.
    pub(crate) fn migratePreferences(
        version: u32,
        preferences: &mut Preferences,
    ) -> Result<(), PreferencesDataStoreError> {
        match version {
            0 => Ok(()),
            1 => {
                let key = stringPreferencesKey("long_pasted_text_input_enabled");
                if let Some(encoded) = preferences.getTyped::<String>(&key)? {
                    preferences.set(&key, serde_json::from_str::<bool>(&encoded)?);
                }
                let key = stringPreferencesKey("long_pasted_text_input_threshold");
                if let Some(encoded) = preferences.getTyped::<String>(&key)? {
                    preferences.set(&key, serde_json::from_str::<i32>(&encoded)?);
                }
                let key = stringPreferencesKey("theme_configs");
                if let Some(encoded) = preferences.getTyped::<String>(&key)? {
                    let configs: Vec<ThemeConfig> = serde_json::from_str(&encoded)?;
                    preferences.set(&key, serde_json::to_value(configs)?);
                }
                let key = stringPreferencesKey("active_theme_config_id");
                if let Some(encoded) = preferences.getTyped::<String>(&key)? {
                    let selection: Option<String> = serde_json::from_str(&encoded)?;
                    preferences.set(&key, serde_json::to_value(selection)?);
                }
                Ok(())
            }
            2 => operit_store::Transaction::migration::Definition::new(Self::migration)
                .state(2, preferences),
            3 => {
                migrateLegacyThemePreferences(preferences, false)?;
                let records = preferences
                    .iterEntries()
                    .filter(|(key, _)| key.starts_with(THEME_CONFIG_PREFIX))
                    .map(|(key, value)| (key.to_string(), value.clone()))
                    .collect::<Vec<_>>();
                for (key, value) in records {
                    let mut config: ThemeConfig = serde_json::from_value(value)?;
                    migrateLegacyThemeSnapshot(&mut config.snapshot)?;
                    validateConfig(&config)?;
                    preferences.set(&stringPreferencesKey(&key), serde_json::to_value(config)?);
                }
                Ok(())
            }
            4 => {
                if let Some(style) =
                    preferences.getTyped::<String>(&stringPreferencesKey("chat_style"))?
                {
                    for name in ["user_chat_style", "ai_chat_style"] {
                        let key = stringPreferencesKey(name);
                        if !preferences.contains(&key) {
                            preferences.set(&key, style.clone());
                        }
                    }
                }
                let records = preferences
                    .iterEntries()
                    .filter(|(key, _)| key.starts_with(THEME_CONFIG_PREFIX))
                    .map(|(key, value)| (key.to_string(), value.clone()))
                    .collect::<Vec<_>>();
                for (key, value) in records {
                    let mut config: ThemeConfig = serde_json::from_value(value)?;
                    if let Some(style) = config.snapshot.get("chatStyle").cloned() {
                        for name in ["userChatStyle", "aiChatStyle"] {
                            config
                                .snapshot
                                .entry(name.to_string())
                                .or_insert_with(|| style.clone());
                        }
                    }
                    validateConfig(&config)?;
                    preferences.set(&stringPreferencesKey(&key), serde_json::to_value(config)?);
                }
                Ok(())
            }
            from => Err(PreferencesDataStoreError::MissingMigration { from, to: from + 1 }),
        }
    }

    #[allow(non_snake_case)]
    /// Observes the selected application language code.
    pub fn appLanguage(&self) -> Flow<String> {
        self.dataStore.dataFlow().mapResult(|preferences| {
            Ok(preferences
                .getTyped::<String>(&stringPreferencesKey("app_language"))?
                .unwrap_or_else(|| Self::DEFAULT_LANGUAGE.to_string()))
        })
    }

    #[allow(non_snake_case)]
    /// Saves the selected application language code.
    pub async fn saveAppLanguage(&self, languageCode: String) -> Result<(), PreferencesDataStoreError> {
        self.dataStore.edit(|preferences| {
            preferences.set(&stringPreferencesKey("app_language"), languageCode.clone());
        }).await
    }

    #[allow(non_snake_case)]
    /// Reads the selected application language code.
    pub fn getCurrentLanguage(&self) -> Result<String, PreferencesDataStoreError> {
        self.appLanguage().first()
    }
}

impl PreferencesManager {
    /// Opens the preferences facade backed by an explicit runtime storage host.
    pub fn withStorage(storage: Arc<dyn RuntimeStorageHost>) -> Self {
        Self {
            inner: UserPreferencesManager::withStorage(storage),
        }
    }

    #[allow(non_snake_case)]
    /// Observes the selected application language code.
    pub fn appLanguage(&self) -> Flow<String> {
        self.inner.appLanguage()
    }

    #[allow(non_snake_case)]
    /// Saves the selected application language code.
    pub async fn saveAppLanguage(&self, languageCode: String) -> Result<(), PreferencesDataStoreError> {
        self.inner.saveAppLanguage(languageCode).await
    }

    #[allow(non_snake_case)]
    /// Reads the selected application language code.
    pub fn getCurrentLanguage(&self) -> Result<String, PreferencesDataStoreError> {
        self.inner.getCurrentLanguage()
    }
}
