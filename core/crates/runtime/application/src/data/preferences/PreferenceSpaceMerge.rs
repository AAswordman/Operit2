//! Composes preference merge declarations and prepares source-owned migrations.
use std::sync::Arc;

use super::ApiPreferences::ApiPreferences;
use super::OnboardingPreferences::OnboardingPreferences;
use super::RemoteAnnouncementPreferences::RemoteAnnouncementPreferences;
use super::SidebarDockPreferences::SidebarDockPreferences;
use super::ProviderQuotaPreferences::ProviderQuotaPreferences;
use operit_host_api::PluginStorage::{
    StoragePreferencesMergeCatalog, StoragePreferencesMergeDescriptor, StoragePreferencesMergeKey,
    StoragePreferencesMergePathSegment, StoragePreferencesMergeProjection,
    StoragePreferencesMergeReference,
};
use operit_host_api::RuntimeStorageHost;
use operit_store::PreferenceMerge::{PreferenceMergeSchema, PreferenceMergeStore};

use super::FunctionalConfigManager::FunctionalConfigManager;
use super::ModelConfigManager::ModelConfigManager;
use super::SttConfigManager::SttConfigManager;
use super::ThemeConfigManager::ThemeConfigManager;
use super::TtsConfigManager::TtsConfigManager;

/// Collects merge declarations without opening preference stores.
pub(crate) fn schema() -> PreferenceMergeSchema {
    PreferenceMergeSchema {
        stores: vec![
            PreferenceMergeStore::values(
                operit_util::RuntimeStorageLayout::CHAT_REPLIES_PREFERENCES_PATH,
                false,
                |storage, path| operit_store::PreferencesDataStore::PreferencesDataStore::newWithStorage(storage, path)
                    .withSchema(1, |_, _| Ok(())),
            ),
            {
                let path = operit_util::RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH;
                PreferenceMergeStore {
                    path: path.to_string(),
                    encrypted: false,
                    open: |storage, path| ModelConfigManager::preferenceStore(storage, path),
                    merge: StoragePreferencesMergeDescriptor {
                        version: 1,
                        catalog: Some(StoragePreferencesMergeCatalog {
                            key_prefix: "provider_".to_string(),
                            key_suffix: "".to_string(),
                            identity_field: "id".to_string(),
                            name_field: "name".to_string(),
                            ignored_fields: vec!["createdAt".to_string(), "updatedAt".to_string()],
                            retired_keys: vec!["provider_list".to_string()],
                        }),
                        references: vec![],
                        projection: None,
                    },
                }
            },
            {
                let path = operit_util::RuntimeStorageLayout::TTS_CONFIGS_PREFERENCES_PATH;
                PreferenceMergeStore {
                    path: path.to_string(),
                    encrypted: false,
                    open: |storage, path| TtsConfigManager::preferenceStore(storage, path),
                    merge: StoragePreferencesMergeDescriptor {
                        version: 1,
                        catalog: Some(StoragePreferencesMergeCatalog {
                            key_prefix: "tts_config_".to_string(),
                            key_suffix: "_json".to_string(),
                            identity_field: "id".to_string(),
                            name_field: "name".to_string(),
                            ignored_fields: vec!["createdAt".to_string(), "updatedAt".to_string()],
                            retired_keys: vec!["tts_config_list".to_string()],
                        }),
                        references: vec![StoragePreferencesMergeReference {
                                key: StoragePreferencesMergeKey::Exact { key: "current_tts_config_id".to_string() },
                                path: vec![],
                                target: path.to_string(),
                        }],
                        projection: None,
                    },
                }
            },
            {
                let path = operit_util::RuntimeStorageLayout::STT_CONFIGS_PREFERENCES_PATH;
                PreferenceMergeStore {
                    path: path.to_string(),
                    encrypted: false,
                    open: |storage, path| SttConfigManager::preferenceStore(storage, path),
                    merge: StoragePreferencesMergeDescriptor {
                        version: 1,
                        catalog: Some(StoragePreferencesMergeCatalog {
                            key_prefix: "stt_config_".to_string(),
                            key_suffix: "_json".to_string(),
                            identity_field: "id".to_string(),
                            name_field: "name".to_string(),
                            ignored_fields: vec!["createdAt".to_string(), "updatedAt".to_string()],
                            retired_keys: vec!["stt_config_list".to_string()],
                        }),
                        references: vec![StoragePreferencesMergeReference {
                                key: StoragePreferencesMergeKey::Exact { key: "current_stt_config_id".to_string() },
                                path: vec![],
                                target: path.to_string(),
                        }],
                        projection: None,
                    },
                }
            },
            {
                let path = operit_util::RuntimeStorageLayout::USER_PREFERENCES_PATH;
                PreferenceMergeStore {
                    path: path.to_string(),
                    encrypted: false,
                    open: |storage, _| super::UserPreferencesManager::UserPreferencesManager::store(storage),
                    merge: StoragePreferencesMergeDescriptor {
                        version: 1,
                        catalog: Some(StoragePreferencesMergeCatalog {
                            key_prefix: super::ThemeConfigManager::THEME_CONFIG_PREFIX.to_string(),
                            key_suffix: "".to_string(),
                            identity_field: "id".to_string(),
                            name_field: "name".to_string(),
                            ignored_fields: vec!["createdAt".to_string(), "updatedAt".to_string()],
                            retired_keys: vec![],
                        }),
                        references: vec![StoragePreferencesMergeReference {
                                key: StoragePreferencesMergeKey::Exact { key: super::ThemeConfigManager::ACTIVE_THEME_CONFIG_ID_KEY.to_string() },
                                path: vec![],
                                target: path.to_string(),
                        }],
                        projection: Some(StoragePreferencesMergeProjection {
                            selection_key: super::ThemeConfigManager::ACTIVE_THEME_CONFIG_ID_KEY.to_string(),
                            source_field: "snapshot".to_string(),
                            fields: super::ThemePreferenceSnapshot::snapshotFields()
                                .map(|field| (field.json_key.to_string(), field.preference_key.to_string())).collect(),
                            retired_keys: vec!["use_system_theme".to_string()],
                        }),
                    },
                }
            },
            {
                PreferenceMergeStore {
                    path: operit_util::RuntimeStorageLayout::FUNCTIONAL_CONFIGS_PREFERENCES_PATH.to_string(),
                    encrypted: false,
                    open: |storage, path| FunctionalConfigManager::preferenceStore(storage, path),
                    merge: StoragePreferencesMergeDescriptor {
                        version: 1,
                        catalog: None,
                        references: vec![StoragePreferencesMergeReference {
                                key: StoragePreferencesMergeKey::Exact { key: "function_model_binding".to_string() },
                                path: vec![StoragePreferencesMergePathSegment::ObjectValues,
                                    StoragePreferencesMergePathSegment::Field { name: "providerId".to_string() }],
                                target: operit_util::RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH.to_string(),
                        }],
                        projection: None,
                    },
                }
            },
            {
                operit_store::PreferenceMerge::PreferenceMergeStore::values(operit_util::RuntimeStorageLayout::API_PREFERENCES_PATH, false, |storage, _| ApiPreferences::store(storage))
            },
            {
                operit_store::PreferenceMerge::PreferenceMergeStore::values(operit_util::RuntimeStorageLayout::ONBOARDING_PREFERENCES_PATH, false, |storage, _| OnboardingPreferences::store(storage))
            },
            {
                operit_store::PreferenceMerge::PreferenceMergeStore::values(operit_util::RuntimeStorageLayout::REMOTE_ANNOUNCEMENT_PREFERENCES_PATH, false, |storage, _| RemoteAnnouncementPreferences::store(storage))
            },
            {
                operit_store::PreferenceMerge::PreferenceMergeStore::values(operit_util::RuntimeStorageLayout::SIDEBAR_DOCK_PREFERENCES_PATH, false, |storage, _| SidebarDockPreferences::store(storage))
            },
            {
                operit_store::PreferenceMerge::PreferenceMergeStore::values(operit_util::RuntimeStorageLayout::PROVIDER_QUOTA_PREFERENCES_PATH, false, |storage, _| ProviderQuotaPreferences::store(storage))
            },
            PreferenceMergeStore::values(
            operit_util::RuntimeStorageLayout::WORKSPACES_PREFERENCES_PATH, false,
            operit_store::repository::WorkspacePreferenceStore::WorkspacePreferenceStore::openStore),
        ],
    }
}
/// Opens only explicitly configured native preference owners, including their versioned migrations.
pub(crate) fn open(
    storage: Arc<dyn RuntimeStorageHost>,
    path: &str,
) -> Result<
    operit_store::PreferencesDataStore::PreferencesDataStore,
    operit_store::PreferencesDataStore::PreferencesDataStoreError,
