//! Real owner migrations must commute through the production file/SQL receive path.
use super::*;
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_store::{
    PreferenceMerge::applyOperations,
    PreferencesDataStore::{stringPreferencesKey, Preferences, PreferencesDataStore},
    SyncOperationStore::{SyncOperation, SyncOperationSemantics},
};
use operit_util::RuntimeStorageLayout as Layout;
use serde_json::{json, Value};

struct Fixture {
    root: std::path::PathBuf,
    host: Arc<dyn RuntimeStorageHost>,
}
impl Fixture {
    fn new() -> Self {
        super::installTestHostSecrets();
        let root =
            std::env::temp_dir().join(format!("operit-owner-migration-{}", uuid::Uuid::new_v4()));
        let host = Arc::new(NativeRuntimeStorageHost::new(
            root.join("runtime"),
            root.join("workspaces"),
        ));
        Self { root, host }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}
fn legacy<const VERSION: u32>(
    host: Arc<dyn RuntimeStorageHost>,
    path: &str,
) -> PreferencesDataStore {
    let store = match path {
        Layout::FUNCTIONAL_CONFIGS_PREFERENCES_PATH => {
            PreferencesDataStore::newWithStorage(host, path)
        }
        _ => PreferencesDataStore::newEncryptedWithStorage(host, path),
    };
    store.withSchema(VERSION, |_, _| Ok(()))
}
fn operation(
    path: &str,
    version: u32,
    n: i64,
    key: &str,
    action: &str,
    value: Value,
) -> SyncOperation {
    SyncOperation {
        opId: format!("remote:{n}"),
        originDeviceId: "remote".into(),
        sequence: n,
        domain: "preferences".into(),
        entityType: "entry".into(),
        entityId: serde_json::to_string(&(path, key)).unwrap(),
        operation: action.into(),
        semantics: match action {
            "patch_object" => SyncOperationSemantics::Transaction,
            _ => SyncOperationSemantics::EntityState,
        },
        payload: json!({"storagePath":path,"key":key,"value":value,"schemaVersion":version,
            "formatVersion":2,"encrypted":path != Layout::FUNCTIONAL_CONFIGS_PREFERENCES_PATH}),
        createdAt: 2_000_000_000_000 + n,
        schemaVersion: 1,
    }
}
/// Verifies that migration and operation replay produce the same data in either order.
async fn commutes<const VERSION: u32>(
    path: &str,
    seed: impl Fn(&mut Preferences),
    operations: &[SyncOperation],
) {
    let actual = Fixture::new();
    let expected = Fixture::new();
    let old = legacy::<VERSION>(actual.host.clone(), path);
    old.edit(seed).await.unwrap();
    let baseline = old.syncSnapshot().await.unwrap();
    assert!(old
        .repairSyncedSnapshot(&baseline.token().unwrap(), &baseline).await
        .unwrap());
    let reference = legacy::<VERSION>(expected.host.clone(), path);
    let empty = reference.syncSnapshot().await.unwrap();
    assert!(reference
        .repairSyncedSnapshot(&empty.token().unwrap(), &baseline).await
        .unwrap());
    let old_schema = PreferenceMergeSchema {
        stores: vec![PreferenceMergeStore::values(
            path,
            path != Layout::FUNCTIONAL_CONFIGS_PREFERENCES_PATH,
            legacy::<VERSION>,
        )],
    };
    applyOperations(
        expected.host.clone(),
        &old_schema,
        &[],
        operations,
        |_, _| true,
    )
    .await
    .unwrap();
    let expected_data = open(expected.host.clone(), path)
        .unwrap()
        .syncSnapshot().await
        .unwrap()
        .data;
    let normalized = open(actual.host.clone(), path)
        .unwrap()
        .syncSnapshot().await
        .unwrap();
    let receiver = Fixture::new();
    // Opaque migrations need the source checkpoint, even after a canonical correction.
    let source = legacy::<VERSION>(receiver.host.clone(), path);
    assert!(source
        .repairSyncedSnapshot(&source.syncSnapshot().await.unwrap().token().unwrap(), &baseline).await
        .unwrap());
    let store = open(receiver.host.clone(), path).unwrap();
    let empty = store.syncSnapshot().await.unwrap();
    assert!(store
        .repairSyncedSnapshot(&empty.token().unwrap(), &normalized).await
        .unwrap());
    for host in [actual.host.clone(), receiver.host.clone()] {
        for _ in 0..2 {
            applyOperations(host.clone(), &schema(), &[], operations, |_, _| true)
                .await
                .unwrap();
            let actual_data = open(host.clone(), path)
                .unwrap()
                .syncSnapshot().await
                .unwrap()
                .data;
            assert_eq!(
                actual_data, expected_data,
                "{path}: m(Apply(A,T)) = Apply(m(A),m_A(T))"
            );
        }
    }
}

#[tokio::test]
async fn tts_schema_zero_defaults_and_existing_selection_commute() {
    let path = Layout::TTS_CONFIGS_PREFERENCES_PATH;
    let select = operation(path, 0, 1, "current_tts_config_id", "set", json!("custom2"));
    commutes::<0>(path, |_| {}, &[select.clone()]).await;
    commutes::<0>(
        path,
        |values| {
            values.set(&stringPreferencesKey("current_tts_config_id"), "custom");
            values.set(
                &stringPreferencesKey("tts_config_list"),
                json!(["custom", "custom2"]).to_string(),
            );
            for id in ["custom", "custom2"] {
                values.set(&stringPreferencesKey(&format!("tts_config_{id}_json")), json!({
                "id":id,"name":id,"providerType":"HTTP_TTS","endpoint":"https://example.test/tts",
                "apiKey":"","model":"voice","voice":id,"responseFormat":"mp3","speed":1.0,
                "createdAt":1,"updatedAt":2,
            }).to_string());
            }
        },
        &[select],
    )
    .await;
    commutes::<0>(
        path,
        |_| {},
        &[operation(
            path,
            0,
            1,
            "current_tts_config_id",
            "delete",
            Value::Null,
        )],
    )
    .await;
}

#[tokio::test]
async fn functional_old_strings_native_objects_and_default_deletion_commute() {
    let path = Layout::FUNCTIONAL_CONFIGS_PREFERENCES_PATH;
    let binding = json!({"CHAT":{"providerId":"p","modelId":"m","followsChat":false},
        "TITLE_GENERATION":{"providerId":"p","modelId":"title","followsChat":false}});
    commutes::<0>(
        path,
        |_| {},
        &[
            operation(
                path,
                0,
                1,
                "function_model_binding",
                "set",
                json!(binding.to_string()),
            ),
            operation(path, 0, 2, "function_model_binding", "delete", Value::Null),
        ],
    )
    .await;
    commutes::<1>(
        path,
        |values| {
            values.set(
                &stringPreferencesKey("function_model_binding"),
                binding.to_string(),
            )
        },
        &[operation(
            path,
            1,
            1,
            "function_model_binding",
            "set",
            json!(binding.to_string()),
        )],
    )
    .await;
    commutes::<2>(
        path,
        |values| {
            values.set(
                &stringPreferencesKey("function_model_binding"),
                binding.clone(),
            )
        },
        &[operation(
            path,
            2,
            1,
            "function_model_binding",
            "set",
            binding.clone(),
        )],
    )
    .await;
}

#[tokio::test]
async fn model_type_normalization_preserves_name_patch_scope() {
    use operit_model::ModelConfigData::{ApiProviderType, ProviderProfile};
    let path = Layout::MODEL_CONFIGS_PREFERENCES_PATH;
    let mut record = serde_json::to_value(ProviderProfile::new(
        "p".into(),
        "P".into(),
        ApiProviderType::OTHER,
        String::new(),
    ))
    .unwrap();
    record["providerType"] = json!("IFLOW");
    record["providerTypeId"] = json!("IFLOW");
    commutes::<4>(
        path,
        |values| values.set(&stringPreferencesKey("provider_p"), record.clone()),
        &[operation(
            path,
            4,
            1,
            "provider_p",
            "patch_object",
            json!({"set":{"name":"Renamed"},"delete":[]}),
        )],
    )
    .await;
}

/// A current-format file seals an unreplayable format-8 original; new format-10 edits still commit.
#[tokio::test]
async fn model_correction_seals_missing_old_context_before_new_transactions() {
    use operit_store::{PreferenceMerge, SyncOperationStore::SyncOperationStore};
    use operit_model::ModelConfigData::{ApiProviderType, ProviderProfile};
    let path = Layout::MODEL_CONFIGS_PREFERENCES_PATH;
    let source = Fixture::new();
    let target = Fixture::new();
    for fixture in [&source, &target] {
        fixture.host.writeBytes(path, br#"{"__operit_preferences_schema_version":9}"#).unwrap();
    }
    let key = stringPreferencesKey("provider_p");
    let store = open(source.host.clone(), path).unwrap();
    store.edit(|values| values.set(&key, serde_json::to_value(ProviderProfile::new(
        "p".into(), "Current".into(), ApiProviderType::OTHER, String::new())).unwrap())).await.unwrap();
    let mut baseline = store.syncSnapshot().await.unwrap();
    let receiver = open(target.host.clone(), path).unwrap();
    assert!(receiver.repairSyncedSnapshot(&receiver.syncSnapshot().await.unwrap().token().unwrap(), &baseline).await.unwrap());
    let old = operation(path, 8, 1, "provider_p", "patch_object", json!({"set":{"name":"Old"},"delete":[]}));
    let declarations = schema();
    let registry = PreferenceMerge::registry(target.host.clone(), &declarations, [&old], |_,_|true).await.unwrap();
    let failed = registry.receive(&[old.clone()]).await.unwrap();
    assert_eq!(failed.skipped, 1);
    assert!(failed.outcomes[path].as_ref().unwrap_err().ends_with("format 8"));
    assert_eq!(registry.journal.skippedOperations().await.unwrap(), vec![old.clone()]);
    let current = registry.snapshot(&baseline.data.owner).await.unwrap();
    baseline.covered.extend(current.covered);
    baseline.node = baseline.node.max(current.node);
    baseline.covered.insert(old.opId.clone());
    for fixture in [&source, &target] {
        let registry = PreferenceMerge::registry(fixture.host.clone(), &declarations, [&old], |_,_|true).await.unwrap();
        let before = registry.snapshot(&baseline.data.owner).await.unwrap();
        assert!(registry.repair(&baseline.data.owner, &before.token().unwrap(), &baseline).await.unwrap());
        assert!(registry.journal.skippedOperations().await.unwrap().is_empty());
        assert!(registry.journal.pendingOperations().await.unwrap().is_empty());
        assert!(registry.snapshot(&baseline.data.owner).await.unwrap().covered.contains(&old.opId));
        assert!(registry.receive(&[old.clone()]).await.unwrap().applied.is_empty(), "late delivery stays sealed");
    }
    let journal = SyncOperationStore::new(source.host.clone(), Layout::RUNTIME_SYNC_DIR_PATH);
    assert_eq!(journal.preferenceHistory().await.unwrap(), registry.journal.preferenceHistory().await.unwrap(), "both peers share the replacement initialization");
    let before = journal.preferenceHistory().await.unwrap();
    store.edit(|values| {
        let mut value = values.get(&key).unwrap().clone();
        value["name"] = json!("After correction");
        values.set(&key, value);
    }).await.unwrap();
    let newer = journal.preferenceHistory().await.unwrap().into_iter().filter(|op| !before.contains(op)).collect::<Vec<_>>();
    assert!(!newer.is_empty());
    assert!(newer.iter().all(|op| op.payload["schemaVersion"] == 10));
    let applied = registry.receive(&newer).await.unwrap();
    assert!(applied.errors.is_empty() && applied.pending.is_empty() && applied.skipped == 0);
    assert_eq!(open(target.host.clone(), path).unwrap().syncSnapshot().await.unwrap().data, store.syncSnapshot().await.unwrap().data);
    assert_eq!(receiver.data().await.unwrap().get(&key).unwrap()["name"], json!("After correction"));
}

/// A newly edited desktop default cannot displace the phone's larger model file during correction.
#[tokio::test]
async fn model_correction_keeps_phone_models_despite_a_newer_desktop_edit() {
    use operit_model::ModelConfigData::{default_deepseek_provider, ModelProfile};
    use operit_store::{PreferenceMerge, Transaction};
    let path = Layout::MODEL_CONFIGS_PREFERENCES_PATH;
    let (phone, desktop) = (Fixture::new(), Fixture::new());
    for fixture in [&phone, &desktop] {
        fixture.host.writeBytes(path, br#"{"__operit_preferences_schema_version":9}"#).unwrap();
    }
    let mut provider = default_deepseek_provider();
    provider.models.extend([ModelProfile::new("phone-model-one".into()), ModelProfile::new("phone-model-two".into())]);
    let key = stringPreferencesKey(&format!("provider_{}", provider.id));
    let phone_store = open(phone.host.clone(), path).unwrap();
    phone_store.edit(|values| values.set(&key, serde_json::to_value(&provider).unwrap())).await.unwrap();
    let phone_snapshot = phone_store.syncSnapshot().await.unwrap();
    let desktop_store = open(desktop.host.clone(), path).unwrap();
    desktop_store.edit(|values| values.set(&key, serde_json::to_value(default_deepseek_provider()).unwrap())).await.unwrap();
    desktop_store.edit(|values| {
        let mut provider = values.get(&key).unwrap().clone();
        provider["endpoint"] = json!("https://desktop.invalid/v1");
        values.set(&key, provider);
    }).await.unwrap();
    let desktop_snapshot = desktop_store.syncSnapshot().await.unwrap();
    assert!(phone_snapshot.data.revision < desktop_snapshot.data.revision);
    let baseline = Transaction::compare(&phone_snapshot, &desktop_snapshot).unwrap().unwrap().source;
    assert_eq!(baseline.data, phone_snapshot.data);
    assert_eq!(Transaction::compare(&desktop_snapshot, &phone_snapshot).unwrap().unwrap().source, baseline);
    let declarations = schema();
    for fixture in [&phone, &desktop] {
        let registry = PreferenceMerge::registry(fixture.host.clone(), &declarations, [], |_,_|true).await.unwrap();
        let before = registry.snapshot(&baseline.data.owner).await.unwrap();
        assert!(registry.repair(&baseline.data.owner, &before.token().unwrap(), &baseline).await.unwrap());
        assert_eq!(registry.snapshot(&baseline.data.owner).await.unwrap().data, phone_snapshot.data);
    }
    let source = PreferenceMerge::registry(phone.host.clone(), &declarations, [], |_,_|true).await.unwrap();
    let target = PreferenceMerge::registry(desktop.host.clone(), &declarations, [], |_,_|true).await.unwrap();
    assert_eq!(source.journal.preferenceHistory().await.unwrap(), target.journal.preferenceHistory().await.unwrap());
    let before = source.journal.preferenceHistory().await.unwrap();
    phone_store.edit(|values| {
        let mut provider = values.get(&key).unwrap().clone();
        provider["models"].as_array_mut().unwrap().push(serde_json::to_value(ModelProfile::new("after-correction".into())).unwrap());
        values.set(&key, provider);
    }).await.unwrap();
    let newer = source.journal.preferenceHistory().await.unwrap().into_iter().filter(|op| !before.contains(op)).collect::<Vec<_>>();
    assert!(!newer.is_empty());
    let report = target.receive(&newer).await.unwrap();
    assert!(report.errors.is_empty() && report.pending.is_empty() && report.skipped == 0);
    assert_eq!(desktop_store.syncSnapshot().await.unwrap().data, phone_store.syncSnapshot().await.unwrap().data);
    assert_eq!(desktop_store.data().await.unwrap().get(&key).unwrap()["models"].as_array().unwrap().len(), provider.models.len() + 1);
}
