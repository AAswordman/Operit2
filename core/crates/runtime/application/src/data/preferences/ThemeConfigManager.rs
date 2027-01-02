
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use operit_host_api::RuntimeStorageHost;
use operit_host_api::TimeUtils::tryCurrentTimeMillis;
use operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore;
use operit_util::RuntimeStorageLayout::{RUNTIME_SYNC_DIR_PATH, RUNTIME_THEME_ASSETS_DIR_PATH};
use operit_store::PreferencesDataStore::{
    stringPreferencesKey, Flow, Preferences, PreferencesDataStore, PreferencesDataStoreError,
};
use operit_util::OperitPaths;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::ThemePreferenceSnapshot::{
    assertThemePreferenceSnapshot, migrationThemeDefaults, pluginUiPreferenceEdits,
    pluginUiStyleFromSnapshot, readThemePreferenceSnapshot, validateThemePreferenceKeys,
    validateThemePreferenceSnapshot, writeThemePreferenceSnapshot,
};

pub(super) const THEME_CONFIG_PREFIX: &str = "theme_config_";
pub(super) const ACTIVE_THEME_CONFIG_ID_KEY: &str = "active_theme_config_id";

/// Stores one independent named appearance configuration with a complete Flutter snapshot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeConfig {
    pub id: String,
    pub name: String,
    pub snapshot: BTreeMap<String, Value>,
    pub createdAt: i64,
    pub updatedAt: i64,
}

/// Observes the named catalog and its nullable active selection from one committed preference state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeConfigState {
    pub configs: Vec<ThemeConfig>,
    pub activeThemeConfigId: Option<String>,
}

/// Owns named themes in the same runtime-bound store as ordinary application appearance.
#[derive(Clone)]
pub struct ThemeConfigManager {
    dataStore: PreferencesDataStore,
    storage: Arc<dyn RuntimeStorageHost>,
}

impl ThemeConfigManager {
    /// Opens ordinary user preferences through the owning runtime's actual storage host.
    pub fn new(storageHost: Arc<dyn RuntimeStorageHost>) -> Self {
        Self {
            storage: storageHost.clone(),
            dataStore: super::UserPreferencesManager::UserPreferencesManager::store(storageHost),
        }
    }

    /// Only released references are candidates during edits. Other imports may still be in progress.
    async fn editTheme<T>(
        &self,
        edit: impl FnOnce(&mut Preferences) -> Result<T, PreferencesDataStoreError>,
    ) -> Result<T, PreferencesDataStoreError> {
        let (result, released) = self.dataStore.try_edit_result(|preferences| {
            let mut before = assetPaths(preferences);
            let result = edit(preferences)?;
            if !before.is_empty() {
                for path in assetPaths(preferences) {
                    before.remove(&path);
                }
            }
            Ok::<_, PreferencesDataStoreError>((result, before))
        }).await?;
        if !released.is_empty() {
            self.collectAssets(Some(released)).await;
        }
        Ok(result)
    }

    /// Recheck committed references under the preference transaction before publishing deletions.
    /// Startup also covers abandoned imports and old sync records without a local file.
    pub(super) async fn collectAssets(&self, released: Option<BTreeSet<String>>) {
        let files = RuntimeFileSyncStore::new(self.storage.clone(), RUNTIME_SYNC_DIR_PATH);
        let cleanup = self.dataStore.inspectCommitted(async |preferences| {
            if operit_store::Transaction::preference::has_pending_changes(&self.dataStore).await? {
                return Ok(());
            }
            readState(preferences)?;
            let mut candidates = match released {
                Some(paths) => paths,
                None => {
                    let dir = RUNTIME_THEME_ASSETS_DIR_PATH;
                    let mut paths = files.liveFilePaths(dir).await.map_err(PreferencesDataStoreError::Message)?;
                    if self.storage.exists(dir)? {
                        paths.extend(self.storage.list(dir)?.into_iter()
                            .filter(|entry| !entry.isDirectory).map(|entry| entry.path));
                    }
                    paths
                }
            };
            for path in assetPaths(preferences) {
                candidates.remove(&path);
            }
            for path in candidates.iter().filter(|path| isThemeAsset(path)) {
                files.deleteOrdinary(path).await.map_err(PreferencesDataStoreError::Message)?;
            }
            Ok::<_, PreferencesDataStoreError>(())
        }).await;
        if let Err(error) = cleanup {
            operit_util::AppLogger::AppLogger::w("ThemeConfigManager", &format!("Theme asset cleanup failed: {error}"));
        }
    }