> {
    let owner = schema()
        .stores
        .into_iter()
        .find(|owner| owner.path == path)
        .ok_or_else(|| {
            operit_store::PreferencesDataStore::PreferencesDataStoreError::Message(format!(
                "Undeclared preference owner: {path}"
            ))
        })?;
    Ok((owner.open)(storage, path))
}
/// Versions preference ownership changes separately from each file's representation.
pub(crate) fn layout(
    storage: Arc<dyn RuntimeStorageHost>,
) -> operit_store::PreferenceLayout::PreferenceLayout {
    use operit_store::PreferencesDataStore::PreferencesDataStoreError;
    use operit_util::RuntimeStorageLayout::{
        CURRENT_CHAT_ID_PREFERENCES_PATH, PACKAGE_MANAGER_PREFERENCES_PATH,
        SKILL_VISIBILITY_PREFERENCES_PATH,
    };
    operit_store::PreferenceLayout::PreferenceLayout::new(
        storage,
        operit_util::RuntimeStorageLayout::RUNTIME_SYNC_PREFERENCE_LAYOUT_PATH,
    )
    .withSchema(3, |from, migration| match from {
        0 => {
            let extensions =
                operit_store::ExtensionStore::ExtensionStore::new(migration.storage.clone());
            migration.run(Box::pin(async move {
                extensions.migrateLegacyLayout().await.map_err(PreferencesDataStoreError::Message)?;
                for kind in ["package", "skill", "mcp"] {
                    extensions.records(kind).await.map_err(PreferencesDataStoreError::Message)?;
                }
                Ok(())
            }));
            migration.retireFile(PACKAGE_MANAGER_PREFERENCES_PATH);
            migration.retireFile(SKILL_VISIBILITY_PREFERENCES_PATH);
            migration.retireDirectory(
                &operit_store::ExtensionStore::legacySettingsDirectory("space")
                    .map_err(PreferencesDataStoreError::Message)?,
            );
            Ok(())
        }
        1 => {
            // Selection belongs to this device; historical shared writes have no local effect.
            migration.retireFile(CURRENT_CHAT_ID_PREFERENCES_PATH);
            Ok(())
        }
        2 => {
            migration.retireFile("runtime/config/preferences/application_zoom.preferences.json");
            Ok(())
        }
        from => Err(PreferencesDataStoreError::MissingMigration { from, to: from + 1 }),
    })
}

/// Publishes all ready layout decisions before owner discovery and transaction application.
pub(crate) async fn prepareLayout(storage: Arc<dyn RuntimeStorageHost>) -> Result<(), String> {
    layout(storage.clone()).prepare().await?;
    crate::data::backup::CharacterPluginLayout::prepare(storage).await
}

