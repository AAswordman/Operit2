#![allow(non_snake_case)]

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use operit_host_api::RuntimeStorageHost;
use operit_model::ProviderQuota::{
    mask_api_key_fingerprint, ProviderCheckinRecord, ProviderLocalBudget, ProviderQuotaProbeConfig,
    ProviderQuotaSnapshot,
};
use operit_store::PreferencesDataStore::{
    Preferences, PreferencesDataStore, PreferencesDataStoreError, stringPreferencesKey,
};
use operit_store::RuntimeStorageHost::defaultRuntimeStorageHost;
use operit_util::RuntimeStorageLayout::PROVIDER_QUOTA_PREFERENCES_PATH;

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
}

impl ProviderQuotaPreferences {
    /// Opens the default runtime-backed provider quota preference store.
    ///
    /// Process-default entry: reads the ambient runtime storage host registered by
    /// `OperitApplication`. Production callers that hold a host pass it to [`Self::withStorage`].
    pub fn default() -> Self {
        Self::withStorage(defaultRuntimeStorageHost())
    }

    /// Opens the provider quota preference store backed by an explicit runtime storage host.
    pub fn withStorage(storage: Arc<dyn RuntimeStorageHost>) -> Self {
        Self {
            dataStore: Self::store(storage),
        }
    }

    /// Opens this module's Space-synced preference store.
    pub(crate) fn store(storage: Arc<dyn RuntimeStorageHost>) -> PreferencesDataStore {
        PreferencesDataStore::newWithStorage(storage, PROVIDER_QUOTA_PREFERENCES_PATH)
    }

    /// Lists every persisted provider quota snapshot stored in this Space.
    pub fn listSnapshots(&self) -> Result<Vec<ProviderQuotaSnapshot>, String> {
        self.readPrefixedValues(SNAPSHOT_KEY_PREFIX)
    }

    /// Saves one sanitized provider quota snapshot without storing raw API keys.
    pub fn saveSnapshot(&self, snapshot: &ProviderQuotaSnapshot) -> Result<(), String> {
        let mut sanitized = snapshot.clone();
        for key in &mut sanitized.keySnapshots {
            key.keyFingerprint = mask_or_keep_fingerprint(&key.keyFingerprint);
        }
        let key = stringPreferencesKey(&format!("{SNAPSHOT_KEY_PREFIX}{}", sanitized.providerId));
        let encoded = serde_json::to_string(&sanitized).map_err(|error| error.to_string())?;
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.set(&key, encoded);
            })
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Lists every user-configured provider local spending budget in this Space.
    pub fn listBudgets(&self) -> Result<Vec<ProviderLocalBudget>, String> {
        self.readPrefixedValues(BUDGET_KEY_PREFIX)
    }

    /// Saves or updates a provider local budget cap.
    pub fn saveBudget(&self, budget: &ProviderLocalBudget) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{BUDGET_KEY_PREFIX}{}", budget.providerId));
        let encoded = serde_json::to_string(budget).map_err(|error| error.to_string())?;
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.set(&key, encoded);
            })
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Removes a provider local budget cap.
    pub fn deleteBudget(&self, providerId: &str) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{BUDGET_KEY_PREFIX}{providerId}"));
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.remove(&key);
            })
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Lists every per-provider quota probe configuration.
    pub fn listProbeConfigs(&self) -> Result<Vec<ProviderQuotaProbeConfig>, String> {
        self.readPrefixedValues(PROBE_CONFIG_KEY_PREFIX)
    }

    /// Saves one per-provider quota probe configuration.
    pub fn saveProbeConfig(&self, config: &ProviderQuotaProbeConfig) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{PROBE_CONFIG_KEY_PREFIX}{}", config.providerId));
        let encoded = serde_json::to_string(config).map_err(|error| error.to_string())?;
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.set(&key, encoded);
            })
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Lists every provider whose automatic check-in switch is saved.
    pub fn listCheckinAuto(&self) -> Result<Vec<(String, bool)>, String> {
        Ok(self
            .readPrefixedValues::<ProviderCheckinAuto>(CHECKIN_AUTO_KEY_PREFIX)?
            .into_iter()
            .map(|entry| (entry.providerId, entry.enabled))
            .collect())
    }

    /// Saves one provider's automatic check-in switch.
    pub fn saveCheckinAuto(&self, providerId: &str, enabled: bool) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{CHECKIN_AUTO_KEY_PREFIX}{providerId}"));
        let encoded = serde_json::to_string(&ProviderCheckinAuto { providerId: providerId.to_string(), enabled })
            .map_err(|error| error.to_string())?;
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.set(&key, encoded);
            })
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Removes one provider's automatic check-in switch.
    pub fn deleteCheckinAuto(&self, providerId: &str) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{CHECKIN_AUTO_KEY_PREFIX}{providerId}"));
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.remove(&key);
            })
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Lists the latest check-in answer saved for each provider.
    pub fn listCheckinRecords(&self) -> Result<Vec<ProviderCheckinRecord>, String> {
        self.readPrefixedValues(CHECKIN_RECORD_KEY_PREFIX)
    }

    /// Saves one provider's latest check-in answer.
    pub fn saveCheckinRecord(&self, record: &ProviderCheckinRecord) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{CHECKIN_RECORD_KEY_PREFIX}{}", record.providerId));
        let encoded = serde_json::to_string(record).map_err(|error| error.to_string())?;
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.set(&key, encoded);
            })
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Removes one provider's check-in answer.
    pub fn deleteCheckinRecord(&self, providerId: &str) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{CHECKIN_RECORD_KEY_PREFIX}{providerId}"));
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.remove(&key);
            })
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    fn readPrefixedValues<T: serde::de::DeserializeOwned>(
        &self,
        prefix: &str,
    ) -> Result<Vec<T>, String> {
        let prefs = self
            .dataStore
            .data()
            .map_err(|error| error.to_string())?;
        let mut items = Vec::new();
        for (key, value) in prefs.iterEntries() {
            if !key.starts_with(prefix) {
                continue;
            }
            if let Some(encoded) = value.as_str() {
                if let Ok(item) = serde_json::from_str::<T>(encoded) {
                    items.push(item);
                }
            } else if let Ok(item) = serde_json::from_value::<T>(value.clone()) {
                items.push(item);
            }
        }
        Ok(items)
    }
}

fn mask_or_keep_fingerprint(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.contains("...") || trimmed.starts_with("***") {
        return trimmed.to_string();
    }
    mask_api_key_fingerprint(trimmed)
}
