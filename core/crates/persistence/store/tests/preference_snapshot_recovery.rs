//! Final comparison and correction use the same durable preference snapshot.
use std::{
    path::PathBuf,
    sync::{atomic::{AtomicBool, AtomicUsize, Ordering}, Arc, OnceLock},
};

use operit_host_api::{HostError, HostResult, RuntimeSqliteConnection, RuntimeStorageEntry, RuntimeStorageHost};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_store::{
    CoreSpaceStore::CoreSpaceStore,
    PreferenceMerge::{self, PreferenceMergeSchema},
    PreferencesDataStore::{stringPreferencesKey, CoreNodeStateStore, PreferencesDataStore},
    SyncOperationStore::SyncOperationStore,
};
use serde_json::{json, Value};

struct ObservedHost {
    native: NativeRuntimeStorageHost,
    watched: OnceLock<String>,
    writes: AtomicUsize,
    empty_writes: AtomicUsize,
    fail_writes: AtomicBool,
    fail_on_write: AtomicUsize,
}
impl ObservedHost {
    fn before_write(&self, path: &str, bytes: &[u8]) -> HostResult<()> {
        if self.watched.get().map(String::as_str) == Some(path) {
            if self.fail_writes.load(Ordering::SeqCst) {
                return Err(HostError::new("interrupted snapshot restoration"));
            }
            let write = self.writes.fetch_add(1, Ordering::SeqCst) + 1;
            if self.fail_on_write.load(Ordering::SeqCst) == write {
                return Err(HostError::new("interrupted final file publication"));
            }
            let values: Value = serde_json::from_slice(bytes).unwrap();
            if values.get("record").is_none() {
                self.empty_writes.fetch_add(1, Ordering::SeqCst);
            }
        }
        Ok(())
    }
}
impl RuntimeStorageHost for ObservedHost {
    fn openTransactionDatabase(&self, path: &str) -> HostResult<Box<dyn RuntimeSqliteConnection>> {
        self.native.openTransactionDatabase(path)
    }
    fn runtimeRootDir(&self) -> Option<PathBuf> { self.native.runtimeRootDir() }
    fn workspaceRootDir(&self) -> Option<PathBuf> { self.native.workspaceRootDir() }
    fn readBytes(&self, path: &str) -> HostResult<Vec<u8>> { self.native.readBytes(path) }
    fn writeBytes(&self, path: &str, bytes: &[u8]) -> HostResult<()> {
        self.before_write(path, bytes)?;
        self.native.writeBytes(path, bytes)
    }
    fn writeBytesAtomically(&self, path: &str, bytes: &[u8]) -> HostResult<()> {
        self.before_write(path, bytes)?;
        self.native.writeBytesAtomically(path, bytes)
    }
    fn appendBytes(&self, path: &str, bytes: &[u8]) -> HostResult<()> { self.native.appendBytes(path, bytes) }
    fn flushFile(&self, path: &str) -> HostResult<()> { self.native.flushFile(path) }
    fn delete(&self, path: &str, recursive: bool) -> HostResult<()> { self.native.delete(path, recursive) }
    fn exists(&self, path: &str) -> HostResult<bool> { self.native.exists(path) }
    fn list(&self, path: &str) -> HostResult<Vec<RuntimeStorageEntry>> { self.native.list(path) }
}

struct Fixture {
    root: PathBuf,
    host: Arc<ObservedHost>,
    path: String,
}
impl Fixture {
    /// Watches the space projection after preparing it for sync.
    async fn new() -> Self {
        let result = Self::prepare().await;
        result.host.watched.set(result.path.clone()).unwrap();
        result
    }

    /// Creates observed native storage with the Host scheduler required by production replay.
    async fn prepare() -> Self {
        operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(
            operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new()));
        let root = std::env::temp_dir().join(format!("operit-snapshot-recovery-{}", uuid::Uuid::new_v4()));
        let host = Arc::new(ObservedHost {
            native: NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")),
            watched: OnceLock::new(), writes: AtomicUsize::new(0),
            empty_writes: AtomicUsize::new(0), fail_writes: AtomicBool::new(false), fail_on_write: AtomicUsize::new(0),
        });
        let space = CoreSpaceStore::new(host.clone()).initialize().await.unwrap();
        let path = format!("runtime/space/members/{}.preferences.json", space.members[0]);
        let result = Self { root, host, path };
        result.store().prepareSync().await.unwrap();
        result
    }
    fn store(&self) -> PreferencesDataStore {
        let owner = PreferenceMergeSchema::default().owner(&self.path).unwrap().unwrap();
        (owner.open)(self.host.clone(), &self.path)
    }
    fn journal(&self) -> SyncOperationStore { SyncOperationStore::new(self.host.clone(), "runtime/sync") }
    async fn clear_projection(&self) {
        CoreNodeStateStore::newWithStorage(self.host.clone(), &self.path).delete().await.unwrap();
    }
}
impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); }
}

