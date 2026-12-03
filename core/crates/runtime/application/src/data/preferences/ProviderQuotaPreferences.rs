#![allow(non_snake_case)]

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use operit_host_api::RuntimeStorageHost;
use operit_model::ProviderQuota::{
    mask_api_key_fingerprint, ProviderCheckinRecord, ProviderLocalBudget, ProviderQuotaProbeConfig,
    ProviderQuotaSnapshot,
};
use operit_store::PreferencesDataStore::{
    CoreNodeStateStore, Preferences, PreferencesDataStore, PreferencesDataStoreError,
    stringPreferencesKey,
};
use operit_util::RuntimeStorageLayout::{
    PROVIDER_QUOTA_PREFERENCES_PATH, RUNTIME_DEVICE_PROVIDER_QUOTA_PATH,
};

use super::ModelConfigManager::ModelConfigManager;

const SNAPSHOT_KEY_PREFIX: &str = "snapshot_";
const BUDGET_KEY_PREFIX: &str = "budget_";
const PROBE_CONFIG_KEY_PREFIX: &str = "probe_config_";
const CHECKIN_AUTO_KEY_PREFIX: &str = "checkin_auto_";
const CHECKIN_RECORD_KEY_PREFIX: &str = "checkin_last_";

/// Whether Core presses one provider's vendor check-in by itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct ProviderCheckinAuto {
    providerId: String,
    enabled: bool,
}

/// Owns Space-synced sanitized provider quota snapshots, probe configs, and local budget caps.
pub struct ProviderQuotaPreferences {
    dataStore: PreferencesDataStore,
    deviceDataStore: CoreNodeStateStore,
    modelConfigManager: ModelConfigManager,
}

impl ProviderQuotaPreferences {
    /// Opens the provider quota preference store backed by an explicit runtime storage host.
    pub fn withStorage(storage: Arc<dyn RuntimeStorageHost>) -> Self {
        Self {
            dataStore: Self::store(storage.clone()),
            deviceDataStore: CoreNodeStateStore::newWithStorage(
                storage.clone(),
                RUNTIME_DEVICE_PROVIDER_QUOTA_PATH,
            ),
            modelConfigManager: ModelConfigManager::withStorage(storage),
        }
    }

    /// Opens this module's Space-synced preference store.
    pub(crate) fn store(storage: Arc<dyn RuntimeStorageHost>) -> PreferencesDataStore {
        PreferencesDataStore::newWithStorage(storage, PROVIDER_QUOTA_PREFERENCES_PATH)
    }

    /// Lists persisted provider quota snapshots for configured profiles, from their owning stores.
    pub fn listSnapshots(&self) -> Result<Vec<ProviderQuotaSnapshot>, String> {
        self.readScopedPrefixedValues(SNAPSHOT_KEY_PREFIX)
    }

    /// Saves one sanitized provider quota snapshot without storing raw API keys.
    pub fn saveSnapshot(&self, snapshot: &ProviderQuotaSnapshot) -> Result<(), String> {
        let mut sanitized = snapshot.clone();
        for key in &mut sanitized.keySnapshots {
            key.keyFingerprint = mask_or_keep_fingerprint(&key.keyFingerprint);
        }
        let key = stringPreferencesKey(&format!("{SNAPSHOT_KEY_PREFIX}{}", sanitized.providerId));
        let encoded = serde_json::to_string(&sanitized).map_err(|error| error.to_string())?;
        self.editProvider(&sanitized.providerId, move |preferences| {
            preferences.set(&key, encoded);
        })
    }

    /// Lists every user-configured provider local spending budget in this Space.
    pub fn listBudgets(&self) -> Result<Vec<ProviderLocalBudget>, String> {
        self.readScopedPrefixedValues(BUDGET_KEY_PREFIX)
    }