    /// Lists every complete validated named theme without creating initial catalog entries.
    pub async fn list(&self) -> Result<Vec<ThemeConfig>, PreferencesDataStoreError> {
        Ok(readState(&self.dataStore.data().await?)?.configs)
    }

    /// Reads one existing named theme and rejects unknown or deleted identifiers.
    pub async fn get(&self, id: String) -> Result<ThemeConfig, PreferencesDataStoreError> {
        let state = readState(&self.dataStore.data().await?)?;
        Ok(findConfig(&state, &id)?.clone())
    }

    /// Creates a complete named theme without changing the current application appearance.
    pub async fn create(
        &self,
        name: String,
        snapshot: BTreeMap<String, Value>,
    ) -> Result<ThemeConfig, PreferencesDataStoreError> {
        let now = tryCurrentTimeMillis().map_err(PreferencesDataStoreError::Message)?;
        let config = ThemeConfig {
            id: Uuid::new_v4().to_string(),
            name,
            snapshot,
            createdAt: now,
            updatedAt: now,
        };
        validateConfig(&config)?;
        self.editTheme(|preferences| {
            let mut state = readState(preferences)?;
            if state
                .configs
                .iter()
                .any(|existing| existing.id == config.id)
            {
                return Err(PreferencesDataStoreError::Message(format!(
                    "Theme configuration identifier already exists: {}",
                    config.id
                )));
            }
            state.configs.push(config.clone());
            writeState(preferences, &state)?;
            Ok(config)
        }).await
    }

    /// Imports usable legacy themes, preserves edited targets and removes unreferenced migration artifacts.
    pub(crate) async fn importLegacyConfigurations(
        &self,
        configs: &[ThemeConfig],
        active_id: Option<&str>,
        abandoned: &[ThemeConfig],
    ) -> Result<BTreeSet<String>, PreferencesDataStoreError> {
        self.editTheme(|preferences| {
            let active_key = stringPreferencesKey(ACTIVE_THEME_CONFIG_ID_KEY);
            for config in abandoned {
                let key = stringPreferencesKey(&format!("{THEME_CONFIG_PREFIX}{}", config.id));
                if preferences.get(&key) == Some(&serde_json::to_value(config)?) {
                    preferences.remove(&key);
                    if preferences.get(&active_key).and_then(Value::as_str)
                        == Some(config.id.as_str())
                    {
                        preferences.set(&active_key, Value::Null);
                    }
                }
            }
            let mut imported = BTreeSet::new();
            for config in configs {
                if validateConfig(config).is_err() {
                    continue;
                }
                let key = stringPreferencesKey(&format!("{THEME_CONFIG_PREFIX}{}", config.id));
                let value = serde_json::to_value(config)?;
                match preferences.get(&key) {
                    Some(saved) if saved != &value => continue,
                    Some(_) => {}
                    None => preferences.set(&key, value),
                }
                imported.insert(config.id.clone());
            }
            // An explicit new-domain selection belongs to the user, including custom appearance.
            if !preferences.contains(&active_key) {
                if let Some(config) = configs.iter().find(|config| {
                    Some(config.id.as_str()) == active_id && imported.contains(&config.id)
                }) {
                    writeThemePreferenceSnapshot(preferences, &config.snapshot)?;
                    preferences.set(&active_key, serde_json::to_value(&config.id)?);
                }
            }
            Ok(imported)
        }).await
    }