/// Prepares existing datasets through the same migration, import and replay path as incoming data.
pub(crate) async fn prepare(storage: Arc<dyn RuntimeStorageHost>) -> Vec<String> {
    use operit_store::PreferenceMerge::applyIndependentOperations;
    let mut errors = Vec::new();
    if let Err(error) = prepareLayout(storage.clone()).await {
        errors.push(format!("preference layout: {error}"));
    }
    let schema = schema();
    for outcome in applyIndependentOperations(storage, &schema, &[], &[], |_, _| true).await {
        if let Err(error) = outcome.result {
            errors.push(format!(
                "preference migration paths={:?}: {error}",
                outcome.paths
            ));
        }
    }
    errors
}
#[cfg(test)]
mod tests {
    use super::*;
    use operit_host_native_storage::NativeRuntimeStorageHost;
    use operit_store::PreferenceMerge::{applyIndependentOperations, PreferenceMergeSchema};
    use operit_store::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore};
    use operit_store::SyncOperationStore::{SyncOperation, SyncOperationSemantics};
    use operit_util::RuntimeStorageLayout;
    use serde_json::{json, Value};
    use std::path::PathBuf;

    struct Fixture {
        root: PathBuf,
        host: Arc<NativeRuntimeStorageHost>,
    }

    impl Fixture {
        /// Opens a real storage host in an isolated directory for owner-contract replay checks.
        fn new() -> Self {
            super::installTestHostSecrets();
            let root = std::env::temp_dir().join(format!(
                "operit-preference-contract-{}",
                uuid::Uuid::new_v4()
            ));
            std::fs::create_dir_all(&root).unwrap();
            let host = Arc::new(NativeRuntimeStorageHost::new(
                root.join("runtime"),
                root.join("workspaces"),
            ));
            Self { root, host }
        }
    }

    impl Drop for Fixture {
        /// Removes only the verified temporary fixture directory after host operations have completed.
        fn drop(&mut self) {
            assert_eq!(self.root.parent().unwrap(), std::env::temp_dir());
            std::fs::remove_dir_all(&self.root).unwrap();
        }
    }

    /// Checks sparse storage, production rendering, invalid drafts and reset on a real host.
    #[tokio::test]
    async fn summary_prompt_round_trip_preserves_only_custom_fields() {
        use super::super::UserPreferencesManager::UserPreferencesManager;
        let fixture = Fixture::new();
        let open = || UserPreferencesManager::withStorage(fixture.host.clone());
        let settings = open().getSummaryPromptSettings().await.unwrap();
        assert_eq!(settings.defaults, settings.current);
        let mut draft = settings.current;
        draft.globalRules = "保留用户原话".into();
        draft.sections[0].title = "任务进度".into();
        draft.sections[1].enabled = false;
        draft.sections[3].instruction = "记录关键细节".into();
        let preview = open().previewSummaryPrompt(draft.clone()).unwrap();
        assert_eq!(open().summaryPrompt().await.unwrap(), settings.defaults);
        open().saveSummaryPrompt(draft.clone()).await.unwrap();
        let saved = open().summaryPrompt().await.unwrap();
        assert_eq!(saved, draft);
        assert_eq!(saved.instruction(false), preview);
        let store = UserPreferencesManager::store(fixture.host.clone());
        let key = stringPreferencesKey("conversation_summary_prompt");
        let data = store.data().await.unwrap();
        let sections = &data.get(&key).unwrap()["sections"];
        assert!(sections.get("progress").is_none());
        assert!(sections["core_task"].get("instruction").is_none());
        assert!(sections["key_info"].get("title").is_none());
        for section in &mut draft.sections {
            section.enabled = false;
        }
        let free_form = open().previewSummaryPrompt(draft.clone()).unwrap();
        assert!(free_form.contains("自由格式"));
        open().saveSummaryPrompt(draft.clone()).await.unwrap();
        assert_eq!(open().summaryPrompt().await.unwrap(), draft);
        open().saveSummaryPrompt(settings.defaults.clone()).await.unwrap();
        assert!(store.data().await.unwrap().get(&key).is_none());
        assert_eq!(open().summaryPrompt().await.unwrap(), settings.defaults);
    }

    /// Checks per-card sparse overrides, fallback to the global prompt and clearing a custom binding.
    #[tokio::test]
    async fn card_summary_prompt_overrides_fall_back_and_clear() {
        use super::super::UserPreferencesManager::UserPreferencesManager;
        let fixture = Fixture::new();
        let open = || UserPreferencesManager::withStorage(fixture.host.clone());
        let defaults = open().getSummaryPromptSettings().await.unwrap().defaults;
        let mut global = defaults.clone();
        global.globalRules = "全局规则".into();
        open().saveSummaryPrompt(global.clone()).await.unwrap();

        let mut card = defaults.clone();
        card.globalRules = "角色卡规则".into();
        card.sections[2].enabled = false;
        card.sections[3].instruction = "只记录角色相关事实".into();
        open().saveSummaryPromptForCard("card-a".into(), card.clone()).await.unwrap();

        assert_eq!(open().summaryPromptForCard(Some("card-a")).await.unwrap(), card);
        assert_eq!(open().summaryPromptForCard(Some("card-b")).await.unwrap(), global);
        assert_eq!(open().summaryPromptForCard(None).await.unwrap(), global);

        let card_a = open().getSummaryPromptSettingsForCard("card-a".into()).await.unwrap();
        assert!(card_a.custom);
        assert_eq!(card_a.defaults, defaults);
        assert_eq!(card_a.current, card);
        let card_b = open().getSummaryPromptSettingsForCard("card-b".into()).await.unwrap();
        assert!(!card_b.custom);
        assert_eq!(card_b.current, global);

        // Malformed card overrides fall back to the global prompt instead of failing summary.
        let store = UserPreferencesManager::store(fixture.host.clone());
        let cards_key = stringPreferencesKey("conversation_summary_prompt_cards");
        store
            .edit(|preferences| {
                preferences.set(
                    &cards_key,
                    serde_json::json!({
                        "card-a": {
                            "globalRules": "",
                            "sections": {"core_task": {"enabled": true, "title": "", "instruction": ""}}
                        }
                    }),
                );
            })
            .await
            .unwrap();
        assert_eq!(open().summaryPromptForCard(Some("card-a")).await.unwrap(), global);

        open().saveSummaryPromptForCard("card-a".into(), card.clone()).await.unwrap();
        open().clearSummaryPromptForCard("card-a".into()).await.unwrap();
        assert!(!open().getSummaryPromptSettingsForCard("card-a".into()).await.unwrap().custom);
        assert_eq!(open().summaryPromptForCard(Some("card-a")).await.unwrap(), global);
        assert!(open().saveSummaryPromptForCard("  ".into(), defaults.clone()).await.is_err());
    }

    /// Keeps language persistent per device while accepting historical shared language writes.
    #[tokio::test]
    async fn app_language_stays_local_across_space_replay() {
        use super::super::UserPreferencesManager::UserPreferencesManager;
        use operit_store::PreferenceMerge::applyOperations;

        let devices = [Fixture::new(), Fixture::new()];
        let key = stringPreferencesKey("app_language");
        let path = RuntimeStorageLayout::APP_LANGUAGE_PREFERENCES_PATH;
        assert!(!schema().stores.iter().any(|store| store.path == path));
        for (device, language) in devices.iter().zip(["fr", "en"]) {
            let manager = UserPreferencesManager::languageStore(device.host.clone());
            manager.edit(|values| values.set(&key, language)).await.unwrap();
            assert!(!device
                .host
                .exists(RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH)
                .unwrap());

            let incoming = [
                historical(
                    RuntimeStorageLayout::USER_PREFERENCES_PATH,
                    "app_language",
                    json!("zh"),
                    5,
                    false,
                    10,
                ),
                historical(path, "app_language", json!("zh"), 0, false, 11),
            ];
            applyOperations(device.host.clone(), &schema(), &[], &incoming, |_, _| true)
                .await
                .unwrap();
            assert_eq!(
                UserPreferencesManager::languageStore(device.host.clone())
                    .data().await
                    .unwrap()
                    .get(&key),
                Some(&json!(language)),
            );
            assert!(operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore::new(
                device.host.clone(),
                RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH,
            )
            .writeOrdinaryBytes(path, b"remote language").await
            .is_err());
        }
    }

    /// Upgrades existing layouts and acknowledges shared selection history without changing either device.
    #[tokio::test]
    async fn current_chat_selection_stays_local_while_legacy_transactions_complete() {
        use operit_store::PreferencesDataStore::CoreNodeStateStore;
        use operit_store::SyncOperationStore::{SyncOperationKnowledge, SyncOperationStore};
        let path = RuntimeStorageLayout::CURRENT_CHAT_ID_PREFERENCES_PATH;
        let key = stringPreferencesKey("current_chat_id");
        let devices = [Fixture::new(), Fixture::new()];
        let mut originals = Vec::new();
        for (index, device) in devices.iter().enumerate() {
            // One device upgrades a v1 layout; the other starts with no layout progress.
            if index == 0 {
                CoreNodeStateStore::newWithStorage(device.host.clone(), RuntimeStorageLayout::RUNTIME_SYNC_PREFERENCE_LAYOUT_PATH)
                    .withSchema(1, |_, _| Ok(())).data().await.unwrap();
            }
            PreferencesDataStore::newWithStorage(device.host.clone(), path)
                .edit(|values| values.set(&key, format!("local-{index}"))).await.unwrap();
            let journal = SyncOperationStore::new(device.host.clone(), RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH);
            originals.extend(journal.preferenceHistory().await.unwrap());
        }
        assert_eq!(originals.len(), 2);
        for (index, device) in devices.iter().enumerate() {
            let journal = SyncOperationStore::new(device.host.clone(), RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH);
            journal.receiveOperations(&originals).await.unwrap();
            let selection = CoreNodeStateStore::newWithStorage(device.host.clone(), path);
            let saved = device.host.readBytes(path).unwrap();
            assert_eq!(RuntimeStorageLayout::runtimeStorageOwnership(path).unwrap(), RuntimeStorageLayout::RuntimeStorageOwnership::CoreNode);
            assert!(operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore::new(device.host.clone(), RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH)
                .writeOrdinaryBytes(path, b"remote selection").await.is_err());
            prepareLayout(device.host.clone()).await.unwrap();
            let declarations = schema();
            let registry = operit_store::PreferenceMerge::registry(device.host.clone(), &declarations, [], |_, _| true).await.unwrap();
            let report = registry.receive(&[]).await.unwrap();
            assert!(report.errors.is_empty(), "{:?}", report.errors);
            assert!(report.pending.is_empty());
            assert_eq!(report.skipped, 1);
            assert!(prepare(device.host.clone()).await.is_empty());
            assert_eq!(device.host.readBytes(path).unwrap(), saved);
            assert_eq!(selection.data().await.unwrap().get(&key), Some(&json!(format!("local-{index}"))));
            selection.edit(|values| values.set(&key, format!("next-{index}"))).await.unwrap();
            assert!(journal.publishPreferenceOutboxes().await.unwrap().is_empty());
            assert_eq!(journal.preferenceHistory().await.unwrap().len(), originals.len());
            assert!(registry.receive(&[]).await.unwrap().pending.is_empty());
            assert!(registry.snapshots().await.unwrap().0.iter().all(|snapshot| snapshot.data.owner.path != path));
            let history = journal.preferenceHistory().await.unwrap();
            let receipt = journal.receipt().await.unwrap();
            for original in &originals {
                assert!(history.contains(original));
                assert!(receipt.containsSequence(&original.originDeviceId, original.sequence));
            }
        }
    }

    /// Builds a historical whole-root operation with an explicit source storage representation version.
    fn historical(
        path: &str,
        key: &str,
        value: Value,
        version: u32,
        encrypted: bool,
        sequence: i64,
    ) -> SyncOperation {
        SyncOperation {
            opId: format!("historical:{sequence}"),
            originDeviceId: "historical".into(),
            sequence,
            domain: "preferences".into(),
            entityType: "entry".into(),
            entityId: serde_json::to_string(&(path, key)).unwrap(),
            operation: "set".into(),
            semantics: SyncOperationSemantics::EntityState,
            payload: json!({"storagePath":path,"key":key,"value":value,"schemaVersion":version,"formatVersion":1,"encrypted":encrypted}),
            createdAt: sequence,
            schemaVersion: 1,
        }
    }

    /// State upgrades and historical atomic transactions use the actual owners' same migration.
    #[tokio::test]
    async fn catalog_migrations_commute_for_state_and_atomic_history() {
        use operit_store::{PreferenceMerge::applyOperations, SyncOperationStore::SyncOperationStore};

        fn legacy_store(host: Arc<dyn RuntimeStorageHost>, path: &str) -> PreferencesDataStore {
            let store = if path == RuntimeStorageLayout::WORKSPACES_PREFERENCES_PATH {
                PreferencesDataStore::newWithStorage(host, path)
            } else {
                PreferencesDataStore::newEncryptedWithStorage(host, path)
            };
            store.withSchema(1, |_, _| Ok(()))
        }

        let tts = json!({"id":"remote-tts","name":"Remote TTS","providerType":"HTTP_TTS",
            "endpoint":"https://example.test/tts","apiKey":"","model":"voice","voice":"a",
            "responseFormat":"mp3","speed":1.0,"createdAt":1,"updatedAt":2});
        let stt = json!({"id":"remote-stt","name":"Remote STT","providerType":"HTTP_STT",
            "endpoint":"https://example.test/stt","apiKey":"","model":"speech",
            "fileFieldName":"file","modelFieldName":"model","languageFieldName":"language",
            "responseTextJsonPath":"text","headers":[],"createdAt":1,"updatedAt":2});
        let workspace = json!({"id":"remote-workspace","name":"Remote workspace",
            "folders":[{"name":"Root","path":"/operitapp/workspaces/remote"}],"createdAt":1,"updatedAt":2});
        for (path, index, key, record) in [
            (
                RuntimeStorageLayout::TTS_CONFIGS_PREFERENCES_PATH,
                "tts_config_list",
                "tts_config_remote-tts_json",
                tts,
            ),
            (
                RuntimeStorageLayout::STT_CONFIGS_PREFERENCES_PATH,
                "stt_config_list",
                "stt_config_remote-stt_json",
                stt,
            ),
            (
                RuntimeStorageLayout::WORKSPACES_PREFERENCES_PATH,
                "workspace_list",
                "workspace_remote-workspace_data",
                workspace,
            ),
        ] {
            let state = Fixture::new();
            let replay = Fixture::new();
            let legacy = legacy_store(state.host.clone(), path);
            legacy
                .edit(|values| {
                    values.set(
                        &stringPreferencesKey(index),
                        json!([record["id"]]).to_string(),
                    );
                    values.set(&stringPreferencesKey(key), record.to_string());
                }).await
                .unwrap();
            let originals = SyncOperationStore::new(
                state.host.clone(),
                RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH,
            )
            .preferenceHistory().await
            .unwrap();
            assert_eq!(originals.len(), 1);
            assert_eq!(originals[0].semantics, SyncOperationSemantics::Transaction);
            let baseline = legacy.syncSnapshot().await.unwrap();
            assert!(legacy
                .repairSyncedSnapshot(&baseline.token().unwrap(), &baseline).await
                .unwrap());
            let migrated = open(state.host.clone(), path)
                .unwrap()
                .syncSnapshot().await
                .unwrap();

            // Both sides start at schema one; schema-zero TTS initialization is a separate step.
            legacy_store(replay.host.clone(), path).data().await.unwrap();
            open(replay.host.clone(), path)
                .unwrap()
                .syncSnapshot().await
                .unwrap();
            for _ in 0..2 {
                applyOperations(replay.host.clone(), &schema(), &[], &originals, |_, _| true)
                    .await
                    .unwrap();
                let replayed = open(replay.host.clone(), path)
                    .unwrap()
                    .syncSnapshot().await
                    .unwrap();
                assert_eq!(replayed.data, migrated.data, "{path}");
                let business_ids = |snapshot: &operit_store::Transaction::Snapshot| snapshot.covered.iter()
                    .filter(|id| !id.starts_with("~init:")).cloned().collect::<std::collections::BTreeSet<_>>();
                assert_eq!(business_ids(&replayed), business_ids(&migrated), "{path}");
                assert_eq!(replayed.data.values.get(key), Some(&record));
                assert!(!replayed.data.values.contains_key(index));
            }
            let history = SyncOperationStore::new(
                replay.host.clone(),
                RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH,
            )
            .preferenceHistory().await
            .unwrap();
            assert_eq!(
                history, originals,
                "original identity and atomic boundary: {path}"
            );

            let first = &originals[0];
            let mut deletion = historical(
                path,
                key,
                Value::Null,
                1,
                path != RuntimeStorageLayout::WORKSPACES_PREFERENCES_PATH,
                first.sequence + 1,
            );
            deletion.originDeviceId = first.originDeviceId.clone();
            deletion.opId = format!("{}:{}", deletion.originDeviceId, deletion.sequence);
            deletion.createdAt = first.createdAt + 1;
            deletion.operation = "delete".into();
            let mut index_write = historical(
                path,
                index,
                json!([record["id"]]).to_string().into(),
                1,
                path != RuntimeStorageLayout::WORKSPACES_PREFERENCES_PATH,
                first.sequence + 2,
            );
            index_write.originDeviceId = first.originDeviceId.clone();
            index_write.opId = format!("{}:{}", index_write.originDeviceId, index_write.sequence);
            index_write.createdAt = first.createdAt + 2;
            let incoming = [index_write, deletion, first.clone()];
            for _ in 0..2 {
                for host in [state.host.clone(), replay.host.clone()] {
                    applyOperations(host.clone(), &schema(), &[], &incoming, |_, _| true)
                        .await
                        .unwrap();
                    let data = open(host, path).unwrap().syncSnapshot().await.unwrap().data;
                    assert!(!data.values.contains_key(key));
                    assert!(!data.values.contains_key(index));
                    assert!(data.deleted.contains(key));
                    assert!(!data.deleted.contains(index));
                }
            }
            assert_eq!(
                open(state.host.clone(), path)
                    .unwrap()
                    .syncSnapshot().await
                    .unwrap()
                    .data,
                open(replay.host.clone(), path)
                    .unwrap()
                    .syncSnapshot().await
                    .unwrap()
                    .data
            );
        }
    }

    /// An offline upgrade must not publish a newer edit over a peer's post-upgrade choice.
    #[tokio::test]
    async fn model_tool_defaults_migrate_once_across_peers() {
        use operit_store::PreferenceMerge::applyOperations;
        use operit_store::SyncOperationStore::SyncOperationStore;

        let first = Fixture::new();
        let second = Fixture::new();
        let path = RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH;
        let provider = operit_model::ModelConfigData::default_deepseek_provider();
        let key = stringPreferencesKey(&format!("provider_{}", provider.id));
        let mut old = json!(provider);
        old["models"][0]["capabilitiesOverride"]["toolCall"] = json!(false);
        old["models"][0]["requestOverride"]["supportsStructuredTools"] = json!(false);
        let journal = SyncOperationStore::new(first.host.clone(), RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH);
        PreferencesDataStore::newWithStorage(first.host.clone(), path)
            .withSchema(10, |_, _| Ok(()))
            .edit(|prefs| prefs.set(&key, old.clone())).await.unwrap();
        let history = journal.preferenceHistory().await.unwrap();
        assert!(!history.is_empty());
        let store = ModelConfigManager::preferenceStore(first.host.clone(), path);
        let mut enabled = old.clone();
        enabled["models"][0]["capabilitiesOverride"]["toolCall"] = json!(true);
        enabled["models"][0]["requestOverride"]["supportsStructuredTools"] = json!(true);
        assert_eq!(store.data().await.unwrap().get(&key), Some(&enabled));
        assert_eq!(journal.preferenceHistory().await.unwrap().len(), history.len());

        let sync = async |ops: &[SyncOperation]| {
            applyOperations(second.host.clone(), &schema(), &[], ops, |_, _| true)
                .await
                .unwrap();
        };
        let read = async || ModelConfigManager::preferenceStore(second.host.clone(), path).data().await.unwrap();
        sync(&history).await;
        assert_eq!(read().await.get(&key), Some(&enabled));
        store.edit(|prefs| prefs.set(&key, old.clone())).await.unwrap();
        sync(&journal.preferenceHistory().await.unwrap()).await;
        sync(&history).await;
        assert_eq!(read().await.get(&key), Some(&old));
    }

    /// Upgrades v11 limits locally and on replay without overriding later user edits.
    #[tokio::test]
    async fn provider_concurrency_default_migrates_once_across_peers() {
        use operit_model::ModelConfigData::{default_deepseek_provider, ApiProviderType, ProviderProfile};
        use operit_store::PreferenceMerge::applyOperations;
        use operit_store::SyncOperationStore::SyncOperationStore;

        let first = Fixture::new();
        let second = Fixture::new();
        let path = RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH;
        let mut limited = default_deepseek_provider();
        limited.maxConcurrentRequests = 1;
        let limited_key = stringPreferencesKey(&format!("provider_{}", limited.id));
        let mut custom = ProviderProfile::new("custom".into(), "Custom".into(), ApiProviderType::OTHER, String::new());
        custom.maxConcurrentRequests = 3;
        let custom_key = stringPreferencesKey("provider_custom");
        PreferencesDataStore::newWithStorage(first.host.clone(), path)
            .withSchema(11, |_, _| Ok(()))
            .edit(|prefs| {
                prefs.set(&limited_key, json!(limited));
                prefs.set(&custom_key, json!(custom));
            }).await
            .unwrap();
        let journal = SyncOperationStore::new(first.host.clone(), RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH);
        let sync = async |ops: &[SyncOperation]| {
            applyOperations(second.host.clone(), &schema(), &[], ops, |_, _| true)
                .await
                .unwrap();
        };
        let history = journal.preferenceHistory().await.unwrap();
        assert!(!history.is_empty());
        let peer = ModelConfigManager::preferenceStore(second.host.clone(), path);
        let store = ModelConfigManager::preferenceStore(first.host.clone(), path);
        let mut migrated = limited.clone();
        migrated.maxConcurrentRequests = 0;
        let local = store.data().await.unwrap();
        assert_eq!(local.get(&limited_key), Some(&json!(migrated)));
        assert_eq!(local.get(&custom_key), Some(&json!(custom)));

        assert_eq!(journal.preferenceHistory().await.unwrap(), history);
        sync(&history).await;
        assert_eq!(peer.data().await.unwrap().get(&limited_key), Some(&json!(migrated)));
        assert_eq!(peer.data().await.unwrap().get(&custom_key), Some(&json!(custom)));

        store.edit(|prefs| prefs.set(&limited_key, json!(limited))).await.unwrap();
        assert_eq!(store.data().await.unwrap().get(&limited_key), Some(&json!(limited)));
        sync(&journal.preferenceHistory().await.unwrap()).await;
        sync(&history).await;
        assert_eq!(peer.data().await.unwrap().get(&limited_key), Some(&json!(limited)));
    }

    /// Offline reservations merge once without copying credentials or model lists into activity history.
    #[tokio::test]
    async fn api_key_pool_activity_syncs_without_profiles() {
        use operit_model::ApiKeyInfo::ApiKeyInfo;
        use operit_providers::chat::llmprovider::ApiKeyProvider::ApiKeyOutcome;
        use operit_store::{PreferenceMerge::applyOperations, SyncOperationStore::SyncOperationStore};

        let first = Fixture::new();
        let second = Fixture::new();
        let manager = ModelConfigManager::withStorage(first.host.clone());
        let peer = ModelConfigManager::withStorage(second.host.clone());
        let journal = SyncOperationStore::new(first.host.clone(), RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH);
        let mut profile = operit_model::ModelConfigData::default_deepseek_provider();
        let id = profile.id.clone();
        profile.useMultipleApiKeys = true;
        profile.apiKeyPool = (0..2).map(|i| ApiKeyInfo::new(i.to_string(), format!("fixture-secret-{i}"))).collect();
        profile.apiKeyPool[0].usageCount = 6;
        manager.replaceDefaultProviderProfile(profile.clone()).await.unwrap();
        let baseline = journal.preferenceHistory().await.unwrap();
        let sync = async |ops: &[SyncOperation]| {
            applyOperations(second.host.clone(), &schema(), &[], ops, |_, _| true).await.unwrap();
        };
        sync(&baseline).await;
        assert_eq!(peer.reserveProviderApiKey(&id).await.unwrap(), "fixture-secret-0");
        let key = manager.reserveProviderApiKey(&id).await.unwrap();
        manager.reportProviderApiKey(&id, &key, 0, ApiKeyOutcome::Authentication).await.unwrap();
        assert_eq!(manager.reserveProviderApiKey(&id).await.unwrap(), "fixture-secret-1");
        manager.reportProviderApiKey(&id, &key, 0, ApiKeyOutcome::Success).await.unwrap();
        let mut updates = journal.preferenceHistory().await.unwrap();
        updates.retain(|op| !baseline.iter().any(|base| base.opId == op.opId));
        assert_eq!(updates.len(), 3);
        for op in &updates {
            let body = op.payload.to_string();
            assert!(!body.contains("fixture-secret") && !body.contains("\"models\"") && !body.contains("\"apiKeyPool\""));
        }
        sync(&updates).await;
        sync(&updates).await;
        let saved = peer.getProviderProfile(&id).await.unwrap();
        assert_eq!(saved.models, profile.models);
        assert_eq!(saved.currentKeyIndex, 1);
        assert_eq!(saved.apiKeyPool[0].usageCount, 8);
        assert_eq!(saved.apiKeyPool[0].errorCount, 1);
        assert_eq!(saved.apiKeyPool[1].usageCount, 1);
        assert!(saved.apiKeyPool[1].lastUsed > 0);
    }

    /// Migrates released catalog files on the sender before replaying their current-version operations.
    #[tokio::test]
    async fn owners_prepare_migrated_catalogs_before_peer_replay() {
        use operit_store::PreferencesDataStore::CoreNodeSecretStore;
        use operit_store::SyncOperationStore::SyncOperationStore;
        let source = Fixture::new();
        let target = Fixture::new();
        let provider = operit_model::ModelConfigData::default_deepseek_provider();
        let providerKey = format!("provider_{}", provider.id);
        let tts = json!({"id":"remote-tts","name":"Remote TTS","providerType":"HTTP_TTS","endpoint":"https://example.test/tts",
            "apiKey":"","model":"voice","voice":"a","responseFormat":"mp3","speed":1.0,"createdAt":1,"updatedAt":2});
        let stt = json!({"id":"remote-stt","name":"Remote STT","providerType":"HTTP_STT","endpoint":"https://example.test/stt",
            "apiKey":"","model":"speech","fileFieldName":"file","modelFieldName":"model","languageFieldName":"language",
            "responseTextJsonPath":"text","headers":[],"createdAt":1,"updatedAt":2});
        for (path, key, value, version) in [
            (
                RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH,
                providerKey.as_str(),
                serde_json::to_string(&provider).unwrap(),
                3,
            ),
            (
                RuntimeStorageLayout::TTS_CONFIGS_PREFERENCES_PATH,
                "tts_config_remote-tts_json",
                tts.to_string(),
                1,
            ),
            (
                RuntimeStorageLayout::STT_CONFIGS_PREFERENCES_PATH,
                "stt_config_remote-stt_json",
                stt.to_string(),
                1,
            ),
        ] {
            CoreNodeSecretStore::newWithStorage(source.host.clone(), path)
                .withSchema(version, |_, _| Ok(()))
                .edit(|preferences| preferences.set(&stringPreferencesKey(key), value)).await
                .unwrap();
        }
        assert!(prepare(source.host.clone()).await.is_empty());
        let models = ModelConfigManager::preferenceStore(
            source.host.clone(),
            RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH,
        );
        let mut migrated = models
            .data().await
            .unwrap()
            .get(&stringPreferencesKey(&providerKey))
            .unwrap()
            .clone();
        migrated["name"] = json!("Migrated peer provider");
        models
            .edit(|preferences| {
                preferences.set(&stringPreferencesKey(&providerKey), migrated.clone())
            }).await
            .unwrap();
        let journal = SyncOperationStore::new(
            source.host.clone(),
            RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH,
        );
        let operations = journal.preferenceHistory().await.unwrap();
        let outcomes = applyIndependentOperations(
            target.host.clone(),
            &schema(),
            &[],
            &operations,
            |_, _| true,
        )
        .await;
        assert!(
            outcomes
                .iter()
                .all(|outcome| !outcome.skipped && outcome.result.is_ok()),
            "{:?}",
            outcomes
                .iter()
                .map(|outcome| &outcome.result)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            ModelConfigManager::preferenceStore(
                target.host.clone(),
                RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH
            )
            .data().await
            .unwrap()
            .get(&stringPreferencesKey(&providerKey)),
            Some(&migrated)
        );
        assert_eq!(
            TtsConfigManager::preferenceStore(
                target.host.clone(),
                RuntimeStorageLayout::TTS_CONFIGS_PREFERENCES_PATH
            )
            .data().await
            .unwrap()
            .get(&stringPreferencesKey("tts_config_remote-tts_json"))
            .unwrap()["id"],
            "remote-tts"
        );
        assert_eq!(
            SttConfigManager::preferenceStore(
                target.host.clone(),
                RuntimeStorageLayout::STT_CONFIGS_PREFERENCES_PATH
            )
            .data().await
            .unwrap()
            .get(&stringPreferencesKey("stt_config_remote-stt_json")),
            Some(&stt)
        );
        let archived = SyncOperationStore::new(
            target.host.clone(),
            RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH,
        )
        .preferenceHistory().await
        .unwrap();
        for operation in &operations {
            assert!(
                archived.contains(operation),
                "original operation must remain immutable"
            );
        }
        assert_eq!(journal.preferenceHistory().await.unwrap(), operations);
    }

    /// Imports historical counters locally and preserves current-version transactions on repeated delivery.
    #[tokio::test]
    async fn upgraded_api_owner_publishes_current_counter_transactions() {
        use super::super::ApiPreferences::ApiPreferences;
        use operit_store::PreferencesDataStore::CoreNodeStateStore;
        use operit_store::SyncOperationStore::SyncOperationStore;
        let source = Fixture::new();
        let target = Fixture::new();
        let path = operit_util::RuntimeStorageLayout::API_PREFERENCES_PATH;
        let counter = stringPreferencesKey("token_input_test");
        CoreNodeStateStore::newWithStorage(source.host.clone(), path)
            .withSchema(1, |_, _| Ok(()))
            .edit(|preferences| preferences.set(&counter, "10")).await
            .unwrap();
        assert!(prepare(source.host.clone()).await.is_empty());
        ApiPreferences::store(source.host.clone())
            .try_edit_result(|preferences| {
                preferences.incrementInteger(&counter, 2)?;
                preferences.set(&stringPreferencesKey("enable_tools"), true);
                Ok::<(), operit_store::PreferencesDataStore::PreferencesDataStoreError>(())
            }).await
            .unwrap();
        let operations = SyncOperationStore::new(
            source.host.clone(),
            RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH,
        )
        .preferenceHistory().await
        .unwrap();
        assert!(operations
            .iter()
            .all(|operation| operation.payload["schemaVersion"] == 3));
        for _ in 0..2 {
            let outcomes = applyIndependentOperations(
                target.host.clone(),
                &schema(),
                &[],
                &operations,
                |_, _| true,
            )
            .await;
            assert!(
                outcomes
                    .iter()
                    .all(|outcome| !outcome.skipped && outcome.result.is_ok()),
                "{:?}",
                outcomes
                    .iter()
                    .map(|outcome| &outcome.result)
                    .collect::<Vec<_>>()
            );
            let data = ApiPreferences::store(target.host.clone()).data().await.unwrap();
            assert_eq!(data.get(&counter), Some(&json!(12)));
            assert_eq!(
                data.get(&stringPreferencesKey("enable_tools")),
                Some(&json!(true))
            );
        }
    }

    /// Old business originals cannot overwrite leased topology already imported by live projection.
    #[tokio::test]
    async fn historical_topology_is_receipted_without_replay_or_file_correction() {
        let fixture = Fixture::new();
        let path = format!("{}/old-peer.preferences.json", RuntimeStorageLayout::RUNTIME_SPACE_TOPOLOGY_DIR_PATH);
        let bytes = serde_json::to_vec(&json!({"__operit_preferences_schema_version":3,
            "record":{"nodeId":"old-peer","peers":[],"links":[],"updatedAt":20}})).unwrap();
        fixture.host.writeBytesAtomically(&path, &bytes).unwrap();
        let operation = historical(&path, "record", json!({"nodeId":"old-peer","updatedAt":1}), 0, false, 1);
        let journal = operit_store::SyncOperationStore::SyncOperationStore::new(
            fixture.host.clone(), RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH);
        journal.receiveOperations(std::slice::from_ref(&operation)).await.unwrap();
        assert!(prepare(fixture.host.clone()).await.is_empty());
        assert_eq!(journal.pendingOperationCount().await.unwrap(), 0);
        assert!(operit_store::SyncOperationStore::SyncOperationKnowledge::containsSequence(
            &journal.receipt().await.unwrap(), &operation.originDeviceId, operation.sequence));
        assert_eq!(fixture.host.readBytes(&path).unwrap(), bytes);
        assert!(schema().owner(&path).unwrap().is_none());
    }

    /// Released Space journals omitted schemaVersion and stored record as encoded JSON.
    #[tokio::test]
    async fn historical_space_records_stay_typed_after_replay_and_reopen() {
        use operit_store::CoreSpaceStore::CoreSpaceStore;
        let fixture = Fixture::new();
        let record = json!({"spaceId":"old-space","spaceName":"ios-aarch64","spaceRevision":12,
            "nodeId":"old-peer","joinedAt":1,"updatedAt":2});
        let mut operations = Vec::new();
        for (index, directory) in [
            RuntimeStorageLayout::RUNTIME_SPACE_MEMBERS_DIR_PATH,
            RuntimeStorageLayout::RUNTIME_SPACE_DEVICE_PROFILES_DIR_PATH,
            RuntimeStorageLayout::RUNTIME_SPACE_DEVICE_PRESENCE_DIR_PATH,
        ]
        .iter()
        .enumerate()
        {
            let path = format!("{directory}/old-peer.preferences.json");
            fixture
                .host
                .writeBytesAtomically(
                    &path,
                    &serde_json::to_vec(&json!({
                        "record":record.to_string(),"__operit_preferences_schema_version":0,
                    }))
                    .unwrap(),
                )
                .unwrap();
            // Anchor the archived source before the opaque record codec upgrades it.
            let source = PreferencesDataStore::newWithStorage(fixture.host.clone(), &path)
                .withSchema(0, |_, _| Ok(()));
            let checkpoint = source.syncSnapshot().await.unwrap();
            assert!(source.repairSyncedSnapshot(&checkpoint.token().unwrap(), &checkpoint).await.unwrap());
            // Released schema-2 files could still hold the archived JSON string.
            PreferencesDataStore::newWithStorage(fixture.host.clone(), &path)
                .withSchema(2, |_, _| Ok(())).data().await.unwrap();
            let mut operation = historical(
                &path,
                "record",
                json!(record.to_string()),
                0,
                false,
                index as i64 + 1,
            );
            operation
                .payload
                .as_object_mut()
                .unwrap()
                .remove("schemaVersion");
            operations.push(operation);
        }
        let journal = operit_store::SyncOperationStore::SyncOperationStore::new(
            fixture.host.clone(),
            RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH,
        );
        journal.receiveOperations(&operations).await.unwrap();
        for _ in 0..2 {
            let outcomes = applyIndependentOperations(
                fixture.host.clone(),
                &schema(),
                &[],
                &operations,
                |_, _| true,
            )
            .await;
            assert!(
                outcomes.iter().all(|outcome| outcome.result.is_ok()),
                "{:?}",
                outcomes
                    .iter()
                    .map(|outcome| &outcome.result)
                    .collect::<Vec<_>>()
            );
            assert!(outcomes.iter().all(|outcome| !outcome.skipped));
            assert_eq!(journal.pendingOperationCount().await.unwrap(), 0);
            for op in &operations { assert!(journal.preferenceHistory().await.unwrap().contains(op)); }
            for operation in &operations {
                let path = operation.payload["storagePath"].as_str().unwrap();
                let data = PreferencesDataStore::newWithStorage(fixture.host.clone(), path)
                    .data().await
                    .unwrap();
                assert_eq!(data.get(&stringPreferencesKey("record")), Some(&record));
            }
            CoreSpaceStore::new(fixture.host.clone())
                .initialize().await
                .unwrap();
        }
        let journal = operit_store::SyncOperationStore::SyncOperationStore::new(
            fixture.host.clone(),
            RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH,
        );
        for operation in operations {
            assert!(
                journal.preferenceHistory().await.unwrap().contains(&operation),
                "original operation must remain immutable"
            );
        }
    }

    /// Generic string entries remain strings even when their contents happen to be valid JSON.
    #[tokio::test]
    async fn declared_plain_string_values_are_never_guessed_as_encoded_json() {
        let fixture = Fixture::new();
        let path = &format!("{}/literal.preferences.json", RuntimeStorageLayout::CONFIG_PREFERENCES_DIR_PATH);
        PreferencesDataStore::newWithStorage(fixture.host.clone(), path)
            .withSchema(1, |_, _| Ok(()))
            .data().await
            .unwrap();
        let original = json!("{\"id\":\"literal\"}");
        let operation = historical(path, "literal", original.clone(), 1, false, 1);
        let outcomes = applyIndependentOperations(
            fixture.host.clone(),
            &PreferenceMergeSchema {
                stores: vec![PreferenceMergeStore::values(
                    path,
                    false,
                    |storage, path| {
                        operit_store::PreferencesDataStore::PreferencesDataStore::newWithStorage(
                            storage, path,
                        )
                    })],
            },
            &[],
            &[operation],
            |_, _| true,
        )
        .await;
        assert!(
            outcomes.iter().all(|outcome| outcome.result.is_ok()),
            "{:?}",
            outcomes
                .iter()
                .map(|outcome| &outcome.result)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            PreferencesDataStore::newWithStorage(fixture.host.clone(), path)
                .data().await
                .unwrap()
                .get(&stringPreferencesKey("literal")),
            Some(&original)
        );
    }

    /// Converges two real storage hosts after disconnected edits, reversed pages and repeated delivery.
    #[tokio::test]
    async fn two_hosts_converge_after_offline_counter_transactions() {
        use super::super::ApiPreferences::ApiPreferences;
        use operit_store::SyncOperationStore::SyncOperationStore;
        let first = Fixture::new();
        let second = Fixture::new();
        let firstStore = ApiPreferences::store(first.host.clone());
        let secondStore = ApiPreferences::store(second.host.clone());
        let firstJournal = SyncOperationStore::new(
            first.host.clone(),
            RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH,
        );
        let secondJournal = SyncOperationStore::new(
            second.host.clone(),
            RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH,
        );
        let key = stringPreferencesKey("token_input_test");
        firstStore
            .edit(|preferences| preferences.set(&key, 10)).await
            .unwrap();
        let baseline = firstJournal.preferenceHistory().await.unwrap();
        let outcomes = applyIndependentOperations(
            second.host.clone(),
            &schema(),
            &[],
            &baseline,
            |_, _| true,
        )
        .await;
        assert!(outcomes.iter().all(|outcome| outcome.result.is_ok()));
        firstStore
            .edit(|preferences| {
                preferences.incrementInteger(&key, 2).unwrap();
            }).await
            .unwrap();
        secondStore
            .edit(|preferences| {
                preferences.incrementInteger(&key, 3).unwrap();
            }).await
            .unwrap();
        let firstHistory = firstJournal.preferenceHistory().await.unwrap();
        let secondHistory = secondJournal.preferenceHistory().await.unwrap();
        for (host, incoming) in [
            (first.host.clone(), secondHistory),
            (second.host.clone(), firstHistory),
        ] {
            let journal =
                SyncOperationStore::new(host.clone(), RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH);
            for _ in 0..2 {
                for operation in incoming.iter().rev() {
                    journal.receiveOperations(&[operation.clone()]).await.unwrap();
                    let history = journal.preferenceHistory().await.unwrap();
                    let outcomes = applyIndependentOperations(
                        host.clone(),
                        &schema(),
                        &history,
                        &[operation.clone()],
                        |_, _| true,
                    )
                    .await;
                    assert!(outcomes.iter().all(|outcome| outcome.result.is_ok()));
                    journal.completeOperations(&[operation.clone()]).await.unwrap();
                }
            }
        }
        assert_eq!(firstStore.data().await.unwrap().get(&key), Some(&json!(15)));
        assert_eq!(secondStore.data().await.unwrap().get(&key), Some(&json!(15)));
        assert_eq!(
            firstJournal.preferenceHistory().await.unwrap(),
            secondJournal.preferenceHistory().await.unwrap()
        );
        assert_eq!(firstJournal.preferenceHistory().await.unwrap().len(), 3);
        assert!(firstJournal.pendingOperations().await.unwrap().is_empty());
        assert!(secondJournal.pendingOperations().await.unwrap().is_empty());
    }

    /// Background sync imports unopened preference owners without reviving retired extension settings.
    #[tokio::test]
    async fn preparation_imports_unopened_owners_once_through_the_shared_schema() {
        let fixture = Fixture::new();
        let sidebar = operit_util::RuntimeStorageLayout::SIDEBAR_DOCK_PREFERENCES_PATH.to_owned();
        let extension = operit_store::ExtensionStore::legacySettingsPath("package", "unopened", "space").unwrap();
        fixture
            .host
            .writeBytesAtomically(&sidebar, br#"{"layout":"{\"wide\":true}"}"#)
            .unwrap();
        fixture
            .host
            .writeBytesAtomically(&extension, br#"{"settings":"{\"enabled\":true}"}"#)
            .unwrap();
        assert_eq!(prepare(fixture.host.clone()).await, Vec::<String>::new());
        let journal = operit_store::SyncOperationStore::SyncOperationStore::new(
            fixture.host.clone(),
            RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH,
        );
        let history = journal.preferenceHistory().await.unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(
            PreferencesDataStore::newWithStorage(fixture.host.clone(), &sidebar)
                .data().await
                .unwrap()
                .get(&stringPreferencesKey("layout")),
            Some(&json!({"wide":true}))
        );
        assert!(!history
            .iter()
            .any(|operation| operation.payload["storagePath"] == extension));
        assert!(!fixture
            .host
            .exists(RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH)
            .unwrap());
        assert!(prepare(fixture.host.clone()).await.is_empty());
        assert_eq!(journal.preferenceHistory().await.unwrap(), history);
    }

    /// Creates the three retired source paths that previously left fifteen operations pending.
    async fn retired_extension_operations(source: &Fixture) -> Vec<SyncOperation> {
        for path in [
            RuntimeStorageLayout::PACKAGE_MANAGER_PREFERENCES_PATH.to_owned(),
            operit_store::ExtensionStore::legacySettingsPath("package", "demo", "space").unwrap(),
            operit_store::ExtensionStore::legacySettingsPath("skill", "demo", "space").unwrap(),
        ] {
            let store = PreferencesDataStore::newWithStorage(source.host.clone(), path)
                .withSchema(2, |_, _| Ok(()));
            for order in 1..=5 {
                store
                    .edit(|preferences| {
                        preferences.set(&stringPreferencesKey("settings"), json!({"order":order}))
                    }).await
                    .unwrap();
            }
        }
        let journal = operit_store::SyncOperationStore::SyncOperationStore::new(
            source.host.clone(),
            RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH,
        );
        let operations = journal.preferenceHistory().await.unwrap();
        assert_eq!(operations.len(), 15);
        operations
    }

    /// Commits the existing extension migration before retiring sources and keeps new-owner edits authoritative.
    #[tokio::test]
    async fn layout_migrates_local_extension_settings_and_confirms_retired_history() {
        use operit_store::ExtensionStore::{ExtensionRecord, ExtensionStore};
        use operit_store::SyncOperationStore::SyncOperationStore;
        let source = Fixture::new();
        let incoming = retired_extension_operations(&source).await;
        let target = Fixture::new();
        let recordPath = operit_store::ExtensionStore::recordPath("package", "demo", "space").unwrap();
        let settingsPath =
            operit_store::ExtensionStore::legacySettingsPath("package", "demo", "space").unwrap();
        let record = ExtensionRecord {
            schemaVersion: 0,
            kind: "package".into(),
            id: "demo".into(),
            scope: "space".into(),
            sourceName: "demo.toolpkg".into(),
            files: std::collections::BTreeMap::new(),
            settings: json!({"members":["demo"],"enabledNames":[],"disabledNames":[],"subpackageStates":{},"order":0,"builtin":false,"installationId":"00000000000000000000000000000000"}),
        };
        target
            .host
            .writeBytesAtomically(&recordPath, &serde_json::to_vec(&record).unwrap())
            .unwrap();
        target
            .host
            .writeBytesAtomically(
                &settingsPath,
                &serde_json::to_vec(&json!({
                    "__operit_preferences_schema_version":1,
                    "settings":json!({"order":7,"builtin":true}).to_string()
                }))
                .unwrap(),
            )
            .unwrap();
        let journal = SyncOperationStore::new(
            target.host.clone(),
            RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH,
        );
        journal.receiveOperations(&incoming).await.unwrap();
        let mut pending = journal.pendingOperations().await.unwrap();
        let mut history = journal.preferenceMergeHistory().await.unwrap();
        assert_eq!(
            layout(target.host.clone())
                .prepareOperations(&mut history, &mut pending).await
                .unwrap(),
            0
        );
        assert_eq!(pending.len(), 15);
        assert_eq!(journal.pendingOperationCount().await.unwrap(), 15);
        assert!(journal.preferenceHistory().await.unwrap().is_empty());
        let extensions = ExtensionStore::new(target.host.clone());
        let mut migrated = extensions.record("package", "demo").await.unwrap();
        assert_eq!(migrated.schemaVersion, 1);
        assert_eq!(migrated.settings["order"], 7);
        assert_eq!(migrated.settings["builtin"], false);
        assert!(!target
            .host
            .exists(&operit_store::ExtensionStore::legacySettingsPath("skill", "demo", "space").unwrap())
            .unwrap());
        migrated.settings["order"] = json!(9);
        extensions
            .setSettings("package", "demo", migrated.settings).await
            .unwrap();
        PreferencesDataStore::newWithStorage(source.host.clone(), settingsPath)
            .withSchema(2, |_, _| Ok(()))
            .edit(|preferences| {
                preferences.set(&stringPreferencesKey("settings"), json!({"order":99}))
            }).await
            .unwrap();
        let delayed = SyncOperationStore::new(
            source.host.clone(),
            RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH,
        )
        .preferenceHistory().await
        .unwrap();
        journal.receiveOperations(&delayed).await.unwrap();
        let mut pending = journal.pendingOperations().await.unwrap();
        assert_eq!(
            layout(target.host.clone())
                .prepareOperations(&mut history, &mut pending).await
                .unwrap(),
            0
        );
        assert_eq!(
            extensions.record("package", "demo").await.unwrap().settings["order"],
            9
        );
        assert_eq!(journal.pendingOperationCount().await.unwrap(), 16);
        assert!(pending.iter().any(|op|op.payload["settings"] == json!(99) || op.payload["value"]["order"] == 99));
        let declarations = schema();
        let registry = operit_store::PreferenceMerge::registry(target.host.clone(), &declarations, [], |_, _| true).await.unwrap();
        let report = registry.receive(&[]).await.unwrap();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert!(report.pending.is_empty());
        assert_eq!(report.skipped, 16);
        assert_eq!(extensions.record("package", "demo").await.unwrap().settings["order"], 9);
        assert_eq!(journal.preferenceHistory().await.unwrap().len(), 16);
    }

    /// Failed business migration leaves the layout uncommitted and preserves all received originals.
    #[tokio::test]
    async fn failed_extension_layout_preserves_pending_until_business_migration_succeeds() {
        use operit_store::SyncOperationStore::SyncOperationStore;
        let source = Fixture::new();
        let incoming = retired_extension_operations(&source).await;
        let target = Fixture::new();
        let broken = &format!("{}/package-{}.json", operit_store::ExtensionStore::SPACE_EXTENSION_RECORDS, "a".repeat(64));
        target
            .host
            .writeBytesAtomically(broken, b"invalid record")
            .unwrap();
        let journal = SyncOperationStore::new(
            target.host.clone(),
            RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH,
        );
        journal.receiveOperations(&incoming).await.unwrap();
        let mut pending = journal.pendingOperations().await.unwrap();
        let before = pending.clone();
        let mut history = Vec::new();
        assert!(layout(target.host.clone())
            .prepareOperations(&mut history, &mut pending).await
            .is_err());
        assert_eq!(pending, before);
        assert_eq!(journal.pendingOperationCount().await.unwrap(), 15);
        assert!(!target
            .host
            .exists(RuntimeStorageLayout::RUNTIME_SYNC_PREFERENCE_LAYOUT_PATH)
            .unwrap());
        target.host.delete(broken, false).unwrap();
        assert_eq!(
            layout(target.host.clone())
                .prepareOperations(&mut history, &mut pending).await
                .unwrap(),
            0
        );
        assert_eq!(journal.pendingOperationCount().await.unwrap(), 15);
        assert_eq!(journal.pendingOperations().await.unwrap(), before);
        assert!(journal.preferenceHistory().await.unwrap().is_empty());
    }
    /// The production theme owner retains collection absence through migration and correction.
    #[tokio::test]
    async fn theme_collection_migration_and_correction_preserve_late_history_priority() {
        use operit_store::{PreferenceMerge::applyOperations, Transaction};
        use super::super::UserPreferencesManager::UserPreferencesManager;
        let source = Fixture::new();
        let target = Fixture::new();
        let path = RuntimeStorageLayout::USER_PREFERENCES_PATH;
        let record = |id: &str| json!({"id":id,"name":id,
            "snapshot":serde_json::from_str::<Value>(include_str!("theme_snapshot_fixture.json")).unwrap(),
            "createdAt":1,"updatedAt":1});
        let old_schema = PreferenceMergeSchema { stores: vec![PreferenceMergeStore {
            path:path.into(),encrypted:false,
            open: |host,path| PreferencesDataStore::newWithStorage(host,path).withSchema(2,|_,_|Ok(())),
            merge: StoragePreferencesMergeDescriptor {version:1,catalog:None,references:vec![],projection:None},
        }] };
        let original = historical(path,"theme_configs",json!([record("kept")]),2,false,50);
        applyOperations(source.host.clone(),&old_schema,&[],&[original],|_,_|true)
            .await
            .unwrap();
        let old = PreferencesDataStore::newWithStorage(source.host.clone(),path).withSchema(2,|_,_|Ok(()));
        let checkpoint = old.syncSnapshot().await.unwrap();
        assert!(old.repairSyncedSnapshot(&checkpoint.token().unwrap(),&checkpoint).await.unwrap());
        let source_store = UserPreferencesManager::store(source.host.clone());
        source_store.prepareSync().await.unwrap();
        applyOperations(source.host.clone(),&schema(),&[],&[],|_,_|true)
            .await
            .unwrap();
        let authority = source_store.syncSnapshot().await.unwrap();
        // Preserve source context before installing the authority's canonical correction.
        let target_source = (old_schema.stores[0].open)(target.host.clone(), path);
        assert!(target_source.repairSyncedSnapshot(&target_source.syncSnapshot().await.unwrap().token().unwrap(), &checkpoint).await.unwrap());
        let target_store = UserPreferencesManager::store(target.host.clone());
        target_store.prepareSync().await.unwrap();
        assert!(target_store.repairSyncedSnapshot(&target_store.syncSnapshot().await.unwrap().token().unwrap(),&authority).await.unwrap());
        for revision in [40,60] {
            let incoming = historical(path,"theme_configs",json!([record("kept"),record("unseen")]),2,false,revision);
            for host in [source.host.clone(),target.host.clone()] {
                applyOperations(host,&schema(),&[],&[incoming.clone()],|_,_|true)
                    .await
                    .unwrap();
            }
            assert_eq!(target_store.data().await.unwrap().contains(&stringPreferencesKey("theme_config_unseen")),revision == 60);
            assert_eq!(source_store.syncSnapshot().await.unwrap().data,target_store.syncSnapshot().await.unwrap().data);
        }
        assert_eq!(authority.data.revision,checkpoint.data.revision);
        assert!(checkpoint.covered.is_subset(&authority.covered));
        assert_eq!(authority.covered.difference(&checkpoint.covered).count(), 1);
        assert!(authority.covered.difference(&checkpoint.covered).all(|id| id.starts_with("~init:")));
        assert!(Transaction::compare(&source_store.syncSnapshot().await.unwrap(),&target_store.syncSnapshot().await.unwrap()).unwrap().is_none());
    }

}

/// Supplies a stable host secret interface for legacy encrypted owner fixtures.
#[cfg(test)]
fn installTestHostSecrets() {
    struct TestSecrets;
    impl operit_host_api::HostSecretStore for TestSecrets {
        fn readSecret(&self, key: &str) -> operit_host_api::HostResult<Option<Vec<u8>>> {
            if key != "operit.preferences.encryption_key.v1" {
                return Err(operit_host_api::HostError::new("unexpected test secret key"));
            }
            Ok(Some(br#"{"format":"operit.preferences.encryption.key","version":1,"algorithm":"XChaCha20Poly1305","keyId":"owner-fixture","key":"AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}"#.to_vec()))
        }
        fn writeSecret(&self, _: &str, _: &[u8]) -> operit_host_api::HostResult<()> {
            panic!("existing fixture key must not be replaced")
        }
        fn deleteSecret(&self, _: &str) -> operit_host_api::HostResult<()> {
            panic!("existing fixture key must not be deleted")
        }
    }
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        operit_store::setDefaultHostSecretStore(Arc::new(TestSecrets));
        operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(
            operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new(),
        ));
    });
}

#[cfg(test)]
#[path = "PreferenceMigrationTests.rs"]
mod preference_migration_tests;