/// Forced correction accepts an older, larger file and seals the smaller peer's newer history.
#[tokio::test]
async fn registry_restores_larger_older_contents_and_accepts_subsequent_edits() {
    let f = Fixture::new().await;
    let store = f.store();
    let key = stringPreferencesKey("retained_models");
    store.edit(|values| values.set(&key, json!(["phone-model".repeat(100)]))).await.unwrap();
    let mut source = store.syncSnapshot().await.unwrap();
    store.edit(|values| values.set(&key, json!([]))).await.unwrap();
    let current = store.syncSnapshot().await.unwrap();
    assert!(source.data.revision < current.data.revision);
    assert!(source.manifest().unwrap().contentBytes > current.manifest().unwrap().contentBytes);
    source.covered.extend(current.covered.iter().cloned());
    let schema = PreferenceMergeSchema::default();
    let registry = PreferenceMerge::registry(f.host.clone(), &schema, [], |_,_|true).await.unwrap();
    assert!(registry.repair(&source.data.owner, &current.token().unwrap(), &source).await.unwrap());
    assert_eq!(store.syncSnapshot().await.unwrap().data, source.data);
    let restored = store.syncSnapshot().await.unwrap();
    assert!(registry.repair(&source.data.owner, &restored.token().unwrap(), &current).await.unwrap_err().contains("ranks below"));
    assert_eq!(store.syncSnapshot().await.unwrap(), restored);
    store.edit(|values| values.set(&key, json!(["phone-model".repeat(100), "new-model"]))).await.unwrap();
    assert_eq!(store.data().await.unwrap().get(&key).unwrap().as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn comparison_restores_a_missing_space_projection_without_publishing_an_empty_record() {
    let f = Fixture::new().await;
    let store = f.store();
    let original = store.syncSnapshot().await.unwrap();
    let history = f.journal().preferenceHistory().await.unwrap();
    f.clear_projection().await;
    assert!(!f.host.exists(&f.path).unwrap());
    // Exercise the production registry, not only the DataStore adapter.
    let schema = PreferenceMergeSchema::default();
    let registry = PreferenceMerge::registry(f.host.clone(), &schema, [], |_, _| true).await.unwrap();
    let (snapshots, pending, errors) = registry.snapshots().await.unwrap();
    assert!(pending.is_empty());
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(snapshots.iter().find(|s| s.data.owner.path == f.path), Some(&original));
    assert!(CoreSpaceStore::new(f.host.clone()).space().is_ok());
    assert_eq!(f.host.empty_writes.load(Ordering::SeqCst), 0);
    assert_eq!(f.journal().preferenceHistory().await.unwrap(), history);
    let writes = f.host.writes.load(Ordering::SeqCst);
    for _ in 0..3 {
        assert_eq!(registry.snapshot(&original.data.owner).await.unwrap(), original);
        store.prepareSync().await.unwrap();
    }
    assert_eq!(f.host.writes.load(Ordering::SeqCst), writes, "unchanged comparison must not rewrite files");
}

#[tokio::test]
async fn a_schema_only_file_can_be_corrected_with_its_observed_token() {
    let f = Fixture::new().await;
    let store = f.store();
    let original = store.syncSnapshot().await.unwrap();
    let history = f.journal().preferenceHistory().await.unwrap();
    // Reproduce files produced by the previous consistency implementation, including a live cache.
    f.host.native.writeBytes(&f.path, br#"{"__operit_preferences_schema_version":3}"#).unwrap();
    let observed = store.syncSnapshot().await.unwrap();
    assert!(observed.data.values.is_empty());
    assert_ne!(observed.token().unwrap(), original.token().unwrap());
    assert!(store.repairSyncedSnapshot(&observed.token().unwrap(), &original).await.unwrap());
    assert_eq!(store.syncSnapshot().await.unwrap().data, original.data);
    assert!(CoreSpaceStore::new(f.host.clone()).space().is_ok());
    let compacted = f.journal().preferenceHistory().await.unwrap();
    assert_eq!(compacted.len(), 1);
    let initialization = operit_store::Transaction::compaction::Initialization::decode(&compacted[0]).unwrap().unwrap();
    assert_eq!(initialization.data, original.data);
    assert!(history.iter().all(|op|initialization.covered.contains(&op.opId)));
}

/// A broken projection remains a versioned correction target rather than becoming an authority or blocking prepare.
#[tokio::test]
async fn malformed_preferences_are_force_corrected_with_raw_file_cas() {
    let f = Fixture::new().await; let store = f.store();
    let source = store.syncSnapshot().await.unwrap();
    let file = operit_store::Transaction::preference::file_snapshot(&store, &source.token().unwrap()).await.unwrap();
    let schema = PreferenceMergeSchema::default();
    let registry = PreferenceMerge::registry(f.host.clone(), &schema, [], |_,_|true).await.unwrap();
    assert!(registry.manifests().await.unwrap().0.iter().any(|m| m.owner == source.data.owner && !m.damaged));
    f.host.native.writeBytes(&f.path, b"{broken").unwrap();
    let capture = store.syncSnapshot().await.unwrap();
    assert!(capture.manifest().unwrap().damaged);
    assert!(registry.manifests().await.unwrap().0.iter().any(|manifest|manifest.owner == source.data.owner && manifest.damaged));
    f.host.native.writeBytes(&f.path, b"{changed").unwrap();
    assert!(!registry.repair_file(&source.data.owner, &capture.token().unwrap(), &source, Some(&file), None).await.unwrap());
    let current = store.syncSnapshot().await.unwrap();
    assert!(registry.repair_file(&source.data.owner, &current.token().unwrap(), &source, Some(&file), None).await.unwrap());
    assert_eq!(f.host.readBytes(&f.path).unwrap(), file.as_bytes());
    assert_eq!(store.syncSnapshot().await.unwrap().data, source.data);
    assert!(!store.syncSnapshot().await.unwrap().manifest().unwrap().damaged);
}

#[tokio::test]
async fn correction_rejects_a_changed_file_even_when_the_sql_checkpoint_is_unchanged() {
    let f = Fixture::new().await;
    let store = f.store();
    let original = store.syncSnapshot().await.unwrap();
    let mut changed: Value = serde_json::from_slice(&f.host.readBytes(&f.path).unwrap()).unwrap();
    changed["record"]["spaceName"] = json!("changed outside the transaction API");
    let bytes = serde_json::to_vec(&changed).unwrap();
    f.host.native.writeBytes(&f.path, &bytes).unwrap();
    assert!(!store.repairSyncedSnapshot(&original.token().unwrap(), &original).await.unwrap());
    assert_eq!(f.host.readBytes(&f.path).unwrap(), bytes);
    let observed = store.syncSnapshot().await.unwrap();
    assert!(store.repairSyncedSnapshot(&observed.token().unwrap(), &original).await.unwrap());
    assert_eq!(store.syncSnapshot().await.unwrap().data, original.data);
}

#[tokio::test]
async fn a_failed_projection_restore_stays_absent_and_retries_from_the_same_checkpoint() {
    let f = Fixture::new().await;
    let original = f.store().syncSnapshot().await.unwrap();
    f.clear_projection().await;
    f.host.fail_writes.store(true, Ordering::SeqCst);
    assert!(f.store().syncSnapshot().await.is_err());
    assert!(!f.host.exists(&f.path).unwrap());
    f.host.fail_writes.store(false, Ordering::SeqCst);
    assert_eq!(f.store().syncSnapshot().await.unwrap(), original);
    assert_eq!(f.host.empty_writes.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn a_committed_record_deletion_is_preserved_when_its_projection_is_missing() {
    let f = Fixture::new().await;
    let store = f.store();
    store.edit(|values| { values.remove(&stringPreferencesKey("record")); }).await.unwrap();
    let deleted = store.syncSnapshot().await.unwrap();
    assert!(deleted.data.values.is_empty());
    f.clear_projection().await;
    assert_eq!(store.syncSnapshot().await.unwrap(), deleted);
    assert!(!f.host.exists(&f.path).unwrap(), "an empty owner needs no placeholder file");
}

#[tokio::test]
async fn interrupted_file_copy_recovers_the_exact_file_and_its_baseline() {
    use operit_store::Transaction::preference;
    let f = Fixture::new().await;
    let original = f.store().syncSnapshot().await.unwrap();
    let file = preference::file_snapshot(&f.store(), &original.token().unwrap()).await.unwrap() + "\n";
    f.host.native.writeBytes(&f.path, br#"{"__operit_preferences_schema_version":3}"#).unwrap();
    let observed = f.store().syncSnapshot().await.unwrap();
    f.host.fail_on_write.store(f.host.writes.load(Ordering::SeqCst) + 2, Ordering::SeqCst);
    assert!(preference::repair_file(&f.store(), &observed.token().unwrap(), &original, Some(&file)).await.is_err());
    // The SQL commit succeeded but final publication failed: the intent must finish the copy.
    let intent: Value = serde_json::from_slice(&f.host.readBytes(&f.path).unwrap()).unwrap();
    assert!(intent.get("__operit_transaction_commit").is_some());
    let recovered = f.store().syncSnapshot().await.unwrap();
    assert_eq!(recovered.data, original.data);
    assert!(original.covered.is_subset(&recovered.covered));
    assert_eq!(f.journal().preferenceHistory().await.unwrap().len(), 1);
    assert_eq!(f.host.readBytes(&f.path).unwrap(), file.as_bytes());
    assert!(CoreSpaceStore::new(f.host.clone()).space().is_ok());
}

/// A received edit recovers after final publication fails using its durable journal original.
#[tokio::test]
async fn received_increment_recovers_without_copying_its_original_into_the_file() {
    let source = Fixture::new().await;
    let target = Fixture::prepare().await;
    let path = "runtime/plugin_data/space/com.operit.test/counter.preferences.json";
    let key = stringPreferencesKey("counter");
    let source_store = PreferencesDataStore::newWithStorage(source.host.clone(),path);
    source_store.try_edit_result(|values|values.incrementInteger(&key,5)).await.unwrap();
    let incoming = source.journal().preferenceHistory().await.unwrap().into_iter()
        .filter(|operation|operation.payload["storagePath"] == path).collect::<Vec<_>>();
    assert!(!incoming.is_empty());
    let target_store = PreferencesDataStore::newWithStorage(target.host.clone(),path);
    target_store.prepareSync().await.unwrap();
    target.host.watched.set(path.into()).unwrap();
    target.host.writes.store(0,Ordering::SeqCst);
    target.host.fail_on_write.store(2,Ordering::SeqCst);
    let schema = PreferenceMergeSchema::default();
    let registry = PreferenceMerge::registry(target.host.clone(),&schema,&incoming,|_,_|true).await.unwrap();
    assert!(!registry.receive(&incoming).await.unwrap().errors.is_empty());
    let intent: Value = serde_json::from_slice(&target.host.readBytes(path).unwrap()).unwrap();
    assert_eq!(intent["__operit_transaction_commit"]["originals"],json!([]));
    assert!(!intent["__operit_transaction_commit"]["completed"].as_array().unwrap().is_empty());
    let reopened = Arc::new(NativeRuntimeStorageHost::new(target.root.join("runtime"),target.root.join("workspaces")));
    let recovered = PreferencesDataStore::newWithStorage(reopened.clone(),path).syncSnapshot().await.unwrap();
    assert_eq!(recovered.data.values["counter"],json!(5));
    let registry = PreferenceMerge::registry(reopened,&schema,&incoming,|_,_|true).await.unwrap();
    assert!(registry.receive(&incoming).await.unwrap().errors.is_empty());
    assert_eq!(target_store.syncSnapshot().await.unwrap().data.values["counter"],json!(5));
}

/// Replaying a file intent after its append transaction committed never adds the batch twice.
#[tokio::test]
async fn interrupted_increment_publication_recovers_the_committed_batch_once() {
    let f = Fixture::new().await;
    let key = stringPreferencesKey("counter");
    f.store().try_edit_result(|values| values.incrementInteger(&key, 10)).await.unwrap();
    let before = f.store().syncSnapshot().await.unwrap();
    f.host.fail_on_write.store(f.host.writes.load(Ordering::SeqCst) + 2, Ordering::SeqCst);
    assert!(f.store().try_edit_result(|values| values.incrementInteger(&key, 5)).await.is_err());
    let intent: Value = serde_json::from_slice(&f.host.readBytes(&f.path).unwrap()).unwrap();
    assert_eq!(intent["__operit_transaction_commit"]["append_additions"], true);
    let after = f.store().syncSnapshot().await.unwrap();
    assert_eq!(after.data.values["counter"], json!(15));
    assert_eq!(after.generation, before.generation + 1);
    assert_eq!(after.data.additions.values().map(Vec::len).sum::<usize>(),
        before.data.additions.values().map(Vec::len).sum::<usize>() + 1);
    assert_eq!(f.store().syncSnapshot().await.unwrap(), after);
}

#[tokio::test]
async fn invalid_file_correction_leaves_the_current_file_and_checkpoint_untouched() {
    let f = Fixture::new().await;
    let original = f.store().syncSnapshot().await.unwrap();
    let bytes = f.host.readBytes(&f.path).unwrap();
    let result = operit_store::Transaction::preference::repair_file(&f.store(), &original.token().unwrap(), &original, Some("{}")).await;
    assert!(result.is_err());
    assert_eq!(f.host.readBytes(&f.path).unwrap(), bytes);
    assert_eq!(f.store().syncSnapshot().await.unwrap(), original);
}

#[tokio::test]
async fn a_missing_generic_preference_installs_the_source_format_and_exact_file() {
    use operit_store::Transaction::preference;
    let source = Fixture::new().await;
    let target = Fixture::new().await;
    let path = "runtime/plugin_data/space/com.operit.test/versioned.preferences.json";
    let store = PreferencesDataStore::newWithStorage(source.host.clone(), path).withSchema(1, |_, _| Ok(()));
    store.edit(|values| values.set(&stringPreferencesKey("record"), json!({"name":"authority"}))).await.unwrap();
    let snapshot = store.syncSnapshot().await.unwrap();
    let file = preference::file_snapshot(&store, &snapshot.token().unwrap()).await.unwrap();
    let mut schema = PreferenceMergeSchema::default();
    schema.stores.push(schema.owner(path).unwrap().unwrap());
    let registry = PreferenceMerge::registry(target.host.clone(), &schema, [], |_, _| true).await.unwrap();
    assert!(registry.repair_file(&snapshot.data.owner, "", &snapshot, Some(&file), None).await.unwrap());
    assert_eq!(target.host.readBytes(path).unwrap(), file.as_bytes());
    assert_eq!(registry.snapshot(&snapshot.data.owner).await.unwrap().data, snapshot.data);
    let reopened = Arc::new(NativeRuntimeStorageHost::new(target.root.join("runtime"), target.root.join("workspaces")));
    let schema = PreferenceMergeSchema::default();
    let registry = PreferenceMerge::registry(reopened, &schema, [], |_, _| true).await.unwrap();
    assert_eq!(registry.snapshot(&snapshot.data.owner).await.unwrap().data, snapshot.data);
}

#[tokio::test]
async fn aligning_the_baseline_of_an_unchanged_file_does_not_rewrite_it() {
    use operit_store::Transaction::preference;
    let f = Fixture::new().await;
    let store = f.store();
    let original = store.syncSnapshot().await.unwrap();
    let file = preference::file_snapshot(&store, &original.token().unwrap()).await.unwrap();
    let mut source = original.clone();
    source.covered.insert("other-history:1".into());
    let writes = f.host.writes.load(Ordering::SeqCst);
    assert!(preference::repair_file(&store, &original.token().unwrap(), &source, Some(&file)).await.unwrap());
    assert_eq!(f.host.writes.load(Ordering::SeqCst), writes);
    assert_eq!(f.host.readBytes(&f.path).unwrap(), file.as_bytes());
    assert_eq!(store.syncSnapshot().await.unwrap().data, source.data);
    assert!(store.syncSnapshot().await.unwrap().covered.contains("other-history:1"));
    assert!(!preference::repair_file(&store, &original.token().unwrap(), &source, Some(&file)).await.unwrap());
    assert_eq!(f.host.writes.load(Ordering::SeqCst), writes);
}

#[tokio::test]
async fn a_rejected_missing_file_copy_does_not_create_a_placeholder_checkpoint() {
    use operit_store::Transaction::preference;
    let f = Fixture::new().await;
    let path = "runtime/plugin_data/space/com.operit.test/invalid.preferences.json";
    let store = PreferencesDataStore::newWithStorage(f.host.clone(), path);
    let source = operit_store::Transaction::Snapshot { damage: None, node: "peer".into(), data: operit_store::Transaction::Data::empty(
        operit_store::Transaction::Owner { backend: operit_store::Transaction::Backend::DataStore, path: path.into(), format: 1, layout: 1 }
    ), covered: Default::default(), generation: 0 };
    assert!(preference::repair_file(&store, "", &source, Some("{} ")).await.is_err());
    assert!(!f.host.exists(path).unwrap());
    assert!(!f.journal().preferenceOwnerPaths().await.unwrap().contains(&path.to_owned()));
    let valid = "{\"__operit_preferences_schema_version\":1}";
    assert!(preference::repair_file(&store, "", &source, Some(valid)).await.unwrap());
    assert_eq!(f.host.readBytes(path).unwrap(), valid.as_bytes());
}