    /// Updates a named theme and its active ordinary appearance in one preference commit.
    pub async fn update(
        &self,
        id: String,
        name: String,
        snapshot: BTreeMap<String, Value>,
    ) -> Result<ThemeConfig, PreferencesDataStoreError> {
        validateThemePreferenceSnapshot(&snapshot)?;
        self.editTheme(|preferences| {
            let mut state = readState(preferences)?;
            let index = findConfigIndex(&state, &id)?;
            let config = ThemeConfig {
                id: id.clone(),
                name,
                snapshot,
                createdAt: state.configs[index].createdAt,
                updatedAt: tryCurrentTimeMillis().map_err(PreferencesDataStoreError::Message)?,
            };
            validateConfig(&config)?;
            if state.activeThemeConfigId.as_deref() == Some(id.as_str()) {
                writeThemePreferenceSnapshot(preferences, &config.snapshot)?;
            }
            state.configs[index] = config.clone();
            writeState(preferences, &state)?;
            Ok(config)
        }).await
    }

    /// Renames a saved theme in one transaction while preserving its latest appearance and selection.
    pub async fn rename(
        &self,
        id: String,
        name: String,
    ) -> Result<ThemeConfig, PreferencesDataStoreError> {
        self.editTheme(|preferences| {
            let mut state = readState(preferences)?;
            let index = findConfigIndex(&state, &id)?;
            let mut config = state.configs[index].clone();
            config.name = name;
            config.updatedAt =
                tryCurrentTimeMillis().map_err(PreferencesDataStoreError::Message)?;
            validateConfig(&config)?;
            state.configs[index] = config.clone();
            writeState(preferences, &state)?;
            Ok(config)
        }).await
    }

    /// Deletes an inactive named theme and rejects deletion of the active selection.
    pub async fn delete(&self, id: String) -> Result<(), PreferencesDataStoreError> {
        self.editTheme(|preferences| {
            let mut state = readState(preferences)?;
            let index = findConfigIndex(&state, &id)?;
            if state.activeThemeConfigId.as_deref() == Some(id.as_str()) {
                return Err(PreferencesDataStoreError::Message(format!(
                    "Cannot delete active theme configuration {id}; explicitly select another theme or custom appearance first"
                )));
            }
            state.configs.remove(index);
            writeState(preferences, &state)
        }).await
    }

    /// Applies a complete named theme and its selection in one ordinary preference commit.
    pub async fn apply(&self, id: String) -> Result<ThemeConfig, PreferencesDataStoreError> {
        self.editTheme(|preferences| {
            let mut state = readState(preferences)?;
            let config = findConfig(&state, &id)?.clone();
            writeThemePreferenceSnapshot(preferences, &config.snapshot)?;
            state.activeThemeConfigId = Some(config.id.clone());
            writeState(preferences, &state)?;
            Ok(config)
        }).await
    }

    /// Reads the active named theme, or null for explicitly ordinary custom appearance.
    pub async fn getActive(&self) -> Result<Option<ThemeConfig>, PreferencesDataStoreError> {
        let state = readState(&self.dataStore.data().await?)?;
        match &state.activeThemeConfigId {
            Some(id) => Ok(Some(findConfig(&state, id)?.clone())),
            None => Ok(None),
        }
    }

    /// Observes committed catalog and selection changes from the shared preference store.
    pub fn watch(&self) -> Flow<ThemeConfigState> {
        self.dataStore
            .dataFlow()
            .mapResult(|preferences| readState(&preferences))
    }

    /// Saves complete ordinary appearance and synchronizes an active named theme in the same commit.
    pub async fn saveAppearance(
        &self,
        snapshot: BTreeMap<String, Value>,
    ) -> Result<Option<ThemeConfig>, PreferencesDataStoreError> {
        validateThemePreferenceSnapshot(&snapshot)?;
        self.editTheme(|preferences| commitAppearance(preferences, &snapshot)).await
    }

