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
    stringPreferencesKey, CoreNodeStateStore, Preferences, PreferencesDataStore,
    PreferencesDataStoreError,
};
use operit_util::RuntimeStorageLayout::{
    PROVIDER_QUOTA_PREFERENCES_PATH, RUNTIME_DEVICE_PROVIDER_QUOTA_PATH,
};

use super::ModelConfigManager::{ModelConfigError, ModelConfigManager};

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
        let encoded = serde_json::to_string(&ProviderCheckinAuto {
            providerId: providerId.to_string(),
            enabled,
        })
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
        let key =
            stringPreferencesKey(&format!("{CHECKIN_RECORD_KEY_PREFIX}{}", record.providerId));
        let encoded = serde_json::to_string(record).map_err(|error| error.to_string())?;
        self.editProvider(&record.providerId, move |preferences| {
            preferences.set(&key, encoded);
        })
    }

    /// Removes one provider's check-in answer.
    pub fn deleteCheckinRecord(&self, providerId: &str) -> Result<(), String> {
        self.deleteFromStores(CHECKIN_RECORD_KEY_PREFIX, providerId)
    }

    /// Resolves configured providers against the currently installed package scopes.
    fn configuredProviderScopes(&self) -> Result<BTreeMap<String, bool>, String> {
        let profiles = self
            .modelConfigManager
            .getProviderProfiles()
            .map_err(|error| error.to_string())?;
        let mut scopes = BTreeMap::new();
        for provider in profiles {
            match self.modelConfigManager.providerIsDeviceScoped(&provider) {
                Ok(deviceScoped) => {
                    scopes.insert(provider.id, deviceScoped);
                }
                Err(ModelConfigError::DynamicProviderUnavailable(_)) => {}
                Err(error) => return Err(error.to_string()),
            }
        }
        Ok(scopes)
    }

    /// Edits a provider record in the store selected by its installation scope.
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

    /// Removes the record from both owners, including records from a previous scope.
    fn deleteFromStores(&self, prefix: &str, providerId: &str) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{prefix}{providerId}"));
        Self::removeIfPresent(&self.dataStore, &key)?;
        Self::removeIfPresent(&self.deviceDataStore, &key)
    }

    /// Removes a stored key without creating a redundant preference transaction.
    fn removeIfPresent(
        dataStore: &PreferencesDataStore,
        key: &operit_store::PreferencesDataStore::PreferencesKey,
    ) -> Result<(), String> {
        if dataStore
            .data()
            .map_err(|error| error.to_string())?
            .get(key)
            .is_none()
        {
            return Ok(());
        }
        dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.remove(key);
            })
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Collects records from each store according to the provider's current scope.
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
        )?;
        Self::appendScopedValues(
            &mut items,
            &self
                .deviceDataStore
                .data()
                .map_err(|error| error.to_string())?,
            prefix,
            &scopes,
            true,
        )?;
        Ok(items)
    }

    /// Decodes owned records and rejects corrupted values or inconsistent identities.
    fn appendScopedValues<T: serde::de::DeserializeOwned>(
        items: &mut Vec<T>,
        prefs: &Preferences,
        prefix: &str,
        scopes: &BTreeMap<String, bool>,
        deviceScoped: bool,
    ) -> Result<(), String> {
        for (key, value) in prefs.iterEntries() {
            let Some(providerId) = key.strip_prefix(prefix) else {
                continue;
            };
            if scopes.get(providerId).copied() != Some(deviceScoped) {
                continue;
            }
            let decoded = match value {
                Value::String(encoded) => serde_json::from_str::<Value>(encoded)
                    .map_err(|error| format!("Invalid provider quota record {key}: {error}"))?,
                Value::Object(_) => value.clone(),
                _ => return Err(format!("Invalid provider quota record {key}")),
            };
            if decoded.get("providerId").and_then(Value::as_str) != Some(providerId) {
                return Err(format!(
                    "Provider quota record identity does not match {key}"
                ));
            }
            items.push(
                serde_json::from_value::<T>(decoded)
                    .map_err(|error| format!("Invalid provider quota record {key}: {error}"))?,
            );
        }
        Ok(())
    }
}

fn mask_or_keep_fingerprint(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.contains("...") || trimmed.starts_with("***") {
        return trimmed.to_string();
    }
    mask_api_key_fingerprint(trimmed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_store::PreferencesDataStore::emptyPreferences;

    /// Scoped quota reads reject corruption and mismatched record identities.
    #[test]
    fn scoped_records_validate_identity_and_encoding() {
        let scopes = BTreeMap::from([("provider".to_string(), true)]);
        for value in [
            serde_json::json!("invalid JSON"),
            serde_json::json!({
                "providerId": "other", "enabled": true,
            }),
        ] {
            let mut preferences = emptyPreferences();
            preferences.set(&stringPreferencesKey("checkin_auto_provider"), value);
            assert!(
                ProviderQuotaPreferences::appendScopedValues::<ProviderCheckinAuto>(
                    &mut Vec::new(),
                    &preferences,
                    CHECKIN_AUTO_KEY_PREFIX,
                    &scopes,
                    true,
                )
                .is_err()
            );
        }
    }

    /// Shared and local quota projections select only records owned by that store.
    #[test]
    fn scoped_records_preserve_their_owner() {
        let scopes = BTreeMap::from([("provider".to_string(), true)]);
        let mut preferences = emptyPreferences();
        preferences.set(
            &stringPreferencesKey("checkin_auto_provider"),
            serde_json::json!({"providerId": "provider", "enabled": true}).to_string(),
        );
        let mut records = Vec::<ProviderCheckinAuto>::new();
        ProviderQuotaPreferences::appendScopedValues(
            &mut records,
            &preferences,
            CHECKIN_AUTO_KEY_PREFIX,
            &scopes,
            false,
        )
        .unwrap();
        assert!(records.is_empty());
        ProviderQuotaPreferences::appendScopedValues(
            &mut records,
            &preferences,
            CHECKIN_AUTO_KEY_PREFIX,
            &scopes,
            true,
        )
        .unwrap();
        assert_eq!(
            records,
            vec![ProviderCheckinAuto {
                providerId: "provider".into(),
                enabled: true
            }]
        );
    }
}
