#![allow(non_snake_case)]

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use operit_host_api::RuntimeStorageHost;
use operit_model::ProviderQuota::{
    mask_api_key_fingerprint, ProviderCheckinRecord, ProviderLocalBudget, ProviderQuotaProbeConfig,
    ProviderQuotaSnapshot,
};
use operit_store::PreferencesDataStore::{
    stringPreferencesKey, Preferences, PreferencesDataStore, PreferencesDataStoreError,
};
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
    pub async fn listSnapshots(&self) -> Result<Vec<ProviderQuotaSnapshot>, String> {
        self.readPrefixedValues(SNAPSHOT_KEY_PREFIX).await
    }

    /// Saves one sanitized provider quota snapshot without storing raw API keys.
    pub async fn saveSnapshot(&self, snapshot: &ProviderQuotaSnapshot) -> Result<(), String> {
        let mut sanitized = snapshot.clone();
        for key in &mut sanitized.keySnapshots {
            key.keyFingerprint = mask_or_keep_fingerprint(&key.keyFingerprint);
        }
        let key = stringPreferencesKey(&format!("{SNAPSHOT_KEY_PREFIX}{}", sanitized.providerId));
        let encoded = serde_json::to_string(&sanitized).map_err(|error| error.to_string())?;
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.set(&key, encoded);
            }).await
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Deletes any cached quota snapshot for a provider.
    pub async fn deleteSnapshot(&self, providerId: &str) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{SNAPSHOT_KEY_PREFIX}{providerId}"));
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.remove(&key);
            }).await
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Lists every user-configured provider local spending budget in this Space.
    pub async fn listBudgets(&self) -> Result<Vec<ProviderLocalBudget>, String> {
        self.readPrefixedValues(BUDGET_KEY_PREFIX).await
    }

    /// Saves or updates a provider local budget cap.
    pub async fn saveBudget(&self, budget: &ProviderLocalBudget) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{BUDGET_KEY_PREFIX}{}", budget.providerId));
        let encoded = serde_json::to_string(budget).map_err(|error| error.to_string())?;
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.set(&key, encoded);
            }).await
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Removes a provider local budget cap.
    pub async fn deleteBudget(&self, providerId: &str) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{BUDGET_KEY_PREFIX}{providerId}"));
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.remove(&key);
            }).await
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Lists every per-provider quota probe configuration.
    pub async fn listProbeConfigs(&self) -> Result<Vec<ProviderQuotaProbeConfig>, String> {
        self.readPrefixedValues(PROBE_CONFIG_KEY_PREFIX).await
    }

    /// Saves one per-provider quota probe configuration.
    pub async fn saveProbeConfig(&self, config: &ProviderQuotaProbeConfig) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{PROBE_CONFIG_KEY_PREFIX}{}", config.providerId));
        let encoded = serde_json::to_string(config).map_err(|error| error.to_string())?;
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.set(&key, encoded);
            }).await
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Lists every provider whose automatic check-in switch is saved.
    pub async fn listCheckinAuto(&self) -> Result<Vec<(String, bool)>, String> {
        Ok(self
            .readPrefixedValues::<ProviderCheckinAuto>(CHECKIN_AUTO_KEY_PREFIX).await?
            .into_iter()
            .map(|entry| (entry.providerId, entry.enabled))
            .collect())
    }

    /// Saves one provider's automatic check-in switch.
    pub async fn saveCheckinAuto(&self, providerId: &str, enabled: bool) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{CHECKIN_AUTO_KEY_PREFIX}{providerId}"));
        let encoded = serde_json::to_string(&ProviderCheckinAuto {
            providerId: providerId.to_string(),
            enabled,
        })
        .map_err(|error| error.to_string())?;
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.set(&key, encoded);
            }).await
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Removes one provider's automatic check-in switch.
    pub async fn deleteCheckinAuto(&self, providerId: &str) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{CHECKIN_AUTO_KEY_PREFIX}{providerId}"));
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.remove(&key);
            }).await
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Lists the latest check-in answer saved for each provider.
    pub async fn listCheckinRecords(&self) -> Result<Vec<ProviderCheckinRecord>, String> {
        self.readPrefixedValues(CHECKIN_RECORD_KEY_PREFIX).await
    }

    /// Saves one provider's latest check-in answer.
    pub async fn saveCheckinRecord(&self, record: &ProviderCheckinRecord) -> Result<(), String> {
        let key =
            stringPreferencesKey(&format!("{CHECKIN_RECORD_KEY_PREFIX}{}", record.providerId));
        let encoded = serde_json::to_string(record).map_err(|error| error.to_string())?;
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.set(&key, encoded);
            }).await
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Removes one provider's check-in answer.
    pub async fn deleteCheckinRecord(&self, providerId: &str) -> Result<(), String> {
        let key = stringPreferencesKey(&format!("{CHECKIN_RECORD_KEY_PREFIX}{providerId}"));
        self.dataStore
            .edit(|preferences: &mut Preferences| {
                preferences.remove(&key);
            }).await
            .map_err(|error: PreferencesDataStoreError| error.to_string())
    }

    /// Reads quota records from their single preference owner without consulting plugin installation scope.
    async fn readPrefixedValues<T: serde::de::DeserializeOwned>(
        &self,
        prefix: &str,
    ) -> Result<Vec<T>, String> {
        let preferences = self.dataStore.data().await.map_err(|error| error.to_string())?;
        Self::decodeValues(&preferences, prefix)
    }

    /// Decodes persisted records and rejects corrupted values or mismatched provider identities.
    fn decodeValues<T: serde::de::DeserializeOwned>(
        preferences: &Preferences,
        prefix: &str,
    ) -> Result<Vec<T>, String> {
        let mut items = Vec::new();
        for (key, value) in preferences.iterEntries() {
            let Some(providerId) = key.strip_prefix(prefix) else {
                continue;
            };
            let decoded = match value {
                serde_json::Value::String(encoded) => {
                    serde_json::from_str::<serde_json::Value>(encoded)
                        .map_err(|error| format!("Invalid provider quota record {key}: {error}"))?
                }
                serde_json::Value::Object(_) => value.clone(),
                _ => return Err(format!("Invalid provider quota record {key}")),
            };
            if decoded
                .get("providerId")
                .and_then(serde_json::Value::as_str)
                != Some(providerId)
            {
                return Err(format!(
                    "Provider quota record identity does not match {key}"
                ));
            }
            items.push(
                serde_json::from_value(decoded)
                    .map_err(|error| format!("Invalid provider quota record {key}: {error}"))?,
            );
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

#[cfg(test)]
mod tests {
    use super::*;
    use operit_store::PreferencesDataStore::emptyPreferences;

    /// Saved quota records remain visible without a provider installation lookup.
    #[test]
    fn records_use_the_existing_preference_owner() {
        let mut preferences = emptyPreferences();
        preferences.set(
            &stringPreferencesKey("checkin_auto_provider"),
            serde_json::json!({"providerId": "provider", "enabled": true}).to_string(),
        );
        let records = ProviderQuotaPreferences::decodeValues::<ProviderCheckinAuto>(
            &preferences,
            CHECKIN_AUTO_KEY_PREFIX,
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

    /// Invalid quota records fail explicitly instead of disappearing from the returned list.
    #[test]
    fn records_validate_identity_and_encoding() {
        for value in [
            serde_json::json!("invalid JSON"),
            serde_json::json!({
                "providerId": "other", "enabled": true,
            }),
        ] {
            let mut preferences = emptyPreferences();
            preferences.set(&stringPreferencesKey("checkin_auto_provider"), value);
            assert!(
                ProviderQuotaPreferences::decodeValues::<ProviderCheckinAuto>(
                    &preferences,
                    CHECKIN_AUTO_KEY_PREFIX,
                )
                .is_err()
            );
        }
    }
}