    /// Atomically edits ordinary appearance and its active named configuration without losing independent changes.
    pub async fn patchAppearance(
        &self,
        initialSnapshot: BTreeMap<String, Value>,
        values: BTreeMap<String, Value>,
        removeKeys: Vec<String>,
    ) -> Result<Option<ThemeConfig>, PreferencesDataStoreError> {
        validateThemePreferenceSnapshot(&initialSnapshot)?;
        validateThemePreferenceKeys(
            values
                .keys()
                .map(String::as_str)
                .chain(removeKeys.iter().map(String::as_str)),
        )?;
        if removeKeys.iter().any(|key| values.contains_key(key)) {
            return Err(PreferencesDataStoreError::Message(
                "An appearance key cannot be set and removed in the same edit".to_string(),
            ));
        }
        self.editTheme(|preferences| {
            let mut changed = preferences.clone();
            for key in &removeKeys {
                changed.remove(&stringPreferencesKey(key));
            }
            for (key, value) in &values {
                changed.set(&stringPreferencesKey(key), value.clone());
            }
            if values.contains_key("theme_mode") {
                changed.remove(&stringPreferencesKey("use_system_theme"));
            }
            let snapshot = readThemePreferenceSnapshot(&changed, &initialSnapshot)?;
            commitAppearance(preferences, &snapshot)
        }).await
    }

    /// Explicitly selects ordinary custom appearance without choosing or creating a named theme.
    pub async fn useCustomAppearance(
        &self,
        snapshot: BTreeMap<String, Value>,
    ) -> Result<(), PreferencesDataStoreError> {
        validateThemePreferenceSnapshot(&snapshot)?;
        self.editTheme(|preferences| {
            let mut state = readState(preferences)?;
            writeThemePreferenceSnapshot(preferences, &snapshot)?;
            state.activeThemeConfigId = None;
            writeState(preferences, &state)
        }).await
    }

    /// Reads the plugin-owned UI style with neutral defaults applied.
    pub async fn pluginUiStyle(
        &self,
    ) -> Result<BTreeMap<String, Value>, PreferencesDataStoreError> {
        let preferences = self.dataStore.data().await?;
        let snapshot = readThemePreferenceSnapshot(&preferences, &migrationThemeDefaults()?)?;
        Ok(pluginUiStyleFromSnapshot(&snapshot))
    }

    /// Patches or resets plugin-owned UI style fields without altering host appearance.
    pub async fn patchPluginUiStyle(
        &self,
        values: BTreeMap<String, Value>,
        remove_keys: Vec<String>,
    ) -> Result<Option<ThemeConfig>, PreferencesDataStoreError> {
        let (pref_values, pref_remove) = pluginUiPreferenceEdits(&values, &remove_keys)?;
        self.patchAppearance(migrationThemeDefaults()?, pref_values, pref_remove)
            .await
    }
}

/// Only direct files in the dedicated import directory belong to the theme pool.
fn isThemeAsset(path: &str) -> bool {
    path.rsplit_once('/').is_some_and(|(dir, name)| dir == RUNTIME_THEME_ASSETS_DIR_PATH
        && !matches!(name, "" | "." | "..") && !name.contains('\\'))
}

/// Ordinary fields and all saved snapshots retain assets even when a feature is disabled.
fn assetPaths(preferences: &Preferences) -> BTreeSet<String> {
    let ordinary = super::ThemePreferenceSnapshot::snapshotFields()
        .filter_map(|field| preferences.get(&stringPreferencesKey(field.preference_key)));
    let saved = preferences.iterEntries()
        .filter(|(key, _)| key.starts_with(THEME_CONFIG_PREFIX))
        .filter_map(|(_, value)| value["snapshot"].as_object())
        .flat_map(|snapshot| snapshot.values());
    ordinary.chain(saved).filter_map(Value::as_str).map(str::trim)
        .filter(|path| isThemeAsset(path)).map(str::to_owned).collect()
}