    /// Saves or updates a provider local budget cap.
    pub fn saveBudget(&self, budget: &ProviderLocalBudget) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{BUDGET_KEY_PREFIX}{}", budget.providerId));
        let encoded = serde_json::to_string(budget).map_err(|error| error.to_string())?;
        self.editProvider(&budget.providerId, move |preferences| {
            preferences.set(&key, encoded);
        })
    }

    /// Removes a provider local budget cap.
    pub fn deleteBudget(&self, providerId: &str) -> Result<(), String> {
        self.deleteFromStores(BUDGET_KEY_PREFIX, providerId)
    }

    /// Lists every per-provider quota probe configuration.
    pub fn listProbeConfigs(&self) -> Result<Vec<ProviderQuotaProbeConfig>, String> {
        self.readScopedPrefixedValues(PROBE_CONFIG_KEY_PREFIX)
    }

    /// Saves one per-provider quota probe configuration.
    pub fn saveProbeConfig(&self, config: &ProviderQuotaProbeConfig) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{PROBE_CONFIG_KEY_PREFIX}{}", config.providerId));
        let encoded = serde_json::to_string(config).map_err(|error| error.to_string())?;
        self.editProvider(&config.providerId, move |preferences| {
            preferences.set(&key, encoded);
        })
    }

    /// Lists every provider whose automatic check-in switch is saved.
    pub fn listCheckinAuto(&self) -> Result<Vec<(String, bool)>, String> {
        Ok(self
            .readScopedPrefixedValues::<ProviderCheckinAuto>(CHECKIN_AUTO_KEY_PREFIX)?
            .into_iter()
            .map(|entry| (entry.providerId, entry.enabled))
            .collect())
    }

    /// Saves one provider's automatic check-in switch.
    pub fn saveCheckinAuto(&self, providerId: &str, enabled: bool) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{CHECKIN_AUTO_KEY_PREFIX}{providerId}"));
        let encoded = serde_json::to_string(&ProviderCheckinAuto { providerId: providerId.to_string(), enabled })
            .map_err(|error| error.to_string())?;
        self.editProvider(providerId, move |preferences| {
            preferences.set(&key, encoded);
        })
    }

    /// Removes one provider's automatic check-in switch.
    pub fn deleteCheckinAuto(&self, providerId: &str) -> Result<(), String> {
        self.deleteFromStores(CHECKIN_AUTO_KEY_PREFIX, providerId)
    }

    /// Lists the latest check-in answer saved for each provider.
    pub fn listCheckinRecords(&self) -> Result<Vec<ProviderCheckinRecord>, String> {
        self.readScopedPrefixedValues(CHECKIN_RECORD_KEY_PREFIX)
    }

    /// Saves one provider's latest check-in answer.
    pub fn saveCheckinRecord(&self, record: &ProviderCheckinRecord) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{CHECKIN_RECORD_KEY_PREFIX}{}", record.providerId));
        let encoded = serde_json::to_string(record).map_err(|error| error.to_string())?;
        self.editProvider(&record.providerId, move |preferences| {
            preferences.set(&key, encoded);
        })
    }

    /// Removes one provider's check-in answer.
    pub fn deleteCheckinRecord(&self, providerId: &str) -> Result<(), String> {
        self.deleteFromStores(CHECKIN_RECORD_KEY_PREFIX, providerId)
    }

    fn configuredProviderScopes(&self) -> Result<BTreeMap<String, bool>, String> {
        let profiles = self
            .modelConfigManager
            .getProviderProfiles()
            .map_err(|error| error.to_string())?;
        profiles
            .into_iter()
            .map(|provider| {
                let deviceScoped = self
                    .modelConfigManager
                    .providerIsDeviceScoped(&provider)
                    .map_err(|error| error.to_string())?;
                Ok((provider.id, deviceScoped))
            })
            .collect()
    }

    fn editProvider<F>(&self, providerId: &str, edit: F) -> Result<(), String>
    where
        F: FnOnce(&mut Preferences),
    {
        let deviceScoped = self
            .configuredProviderScopes()?
            .remove(providerId)
            .ok_or_else(|| format!("Provider profile not found: {providerId}"))?;
        let result = if deviceScoped {
            self.deviceDataStore.edit(edit)
        } else {
            self.dataStore.edit(edit)
        };
        result.map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    fn deleteFromStores(&self, prefix: &str, providerId: &str) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{prefix}{providerId}"));
        Self::removeIfPresent(&self.dataStore, &key)?;
        Self::removeIfPresent(&self.deviceDataStore, &key)
    }

    fn removeIfPresent(
        dataStore: &PreferencesDataStore,
        key: &operit_store::PreferencesDataStore::PreferencesKey,
    ) -> Result<(), String> {
        if !dataStore
            .data()
            .map_err(|error| error.to_string())?
            .get(key)
            .is_some()
        {
            return Ok(());
        }
        dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.remove(key);
            })
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    fn readScopedPrefixedValues<T: serde::de::DeserializeOwned>(
        &self,
        prefix: &str,
    ) -> Result<Vec<T>, String> {
        let scopes = self.configuredProviderScopes()?;
        let mut items = Vec::new();
        Self::appendScopedValues(
            &mut items,
            &self.dataStore.data().map_err(|error| error.to_string())?,
            prefix,
            &scopes,
            false,
        );
        Self::appendScopedValues(
            &mut items,
            &self.deviceDataStore.data().map_err(|error| error.to_string())?,
            prefix,
            &scopes,
            true,
        );
        Ok(items)
    }

    fn appendScopedValues<T: serde::de::DeserializeOwned>(
        items: &mut Vec<T>,
        prefs: &Preferences,
        prefix: &str,
        scopes: &BTreeMap<String, bool>,
        deviceScoped: bool,
    ) {
        for (key, value) in prefs.iterEntries() {
            if !key.starts_with(prefix) {
                continue;
            }
            let decoded = value
                .as_str()
                .and_then(|encoded| serde_json::from_str::<Value>(encoded).ok())
                .unwrap_or_else(|| value.clone());
            let Some(providerId) = key.strip_prefix(prefix) else {
                continue;
            };
            let Some(recordProviderId) = decoded.get("providerId").and_then(Value::as_str) else {
                continue;
            };
            if recordProviderId != providerId {
                continue;
            }
            if scopes.get(providerId).copied() != Some(deviceScoped) {
                continue;
            }
            if let Ok(item) = serde_json::from_value::<T>(decoded) {
                items.push(item);
            }
        }
    }
}

fn mask_or_keep_fingerprint(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.contains("...") || trimmed.starts_with("***") {
        return trimmed.to_string();
    }
    mask_api_key_fingerprint(trimmed)
}