/// Commits a complete appearance and updates the active saved theme in the same preference transaction.
fn commitAppearance(
    preferences: &mut Preferences,
    snapshot: &BTreeMap<String, Value>,
) -> Result<Option<ThemeConfig>, PreferencesDataStoreError> {
    let mut state = readState(preferences)?;
    let updated = match state.activeThemeConfigId.clone() {
        Some(id) => {
            let index = findConfigIndex(&state, &id)?;
            let config = ThemeConfig {
                snapshot: snapshot.clone(),
                updatedAt: tryCurrentTimeMillis().map_err(PreferencesDataStoreError::Message)?,
                ..state.configs[index].clone()
            };
            validateConfig(&config)?;
            state.configs[index] = config.clone();
            Some(config)
        }
        None => None,
    };
    writeThemePreferenceSnapshot(preferences, snapshot)?;
    writeState(preferences, &state)?;
    Ok(updated)
}

/// Adopts old ordinary preferences during the versioned startup migration only.
pub(super) fn migrateUnboundAppearance(
    preferences: &mut Preferences,
) -> Result<(), PreferencesDataStoreError> {
    let mut state = readState(preferences)?;
    if let Some(id) = &state.activeThemeConfigId {
        // The selected theme owns its mode and appearance, including old global overrides.
        writeThemePreferenceSnapshot(preferences, &findConfig(&state, id)?.snapshot)?;
        return Ok(());
    }
    let initial = super::ThemePreferenceSnapshot::migrationThemeDefaults()?;
    let normalize = |mut snapshot: BTreeMap<String, Value>| {
        let style = snapshot
            .remove("chatStyle")
            .unwrap_or(Value::String("cursor".into()));
        for role in ["userChatStyle", "aiChatStyle"] {
            snapshot
                .entry(role.to_string())
                .or_insert_with(|| style.clone());
        }
        snapshot
    };
    let snapshot = normalize(readThemePreferenceSnapshot(preferences, &initial)?);
    let id = if let Some(config) = state
        .configs
        .iter()
        .find(|config| normalize(config.snapshot.clone()) == snapshot)
    {
        config.id.clone()
    } else {
        let id = Uuid::new_v4().to_string();
        let now = tryCurrentTimeMillis().map_err(PreferencesDataStoreError::Message)?;
        let name = match preferences
            .get(&stringPreferencesKey("app_language"))
            .and_then(Value::as_str)
        {
            Some(language) if language.starts_with("zh") => "默认主题",
            _ => "Default theme",
        };
        state.configs.push(ThemeConfig {
            id: id.clone(),
            name: name.to_string(),
            snapshot: snapshot.clone(),
            createdAt: now,
            updatedAt: now,
        });
        id
    };
    writeThemePreferenceSnapshot(preferences, &findConfig(&state, &id)?.snapshot)?;
    state.activeThemeConfigId = Some(id);
    writeState(preferences, &state)
}

/// Reads and validates the saved catalog independently of the current ordinary appearance.
fn readState(preferences: &Preferences) -> Result<ThemeConfigState, PreferencesDataStoreError> {
    // Each identity has its own synchronized record; malformed records remain errors.
    let mut configs = Vec::new();
    for (key, value) in preferences.iterEntries() {
        if let Some(id) = key.strip_prefix(THEME_CONFIG_PREFIX) {
            let config: ThemeConfig = serde_json::from_value(value.clone())?;
            if config.id != id {
                return Err(PreferencesDataStoreError::Message(format!(
                    "Theme record identity mismatch: {key}"
                )));
            }
            configs.push(config);
        }
    }
    configs.sort_by(|left, right| {
        left.createdAt.cmp(&right.createdAt).then(left.id.cmp(&right.id))
    });
    let activeThemeConfigId =
        match preferences.get(&stringPreferencesKey(ACTIVE_THEME_CONFIG_ID_KEY)) {
            Some(value) => serde_json::from_value::<Option<String>>(value.clone())?,
            None => None,
        };
    let state = ThemeConfigState {
        configs,
        activeThemeConfigId,
    };
    validateState(&state)?;
    Ok(state)
}

/// Writes the catalog and selection without storing a second active appearance snapshot.
fn writeState(
    preferences: &mut Preferences,
    state: &ThemeConfigState,
) -> Result<(), PreferencesDataStoreError> {
    validateState(state)?;
    if let Some(id) = &state.activeThemeConfigId {
        assertThemePreferenceSnapshot(preferences, &findConfig(state, id)?.snapshot)?;
    }
    let ids = state.configs.iter().map(|config| config.id.as_str()).collect::<BTreeSet<_>>();
    let keys = preferences.iterEntries()
        .filter_map(|(key, _)| {
            let id = key.strip_prefix(THEME_CONFIG_PREFIX)?;
            (!ids.contains(id)).then(|| key.to_owned())
        })
        .collect::<Vec<_>>();
    for key in keys {
        preferences.remove(&stringPreferencesKey(&key));
    }
    for config in &state.configs {
        preferences.set(
            &stringPreferencesKey(&format!("{THEME_CONFIG_PREFIX}{}", config.id)),
            serde_json::to_value(config)?,
        );
    }
    preferences.set(
        &stringPreferencesKey(ACTIVE_THEME_CONFIG_ID_KEY),
        serde_json::to_value(&state.activeThemeConfigId)?,
    );
    Ok(())
}

/// Rejects duplicate configuration IDs, invalid records and dangling active selections.
fn validateState(state: &ThemeConfigState) -> Result<(), PreferencesDataStoreError> {
    let mut ids = BTreeSet::new();
    for config in &state.configs {
        validateConfig(config)?;
        if !ids.insert(&config.id) {
            return Err(PreferencesDataStoreError::Message(format!(
                "Duplicate theme configuration identifier: {}",
                config.id
            )));
        }
    }
    if let Some(id) = &state.activeThemeConfigId {
        findConfig(state, id)?;
    }
    Ok(())
}

/// Validates the complete saved snapshot and host-assigned record metadata.
pub(super) fn validateConfig(config: &ThemeConfig) -> Result<(), PreferencesDataStoreError> {
    validateIdentifier(&config.id)?;
    if config.name.trim().is_empty() {
        return Err(PreferencesDataStoreError::Message(
            "Theme configuration name must not be blank".to_string(),
        ));
    }
    if config.createdAt < 0 || config.updatedAt < config.createdAt {
        return Err(PreferencesDataStoreError::Message(format!(
            "Invalid theme configuration timestamps: {}",
            config.id
        )));
    }
    validateThemePreferenceSnapshot(&config.snapshot)
}

/// Rejects blank configuration IDs without changing the caller's identifier.
fn validateIdentifier(id: &str) -> Result<(), PreferencesDataStoreError> {
    if id.trim().is_empty() {
        return Err(PreferencesDataStoreError::Message(
            "Theme configuration identifier must not be blank".to_string(),
        ));
    }
    Ok(())
}

/// Locates exactly one validated configuration index or reports its missing identifier.
fn findConfigIndex(state: &ThemeConfigState, id: &str) -> Result<usize, PreferencesDataStoreError> {
    validateIdentifier(id)?;
    state
        .configs
        .iter()
        .position(|config| config.id == id)
        .ok_or_else(|| {
            PreferencesDataStoreError::Message(format!("Theme configuration not found: {id}"))
        })
}

/// Borrows one existing configuration without substituting another theme.
fn findConfig<'a>(
    state: &'a ThemeConfigState,
    id: &str,
) -> Result<&'a ThemeConfig, PreferencesDataStoreError> {
    Ok(&state.configs[findConfigIndex(state, id)?])
}

#[cfg(test)]
#[path = "ThemeConfigManager.tests.rs"]
mod tests;
