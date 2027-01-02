//! Exercises actual Host-backed SQLite and record synchronization with isolated runtime roots.
use operit_host_api::{PluginStorage::StorageRequest, RuntimeStorageHost};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_store::{
    PluginStorage::{self, PluginStorageSession},
    RuntimeFileSyncStore::RuntimeFileSyncStore,
    SqliteStore::SqliteStore,
    SyncOperationStore::{SyncClock, SyncOperation, SyncOperationKnowledge, SyncOperationStore},
    SqliteRowGet,
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

struct Fixture {
    root: PathBuf,
    host: Arc<NativeRuntimeStorageHost>,
    session: PluginStorageSession,
    roots: Vec<String>,
    path: String,
    device: &'static str,
}
impl Fixture {
    /// Opens a real native Host with independent SQLite files and a stable plugin-owned path.
    fn new(device: &'static str) -> Self {
        Self::withScope(device, "space")
    }
    /// Opens an isolated database under the explicitly selected registered ownership scope.
    fn withScope(device: &'static str, scope: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("operit-plugin-storage-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let host = Arc::new(NativeRuntimeStorageHost::new(
            root.join("runtime"),
            root.join("workspaces"),
        ));
        let config = operit_store::ExtensionStore::ExtensionStore::dataPathForScope(
            "storage_test",
            scope,
        )
        .unwrap();
        let path = format!("{config}/records.sqlite");
        Self {
            root,
            host,
            session: PluginStorageSession::default(),
            roots: vec![config, operit_store::ExtensionStore::ExtensionStore::localDataPath("storage_test").unwrap()],
            path,
            device,
        }
    }
    /// Dispatches the exact wire request through authenticated retained handles.
    async fn call(&self, request: Value) -> Result<Value, String> {
        self.session
            .request(
                self.host.clone(),
                self.host.clone(),
                serde_json::from_value::<StorageRequest>(request).unwrap(),
                self.device,
            ).await
            .map_err(|e| e.to_string())
            .and_then(|response| serde_json::to_value(response).map_err(|error| error.to_string()))
    }
    /// Opens one storage kind and returns its private session-local handle.
    async fn open(&self, kind: &str) -> String {
        self.call(json!({"op":"open","path":self.path,"kind":kind})).await
            .unwrap()["handle"]
            .as_str()
            .unwrap()
            .to_string()
    }
    /// Reads one key and its exact durable version.
    async fn get(&self, handle: &str, key: &str) -> Value {
        self.call(json!({"op":"get","handle":handle,"collection":"keys","key":key})).await
            .unwrap()
    }
    /// Exports original record operations independently from file synchronization.
    async fn export(&self) -> Vec<SyncOperation> {
        PluginStorage::operationsSince(self.host.clone(), &SyncClock::empty(), &[], 1000).await.unwrap()
    }
    /// Replays all exported transactions onto another actual SQLite host.
    async fn replay(&self, operations: Vec<SyncOperation>) {
        PluginStorage::applyOperations(self.host.clone(), self.host.clone(), operations, &Default::default()).await.unwrap();
    }
    /// Applies the source's complete declaration and baseline through the production recovery path.
    async fn repair(&self, source: &Fixture, expected: &str, snapshot: &operit_store::Transaction::Snapshot) -> Result<bool, String> {
        let definition = PluginStorage::snapshotDefinition(source.host.clone(), &source.path).await.unwrap();
        if !self.host.exists(&self.path).unwrap() { PluginStorage::provisionSnapshotDatabase(self.host.clone(), self.host.clone(), &self.path, definition.clone()).await.unwrap(); }
        PluginStorage::repairSyncedSnapshot(self.host.clone(), expected, snapshot, self.device, &definition).await
    }
    /// Releases all database handles before removing only this test's unique temporary directory.
    fn dispose(mut self) {
        self.session = PluginStorageSession::default();
        assert_eq!(self.root.parent().unwrap(), std::env::temp_dir());
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}

/// Constructs an unconditional key mutation without confusing null with deletion.
fn put(key: &str, value: Value) -> Value {
    json!({"collection":"keys","key":key,"value":value,"deleted":false,"checkVersion":false,"expectedVersion":null})
}

/// Routes originals through the production lifecycle and the actual plugin SQL owner.
fn sql_registry(fixture: &Fixture, operations: &[SyncOperation]) -> operit_store::Transaction::kernel::Registry<'static> {
    use operit_store::Transaction::{kernel::{Participant, Registry, Source}, Snapshot};
    operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(
        operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new()));
    let mut registry = Registry {
        journal: SyncOperationStore::new(fixture.host.clone(), "runtime/sync"),
        domains: ["plugin_storage".to_owned()].into(),
        owners: Default::default(), sources: vec![], routes: Default::default(), retired: Default::default(),
        locate: Box::new(|operation|PluginStorage::syncDatasetPath(operation).map_err(|error|error.to_string())),
    };
    let host = fixture.host.clone();
    registry.sources.push(Source {
        receipt: Box::new(async move ||PluginStorage::receipt(host.clone()).await.map_err(|error|error.to_string())),
        export: Box::new(async |_: &operit_store::SyncOperationStore::SyncReceipt, _: &[String], _| Ok((vec![], vec![]))),
        inventory: Box::new(async |_: &operit_store::SyncOperationStore::SyncReceipt, _: &[String]| Ok((Default::default(), vec![]))),
    });
    let paths = operations.iter().map(|operation|PluginStorage::syncDatasetPath(operation).unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    for path in paths {
        let host = fixture.host.clone();
        registry.register(Participant {
            path, prepare: Box::new(async ||Ok(())), validate: None,
            apply: Box::new(async move |operations: &[SyncOperation], aliases: &BTreeMap<String, String>| {
                PluginStorage::applyOperations(host.clone(), host.clone(), operations.to_vec(), aliases).await?;
                Ok(Default::default())
            }),
            coverage: Box::new(async ||Err("SQL identity validation must run in its owner".into())),
            project: None, snapshot: None, manifest: None, definition: None, repair: None,
            content_summary: Snapshot::content_summary,
        }).unwrap();
    }
    registry
}

/// Writes the retired receive-state format before opening its one-time production importer.
fn legacy_pending(fixture: &Fixture, operations: &[SyncOperation]) {
    let pending = operations.iter().map(|operation|(operation.opId.clone(),operation)).collect::<std::collections::BTreeMap<_,_>>();
    fixture.host.writeBytesAtomically("runtime/sync/receive_state.json",
        &serde_json::to_vec(&json!({"format_version":2,"receipt":{"ranges":{}},"pending":pending})).unwrap()).unwrap();
}

/// Direct SQL reception commits exactly once without a shared original or shared identity seal.
#[tokio::test]
async fn sql_reception_uses_only_the_business_database_and_checks_redelivery() {
    let source = Fixture::new("direct-source");
    let handle = source.open("objects").await;
    source.call(json!({"op":"commit","handle":handle,"mutations":[put("a",json!(1))]})).await.unwrap();
    let operations = source.export().await;
    let target = Fixture::new("direct-target");
    let registry = sql_registry(&target,&operations);
    let report = registry.receive(&operations).await.unwrap();
    assert!(report.errors.is_empty() && report.pending.is_empty());
    assert_eq!(report.applied.len(),operations.len());
    // Simulate a lost response after the owner commit and reopen the lifecycle.
    drop(registry);
    let registry = sql_registry(&target,&operations);
    assert!(registry.receive(&operations).await.unwrap().errors.is_empty());
    let (receipt,errors) = registry.receipt().await.unwrap();
    assert!(errors.is_empty());
    for operation in &operations { assert!(receipt.containsSequence(&operation.originDeviceId,operation.sequence)); }
    let shared = SqliteStore::openWithHost(target.host.clone(),"runtime/sync/transactions.sqlite").unwrap();
    for table in ["originals","_operit_compacted"] {
        assert_eq!(shared.queryRows(&format!("SELECT COUNT(*) FROM {table}"),vec![]).await
            .unwrap()[0].get::<_,i64>(0).unwrap(),0);
    }
    let mut conflicting = operations[0].clone();
    conflicting.payload["tampered"] = json!(true);
    let report = registry.receive(&[conflicting]).await.unwrap();
    assert!(!report.errors.is_empty());
    assert_eq!(report.failed,vec![operations[0].opId.clone()]);
    assert!(registry.journal.pendingOperations().await.unwrap().is_empty());
    assert_eq!(target.get(&target.open("objects").await,"a").await["value"],json!(1));
    drop(shared);
    drop(registry);
    source.dispose();
    target.dispose();
}

/// A failing SQL owner runs once, preserves other commits and leaves no automatic replay work.
#[tokio::test]
async fn sql_failure_does_not_replay_or_block_independent_owners() {
    use operit_store::Transaction::kernel::ApplyError;
    use std::sync::atomic::{AtomicUsize,Ordering};
    for legacy in [false,true] {
        let mut source = Fixture::new("failed-source");
        let failed_path = source.path.clone();
        let handle = source.open("objects").await;
        source.call(json!({"op":"commit","handle":handle,"mutations":[put("failed",json!(1))]})).await.unwrap();
        source.path = format!("{}.healthy.sqlite",source.path);
        let handle = source.open("objects").await;
        source.call(json!({"op":"commit","handle":handle,"mutations":[put("healthy",json!(2))]})).await.unwrap();
        let operations = source.export().await;
        let target = Fixture::new("failed-target");
        if legacy { legacy_pending(&target,&operations); }
        let mut registry = sql_registry(&target,&operations);
        let attempts = Arc::new(AtomicUsize::new(0));
        let calls = attempts.clone();
        registry.owners.get_mut(&failed_path).unwrap().apply = Box::new(async move |_: &[SyncOperation], _: &BTreeMap<String, String>| {
            calls.fetch_add(1, Ordering::SeqCst);
            Err(ApplyError::Retry("injected owner failure".into()))
        });
        let report = registry.receive(&operations).await.unwrap();
        assert!(!report.errors.is_empty() && !report.failed.is_empty());
        assert!(report.applied.iter().all(|operation|PluginStorage::syncDatasetPath(operation).unwrap()!=failed_path));
        assert!(!report.applied.is_empty());
        assert_eq!(attempts.load(Ordering::SeqCst),1);
        assert!(registry.journal.pendingOperations().await.unwrap().is_empty());
        assert!(registry.apply_pending().await.unwrap().applied.is_empty());
        assert_eq!(attempts.load(Ordering::SeqCst),1);
        assert_eq!(registry.journal.skippedOperations().await.unwrap().is_empty(),!legacy);
        let handle = target.call(json!({"op":"open","path":source.path,"kind":"objects"})).await.unwrap()["handle"].as_str().unwrap().to_owned();
        assert_eq!(target.get(&handle,"healthy").await["value"],json!(2));
        drop(registry);
        source.dispose();
        target.dispose();
    }
}

/// Legacy pending SQL is consumed once and retired after the business database commits.
#[tokio::test]
async fn legacy_pending_sql_commits_through_the_direct_owner() {
    let source = Fixture::new("legacy-source");
    let handle = source.open("objects").await;
    source.call(json!({"op":"commit","handle":handle,"mutations":[put("legacy",json!(3))]})).await.unwrap();
    let operations = source.export().await;
    let target = Fixture::new("legacy-target");
    legacy_pending(&target,&operations);
    let registry = sql_registry(&target,&operations);
    assert!(!registry.journal.pendingOperations().await.unwrap().is_empty());
    assert!(registry.apply_pending().await.unwrap().errors.is_empty());
    assert!(registry.journal.pendingOperations().await.unwrap().is_empty());
    assert!(registry.apply_pending().await.unwrap().applied.is_empty());
    assert_eq!(target.get(&target.open("objects").await,"legacy").await["value"],json!(3));
    drop(registry);
    source.dispose();
    target.dispose();
}

/// Derives record replication from directory ownership for every storage kind while preserving local changes.
#[tokio::test]
async fn storage_ownership_selects_replication_without_open_options() {
    for scope in ["space", "device"] {
        for kind in ["sqlite", "objects"] {
            let f = Fixture::withScope("first", scope);
            let handle = f.open(kind).await;
            if kind == "sqlite" {
                f.call(json!({"op":"define_table","handle":handle,"table":table()})).await.unwrap();
                f.call(json!({"op":"execute","handle":handle,"statement":{
                    "sql":"INSERT INTO records VALUES(?,?,?)",
                    "params":[{"kind":"text","value":"one"},{"kind":"integer","value":"1"},{"kind":"null"}]
                }})).await.unwrap();
            } else {
                f.call(json!({"op":"commit","handle":handle,"mutations":[put("one",json!(1))]})).await.unwrap();
            }
            let operations = f.export().await;
            if scope == "space" {
                assert!(!operations.is_empty());
                assert!(operations.iter().all(|operation| operation.domain == PluginStorage::PLUGIN_STORAGE_SYNC_DOMAIN));
            } else {
                assert!(operations.is_empty());
            }
            f.call(json!({"op":"close","handle":handle})).await.unwrap();
            let reopened = f.open(kind).await;
            if kind == "sqlite" {
                let rows=f.call(json!({"op":"query","handle":reopened,"statement":{"sql":"SELECT id FROM records","params":[]}})).await.unwrap();
                assert_eq!(rows.as_array().unwrap().len(), 1);
            } else {
                assert_eq!(f.get(&reopened,"one").await["value"],1);
            }
            f.dispose();
        }
    }
}

/// Keeps a Space plugin's independent local database and ordinary local files outside every synchronization domain.
#[tokio::test]
async fn plugins_share_local_databases_by_path_without_replication() {
    let mut f = Fixture::new("first");
    let local = operit_store::ExtensionStore::ExtensionStore::localDataPath("storage_test").unwrap();
    f.path = format!("{local}/cache.sqlite");
    let handle = f.open("objects").await;
    f.call(json!({"op":"commit","handle":handle,"mutations":[put("cached",json!(1))]})).await.unwrap();
    assert_eq!(f.get(&handle, "cached").await["value"], 1);
    assert!(f.export().await.is_empty());
    RuntimeFileSyncStore::new(f.host.clone(), "runtime/sync")
        .trackChanges(&f.roots, || f.host.writeBytes(&format!("{local}/cache.txt"), b"local").map_err(|error| error.to_string()))
        .await.unwrap();
    assert!(SyncOperationStore::new(f.host.clone(), "runtime/sync").operationsSince(&SyncClock::empty(), &[], 100).await.unwrap().is_empty());
    let other = operit_store::ExtensionStore::ExtensionStore::localDataPath("another_plugin").unwrap();
    let otherOpened = f.call(json!({"op":"open","path":format!("{other}/cache.sqlite"),"kind":"objects"})).await.unwrap();
    assert!(otherOpened["handle"].is_string());
    let otherSession = PluginStorageSession::default();
    let reopened = otherSession.request(f.host.clone(), f.host.clone(), serde_json::from_value(json!({"op":"open","path":f.path,"kind":"objects"})).unwrap(), "second-script").await.unwrap();
    let operit_host_api::PluginStorage::StorageResponse::Open(reopened) = reopened else { panic!("Expected storage open result") };
    let otherHandle = &reopened.handle;
    let stored = otherSession.request(f.host.clone(), f.host.clone(), serde_json::from_value(json!({"op":"get","handle":otherHandle,"collection":"keys","key":"cached"})).unwrap(), "second-script").await.unwrap();
    let operit_host_api::PluginStorage::StorageResponse::Get(Some(stored)) = stored else { panic!("Expected stored value") };
    assert_eq!(stored.value, 1);
    otherSession.request(f.host.clone(), f.host.clone(), serde_json::from_value(json!({"op":"commit","handle":otherHandle,"mutations":[put("cached",json!(2))]})).unwrap(), "second-script").await.unwrap();
    assert_eq!(f.get(&handle, "cached").await["value"], 2);
    drop(otherSession);
    f.dispose();
}

/// Rejects a removed synchronization option instead of accepting a caller-selected storage policy.
#[test]
fn open_wire_contract_rejects_sync_parameter() {
    for sync in [true, false] {
        assert!(serde_json::from_value::<StorageRequest>(json!({
            "op":"open", "path":"runtime/plugin_data/space/storage_test/records.sqlite",
            "kind":"objects", "sync":sync
        })).is_err());
    }
}

/// Keeps null, missing keys, durable reopen and immutable storage policies distinct.
#[tokio::test]
async fn objects_preserve_null_and_reopen_without_changing_identity() {
    let f = Fixture::withScope("first", "device");
    let handle = f.open("objects").await;
    f.call(json!({"op":"commit","handle":handle,"mutations":[put("nullable",Value::Null)]})).await
        .unwrap();
    assert_eq!(f.get(&handle, "nullable").await["value"], Value::Null);
    assert!(f.get(&handle, "nullable").await["version"].is_string());
    assert_eq!(f.get(&handle, "absent").await, Value::Null);
    f.call(json!({"op":"close","handle":handle})).await.unwrap();
    assert!(
        f.call(json!({"op":"get","handle":handle,"collection":"keys","key":"nullable"})).await
            .is_err()
    );
    let reopened = f.open("objects").await;
    assert!(f.get(&reopened, "nullable").await["version"].is_string());
    assert!(
        f.call(json!({"op":"open","path":f.path,"kind":"sqlite"})).await
            .is_err()
    );
    assert!(
        f.call(
            json!({"op":"open","path":"runtime/outside.sqlite","kind":"objects"})
        ).await
        .is_err()
    );
    assert!(f.call(json!({"op":"open","path":format!("{}/../escape.sqlite",f.roots[0]),"kind":"objects"})).await.is_err());
    f.dispose();
}

/// Rolls back earlier writes and the change journal when a later key version conflicts.
#[tokio::test]
async fn compare_and_set_batches_are_atomic() {
    let f = Fixture::withScope("first", "device");
    let handle = f.open("objects").await;
    f.call(
        json!({"op":"commit","handle":handle,"mutations":[put("a",json!(1)),put("b",json!(2))]}),
    ).await
    .unwrap();
    let mut stale = put("b", json!(3));
    stale["checkVersion"] = json!(true);
    stale["expectedVersion"] = json!("stale");
    assert!(
        f.call(json!({"op":"commit","handle":handle,"mutations":[put("a",json!(9)),stale]})).await
            .unwrap_err()
            .starts_with("Storage version conflict:")
    );
    assert_eq!(f.get(&handle, "a").await["value"], 1);
    assert_eq!(f.get(&handle, "b").await["value"], 2);
    assert!(f.export().await.is_empty());
    let mut create = put("a", json!(3));
    create["checkVersion"] = json!(true);
    assert!(
        f.call(json!({"op":"commit","handle":handle,"mutations":[create]})).await
            .is_err()
    );
    let mut remove = put("a", Value::Null);
    remove["deleted"] = json!(true);
    remove["checkVersion"] = json!(true);
    remove["expectedVersion"] = f.get(&handle, "a").await["version"].clone();
    f.call(json!({"op":"commit","handle":handle,"mutations":[remove]})).await
        .unwrap();
    assert_eq!(f.get(&handle, "a").await, Value::Null);
    f.dispose();
}

/// Declares a portable record schema for integer and binary fidelity checks.
fn table() -> Value {
    json!({"name":"records","primaryKey":"id","columns":[{"name":"id","affinity":"text","nullable":false},{"name":"count","affinity":"integer","nullable":false},{"name":"bytes","affinity":"blob","nullable":true}]})
}

/// Verifies actual SQL rollback and a single dirty-row delta across a larger unchanged table.
#[tokio::test]
async fn sqlite_tracks_only_changed_rows_and_preserves_int64_and_blobs() {
    let f = Fixture::new("first");
    let handle = f.open("sqlite").await;
    f.call(json!({"op":"define_table","handle":handle,"table":table()})).await
        .unwrap();
    let batch=(0..256).map(|i|json!({"sql":"INSERT INTO records VALUES(?1,?2,?3)","params":[{"kind":"text","value":format!("row{i}")},{"kind":"integer","value":"9223372036854775807"},{"kind":"blob","value":[0,255,128]}]})).collect::<Vec<_>>();
    f.call(json!({"op":"transaction","handle":handle,"statements":batch})).await
        .unwrap();
    let before = f.export().await;
    assert_eq!(before.len(), 2);
    assert_eq!(before[1].payload["changes"].as_array().unwrap().len(), 256);
    f.call(json!({"op":"execute","handle":handle,"statement":{"sql":"UPDATE records SET count=7 WHERE id='row42'","params":[]}})).await.unwrap();
    let operations = f.export().await;
    assert_eq!(operations.len(), 3);
    assert_eq!(
        operations[2].payload["changes"].as_array().unwrap().len(),
        1
    );
    let rows=f.call(json!({"op":"query","handle":handle,"statement":{"sql":"SELECT count,bytes FROM records WHERE id='row0'","params":[]}})).await.unwrap();
    assert_eq!(
        rows[0]["values"],
        json!([{"kind":"integer","value":"9223372036854775807"},{"kind":"blob","value":[0,255,128]}])
    );
    assert!(f.call(json!({"op":"transaction","handle":handle,"statements":[{"sql":"UPDATE records SET count=8 WHERE id='row42'","params":[]},{"sql":"INSERT INTO records VALUES('row42',1,NULL)","params":[]}]})).await.is_err());
    assert!(f.call(json!({"op":"execute","handle":handle,"statement":{"sql":"UPDATE records SET count='wrong' WHERE id='row42'","params":[]}})).await.is_err());
    let rows=f.call(json!({"op":"query","handle":handle,"statement":{"sql":"SELECT count FROM records WHERE id='row42'","params":[]}})).await.unwrap();
    assert_eq!(rows[0]["values"][0]["value"], "7");
    assert_eq!(f.export().await.len(), 3);
    f.dispose();
}

/// Repeated outer UPSERTs must keep dirty tracking atomic, including persisted legacy triggers.
#[tokio::test]
async fn sqlite_repeated_upserts_sync_after_legacy_trigger_upgrade() {
    for legacy in [false, true] {
        let f = Fixture::new("first");
        let peer = Fixture::new("second");
        let handle = f.open("sqlite").await;
        f.call(json!({"op":"define_table","handle":handle,"table":table()})).await.unwrap();
        f.call(json!({"op":"close","handle":handle})).await.unwrap();
        if legacy {
            let store = SqliteStore::openWithHost(f.host.clone(), &f.path).unwrap();
            store.executeBatch("DROP TRIGGER _operit_track_records_update;
                CREATE TRIGGER _operit_track_records_update AFTER UPDATE ON records BEGIN
                INSERT OR REPLACE INTO _operit_dirty VALUES('records',OLD.id,1);
                INSERT OR REPLACE INTO _operit_dirty VALUES('records',NEW.id,0); END;").await.unwrap();
        }
        let handle = f.open("sqlite").await;
        let statements = (1..=3).map(|value| json!({
            "sql":format!("INSERT INTO records VALUES('one',{value},NULL) ON CONFLICT(id) DO UPDATE SET count=excluded.count"),
            "params":[]
        })).collect::<Vec<_>>();
        f.call(json!({"op":"transaction","handle":handle,"statements":statements})).await.unwrap();
        let operations = f.export().await;
        assert_eq!(operations.last().unwrap().payload["changes"].as_array().unwrap().len(), 1);
        peer.replay(operations.clone()).await;
        peer.replay(operations.clone()).await;
        let remote = peer.open("sqlite").await;
        let rows = peer.call(json!({"op":"query","handle":remote,"statement":{
            "sql":"SELECT id,count FROM records","params":[]
        }})).await.unwrap();
        assert_eq!(rows.as_array().unwrap().len(), 1);
        assert_eq!(rows[0]["values"][1]["value"], "3");
        f.dispose();
        peer.dispose();
    }
}

/// Rejects stale SQL mutations without publishing earlier writes or synchronization changes.
#[tokio::test]
async fn sql_affected_row_guards_rollback_the_batch_and_journal() {
    let f = Fixture::new("first");
    let handle = f.open("sqlite").await;
    f.call(json!({"op":"define_table","handle":handle,"table":table()})).await.unwrap();
    f.call(json!({"op":"execute","handle":handle,"statement":{"sql":"INSERT INTO records VALUES('one',1,NULL)","params":[],"expectedAffectedRows":1}})).await.unwrap();
    let before = f.export().await;
    let error = f.call(json!({"op":"transaction","handle":handle,"statements":[
        {"sql":"UPDATE records SET count=2 WHERE id='one'","params":[],"expectedAffectedRows":1},
        {"sql":"DELETE FROM records WHERE id='absent'","params":[],"expectedAffectedRows":1}
    ]})).await.unwrap_err();
    assert!(error.contains("affected-row precondition"), "{error}");
    let rows = f.call(json!({"op":"query","handle":handle,"statement":{"sql":"SELECT count FROM records WHERE id='one'","params":[]}})).await.unwrap();
    assert_eq!(rows[0]["values"][0]["value"], "1");
    assert_eq!(f.export().await.len(), before.len());
    let error = f.call(json!({"op":"query","handle":handle,"statement":{"sql":"SELECT count FROM records","params":[],"expectedAffectedRows":1}})).await.unwrap_err();
    assert!(error.contains("require a mutation"), "{error}");
    f.dispose();
}

/// Rejects real quoted identifiers and introspection functions through parsed AST names.
#[tokio::test]
async fn sql_cannot_reach_private_tables_or_external_functions() {
    let f = Fixture::withScope("first", "device");
    let handle = f.open("sqlite").await;
    for sql in [
        "SELECT * FROM _operit_log",
        "SELECT * FROM '_operit_log'",
        "SELECT * FROM main.\"_operit_log\"",
        "SELECT * FROM [_OPERIT_log]",
        "SELECT * FROM `_operit_log`",
        "SELECT * FROM pragma_table_info('records')",
        "SELECT readfile('secret')",
        "SELECT * FROM sqlite_master",
        "SELECT 1 IS NOT CASE WHEN 1 THEN readfile('secret') ELSE NULL END",
        "SELECT 1 IS CASE WHEN 1 THEN (SELECT sequence FROM '_operit_log') END",
        "WITH hidden AS (SELECT * FROM main.[_operit_log]) SELECT * FROM hidden",
        "SELECT count(*) FILTER (WHERE eval('secret') IS NOT NULL) OVER ()",
        "SELECT 1 IN pragma_table_info('records')",
        "SELECT 1 ORDER BY writefile('secret','data')",
        "SELECT \"load_extension\"('secret')",
    ] {
        let error = f.call(json!({"op":"query","handle":handle,"statement":{"sql":sql,"params":[]}})).await
            .unwrap_err();
        assert!(error.contains("protected storage capability"), "{sql}: {error}");
    }
    let rows=f.call(json!({"op":"query","handle":handle,"statement":{"sql":"SELECT '_operit_log' AS literal","params":[]}})).await.unwrap();
    assert_eq!(rows[0]["values"][0]["value"], "_operit_log");
    f.dispose();
}

/// Keeps statement count, read/write separation and privileged commands enforced by the new AST.
#[tokio::test]
async fn sql_parser_preserves_storage_statement_restrictions() {
    let f = Fixture::withScope("first", "device");
    let handle = f.open("sqlite").await;
    for sql in [
        "",
        ";",
        "SELECT 1; SELECT 2",
        "SELECT 1; SELECT CASE WHEN",
        "SELECT 1 IS NOT CASE WHEN 1 THEN",
        "PRAGMA journal_mode",
        "ATTACH DATABASE 'other' AS other",
        "EXPLAIN SELECT 1",
        "EXPLAIN QUERY PLAN SELECT 1",
        "CREATE TABLE forbidden(id TEXT)",
        "DELETE FROM _operit_log",
    ] {
        assert!(f.call(json!({"op":"query","handle":handle,"statement":{"sql":sql,"params":[]}})).await.is_err(), "{sql}");
    }
    assert!(f.call(json!({"op":"execute","handle":handle,"statement":{"sql":"SELECT 1","params":[]}})).await.is_err());
    f.dispose();
}

/// Executes SQLite binary IS operators with parameters, NULLs and CASE through object-query validation.
#[tokio::test]
async fn memory_embedding_validation_accepts_sqlite_is_not_case() {
    let f = Fixture::new("first");
    let handle = f.open("objects").await;
    f.call(json!({"op":"commit","handle":handle,"mutations":[
        put("source", json!({"record":{"content":"source"},"embedding":{"text":"source","space":"model","vector":[1,0]}})),
        put("document", json!({"record":{"title":"document","content":"body","isDocumentNode":true},"embedding":{"text":"document","space":"model","vector":[0,1]}})),
        put("stale", json!({"record":{"content":"new"},"embedding":{"text":"old","space":"model","vector":[1,0]}})),
        put("missing", json!({"record":{"content":"missing"}}))
    ]})).await.unwrap();
    let sql = r#"WITH units AS MATERIALIZED (
        SELECT value FROM plugin_objects WHERE collection=?1
    ) SELECT count(*) AS invalid FROM units WHERE
        json_extract(value,'$.embedding.text') IS NOT CASE
            WHEN json_extract(value,'$.record.isDocumentNode')=1
            THEN json_extract(value,'$.record.title') ELSE json_extract(value,'$.record.content') END
        OR json_extract(value,'$.embedding.space') IS NOT ?2
        OR json_array_length(value,'$.embedding.vector') IS NOT json_array_length(?3)"#;
    let rows = f.call(json!({"op":"query","handle":handle,"statement":{"sql":sql,"params":[
        {"kind":"text","value":"keys"},{"kind":"text","value":"model"},{"kind":"text","value":"[1,0]"}
    ]}})).await.unwrap();
    assert_eq!(rows[0]["values"][0]["value"], "2");
    let rows = f.call(json!({"op":"query","handle":handle,"statement":{
        "sql":"SELECT ?1 IS ?2, ?1 IS NOT ?2, NULL IS NULL, NULL IS NOT NULL, 2 IS TRUE, 2 IS (TRUE), 2 IS +TRUE, 1 IS DISTINCT FROM 2, 1 IS NOT DISTINCT FROM 1",
        "params":[{"kind":"null"},{"kind":"null"}]
    }})).await.unwrap();
    let actual: Vec<_> = rows[0]["values"].as_array().unwrap().iter().map(|value| value["value"].as_str().unwrap()).collect();
    assert_eq!(actual, ["1", "0", "1", "0", "1", "1", "0", "1", "1"]);
    f.dispose();
}

/// Preserves the different schema permissions of synchronized and device-local SQL databases.
#[tokio::test]
async fn sql_parser_preserves_schema_permissions() {
    for scope in ["space", "device"] {
        let f = Fixture::withScope("first", scope);
        let handle = f.open("sqlite").await;
        f.call(json!({"op":"define_table","handle":handle,"table":table()})).await.unwrap();
        f.call(json!({"op":"execute","handle":handle,"statement":{
            "sql":"CREATE INDEX counts ON records(count)","params":[]
        }})).await.unwrap();
        for sql in [
            "CREATE TABLE extra(id TEXT)",
            "CREATE UNIQUE INDEX identities ON records(id)",
        ] {
            let result = f.call(json!({"op":"execute","handle":handle,"statement":{"sql":sql,"params":[]}})).await;
            assert_eq!(result.is_ok(), scope == "device", "{scope}: {sql}: {result:?}");
        }
        f.dispose();
    }
}

/// Rejects adopting an unrelated database and leaves its original schema intact.
#[tokio::test]
async fn existing_unowned_databases_are_not_modified() {
    let f = Fixture::withScope("first", "device");
    let store = SqliteStore::openWithHost(f.host.clone(), &f.path).unwrap();
    store
        .execute("CREATE TABLE unrelated(value TEXT)", vec![]).await
        .unwrap();
    assert!(
        f.call(json!({"op":"open","path":f.path,"kind":"sqlite"})).await
            .is_err()
    );
    assert!(!store.tableExists("_operit_manifest").await.unwrap());
    assert!(store.tableExists("unrelated").await.unwrap());
    drop(store);
    f.dispose();
}

/// Replays nulls and tombstones idempotently while forwarding the original transaction identities.
#[tokio::test]
async fn key_sync_resolves_conflicts_and_forwards_original_transactions() {
    let a = Fixture::new("a");
    let b = Fixture::new("b");
    let ah = a.open("objects").await;
    a.call(json!({"op":"commit","handle":ah,"mutations":[put("key",Value::Null)]})).await
        .unwrap();
    let first = a.export().await;
    b.replay(first.clone()).await;
    b.replay(first.clone()).await;
    let bh = b.open("objects").await;
    assert!(b.get(&bh, "key").await["version"].is_string());
    assert_eq!(b.export().await.len(), 1);
    assert_eq!(b.export().await[0].opId, first[0].opId);
    let mut remove = put("key", Value::Null);
    remove["deleted"] = json!(true);
    a.call(json!({"op":"commit","handle":ah,"mutations":[remove]})).await
        .unwrap();
    b.replay(a.export().await).await;
    assert_eq!(b.get(&bh, "key").await, Value::Null);
    b.call(json!({"op":"commit","handle":bh,"mutations":[put("key",json!({"latest":true}))]})).await
        .unwrap();
    a.replay(b.export().await).await;
    assert_eq!(a.get(&ah, "key").await["value"], json!({"latest":true}));
    assert_eq!(a.export().await.len(), 1);
    let mut conflict = first[0].clone();
    conflict.payload["changes"][0]["value"] = json!("forged");
    assert!(
        PluginStorage::applyOperation(
            b.host.clone(),
            b.host.clone(),
            conflict,
            &Default::default(),
        ).await
        .is_err()
    );
    assert_eq!(b.get(&bh, "key").await["value"], json!({"latest":true}));
    a.dispose();
    b.dispose();
}

/// Rolls back a new original when a later immutable identity conflicts in the same batch.
#[tokio::test]
async fn received_batch_rolls_back_earlier_originals_when_a_later_identity_conflicts() {
    let a = Fixture::new("batch-source");
    let b = Fixture::new("batch-target");
    let handle = a.open("objects").await;
    a.call(json!({"op":"commit","handle":handle,"mutations":[put("existing",json!(1))]})).await.unwrap();
    let existing = a.export().await[0].clone();
    b.replay(vec![existing.clone()]).await;
    a.call(json!({"op":"commit","handle":handle,"mutations":[put("new",json!(2))]})).await.unwrap();
    let next = a.export().await.into_iter().find(|operation| operation.opId != existing.opId).unwrap();
    let mut conflict = existing.clone();
    conflict.payload["changes"][0]["value"] = json!("conflicting");
    assert!(PluginStorage::applyOperations(b.host.clone(), b.host.clone(),
        vec![next.clone(), conflict], &Default::default()).await.is_err());
    let target = b.open("objects").await;
    assert_eq!(b.get(&target, "new").await, Value::Null);
    assert_eq!(b.get(&target, "existing").await["value"], json!(1));
    assert!(b.export().await.iter().all(|operation| operation.opId != next.opId));
    b.replay(vec![next]).await;
    assert_eq!(b.get(&target, "new").await["value"], json!(2));
    a.dispose();
    b.dispose();
}

/// Replays declared SQL rows and rolls back a malformed multi-row incoming transaction.
#[tokio::test]
async fn sqlite_sync_is_atomic_and_validates_declared_rows() {
    let a = Fixture::new("a");
    let b = Fixture::new("b");
    let ah = a.open("sqlite").await;
    a.call(json!({"op":"define_table","handle":ah,"table":table()})).await
        .unwrap();
    a.call(json!({"op":"execute","handle":ah,"statement":{"sql":"INSERT INTO records VALUES('one',9,X'00ff')","params":[]}})).await.unwrap();
    let operations = a.export().await;
    b.replay(operations.clone()).await;
    let bh = b.open("sqlite").await;
    let mut invalid = operations[1].clone();
    invalid.sequence += 100;
    invalid.opId = format!("{}:{}", invalid.originDeviceId, invalid.sequence);
    invalid.entityId = invalid.opId.clone();
    invalid.createdAt += 100;
    invalid.payload["changes"][0]["value"][1] = json!({"kind":"integer","value":"10"});
    let mut second = invalid.payload["changes"][0].clone();
    second["key"] = json!("two");
    second["value"][0] = json!({"kind":"text","value":"two"});
    second["value"][1] = json!({"kind":"text","value":"bad"});
    invalid.payload["changes"]
        .as_array_mut()
        .unwrap()
        .push(second);
    assert!(
        PluginStorage::applyOperation(
            b.host.clone(),
            b.host.clone(),
            invalid,
            &Default::default(),
        ).await
        .is_err()
    );
    let rows=b.call(json!({"op":"query","handle":bh,"statement":{"sql":"SELECT count,bytes FROM records","params":[]}})).await.unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 1);
    assert_eq!(rows[0]["values"][0]["value"], "9");
    assert_eq!(b.export().await.len(), 2);
    a.dispose();
    b.dispose();
}

/// Copied metadata cannot claim storage ownership or make ordinary files unreadable.
#[test]
fn copied_markers_do_not_register_files_outside_the_live_storage_namespace() {
    let f = Fixture::new("first");
    for root in [
        "workspaces/project",
        "runtime/data/chat_outputs/chat",
        "runtime/data/chat_attachments/chat",
        "runtime/plugin_data/space-copy/demo",
        "runtime/plugin_data/device-copy/demo",
    ] {
        let database = format!("{root}/identities/old/runtime/plugin_data/space/demo/records.sqlite");
        let marker = format!("{database}.operit-storage.json");
        for stored_path in ["runtime/plugin_data/space/demo/records.sqlite", &database] {
            let metadata = serde_json::to_vec(&json!({
                "path": stored_path, "owner": "demo", "kind": "sqlite", "sync": true,
            })).unwrap();
            f.host.writeBytes(&marker, &metadata).unwrap();
            for suffix in ["", ".operit-storage.json", "-wal", "-shm", "-journal"] {
                let path = format!("{database}{suffix}");
                assert!(!PluginStorage::ownsFile(f.host.clone(), &path).unwrap(), "{path}");
            }
            assert_eq!(f.host.readBytes(&marker).unwrap(), metadata);
        }
        f.host.writeBytes(&marker, b"invalid copied metadata").unwrap();
        assert!(!PluginStorage::ownsFile(f.host.clone(), &database).unwrap());
        assert!(!PluginStorage::ownsFile(f.host.clone(), &marker).unwrap());
        assert_eq!(f.host.readBytes(&marker).unwrap(), b"invalid copied metadata");
    }
    f.dispose();
}

/// A malformed live registration still fails closed with actionable paths.
#[tokio::test]
async fn active_marker_mismatch_remains_an_error_with_the_storage_paths() {
    let f = Fixture::new("first");
    f.open("objects").await;
    let marker = format!("{}.operit-storage.json", f.path);
    let old_path = "runtime/plugin_data/space/other/old.sqlite";
    let mut metadata: serde_json::Value = serde_json::from_slice(&f.host.readBytes(&marker).unwrap()).unwrap();
    metadata["path"] = json!(old_path);
    f.host.writeBytes(&marker, &serde_json::to_vec(&metadata).unwrap()).unwrap();
    let error = PluginStorage::ownsFile(f.host.clone(), &f.path).unwrap_err().to_string();
    assert!(error.contains("Storage marker identity mismatch"));
    for path in [&marker, &f.path, old_path] { assert!(error.contains(path), "{error}"); }
    f.dispose();
}

/// Ensures database bytes and sidecars never enter automatic whole-file change capture.
#[tokio::test]
async fn file_sync_excludes_database_and_sidecars_but_keeps_ordinary_files() {
    let f = Fixture::new("first");
    let handle = f.open("objects").await;
    let files = RuntimeFileSyncStore::new(f.host.clone(), "runtime/sync");
    assert!(files.writeBytes(&f.path, b"corrupt").await.is_err());
    for suffix in ["", ".operit-storage.json", "-wal", "-shm", "-journal"] {
        assert!(PluginStorage::ownsFile(f.host.clone(), &format!("{}{suffix}", f.path)).unwrap());
    }
    f.call(json!({"op":"commit","handle":handle,"mutations":[put("k",json!("v"))]})).await.unwrap();
    files
        .trackChanges(&f.roots, || {
            // Detect a change to the owned database and an ordinary file in the same scan.
            let modified = f.host.modifiedAt(&f.path).map_err(|e| e.to_string())?;
            f.host.setModifiedAt(&f.path, modified + 1000).map_err(|e| e.to_string())?;
            f.host
                .writeBytes(&format!("{}/notes.txt", f.roots[0]), b"note")
                .map_err(|e| e.to_string())?;
            Ok(())
        })
        .await.unwrap();
    let operations = SyncOperationStore::new(f.host.clone(), "runtime/sync")
        .operationsSince(&SyncClock::empty(), &[], 100).await
        .unwrap();
    assert_eq!(operations.len(), 1);
    assert!(operations[0].entityId.ends_with("/notes.txt"));
    f.call(json!({"op":"close","handle":handle})).await.unwrap();
    PluginStorage::unregisterDatabase(f.host.clone(), &f.path).await.unwrap();
    assert!(f.export().await.is_empty());
    drop(files);
    f.dispose();
}

/// Uses a new durable origin epoch after deliberate database removal and recreation.
#[tokio::test]
async fn recreated_database_does_not_reuse_old_sync_operation_ids() {
    let f = Fixture::new("first");
    let index = PluginStorage::SyncIndex::subscribe(&(f.host.clone() as Arc<dyn operit_host_api::RuntimeSqliteHost>));
    let handle = f.open("objects").await;
    // The first receipt migrates the coverage index before the idle baseline is captured.
    assert!(PluginStorage::receipt(f.host.clone()).await.unwrap().1.is_empty());
    let probe = || PluginStorage::SyncIndex::probe(f.host.clone());
    let empty = probe().await.unwrap();
    f.call(json!({"op":"commit","handle":handle,"mutations":[put("key",json!(1))]})).await
        .unwrap();
    let written = probe().await.unwrap();
    assert_ne!(empty, written);
    let before = PluginStorage::receipt(f.host.clone()).await.unwrap().0;
    assert_eq!(written, probe().await.unwrap());
    let previous = f.export().await[0].opId.clone();
    f.call(json!({"op":"close","handle":handle})).await.unwrap();
    PluginStorage::unregisterDatabase(f.host.clone(), &f.path).await.unwrap();
    f.host.delete(&f.path, false).unwrap();
    f.host
        .delete(&format!("{}.operit-storage.json", f.path), false)
        .unwrap();
    let handle = f.open("objects").await;
    f.call(json!({"op":"commit","handle":handle,"mutations":[put("key",json!(2))]})).await
        .unwrap();
    assert_ne!(written, probe().await.unwrap());
    assert_ne!(PluginStorage::receipt(f.host.clone()).await.unwrap().0, before);
    assert_ne!(f.export().await[0].opId, previous);
    assert_eq!(f.export().await[0].sequence, 1);
    drop(index);
    f.dispose();
}

/// Makes changed-row operations self-contained when origins interleave before initial schema messages.
#[tokio::test]
async fn row_transactions_carry_only_their_required_schema() {
    let a = Fixture::new("a");
    let b = Fixture::new("b");
    let ah = a.open("sqlite").await;
    a.call(json!({"op":"define_table","handle":ah,"table":table()})).await
        .unwrap();
    a.call(json!({"op":"execute","handle":ah,"statement":{"sql":"INSERT INTO records VALUES('one',1,NULL)","params":[]}})).await.unwrap();
    let operations = a.export().await;
    assert_eq!(operations[1].payload["tables"].as_array().unwrap().len(), 1);
    b.replay(operations[1..].to_vec()).await;
    let bh = b.open("sqlite").await;
    let rows=b.call(json!({"op":"query","handle":bh,"statement":{"sql":"SELECT id FROM records","params":[]}})).await.unwrap();
    assert_eq!(rows[0]["values"][0]["value"], "one");
    b.replay(operations[..1].to_vec()).await;
    assert_eq!(b.export().await.len(), 2);
    a.dispose();
    b.dispose();
}

/// Keeps local and shared databases fixed while moving only installation files in both directions.
#[tokio::test]
async fn plugin_scope_moves_preserve_data_scopes_and_database_handles() {
    let f = Fixture::new("first");
    let extensions = operit_store::ExtensionStore::ExtensionStore::new(f.host.clone());
    let settings = json!({"members":["storage_test"],"enabledNames":["storage_test"],"disabledNames":[],"subpackageStates":{},"order":0,"builtin":false,"installationId":"0123456789abcdef0123456789abcdef"});
    extensions.registerDevice("package", "storage_test", "", settings).await.unwrap();
    let config = operit_store::ExtensionStore::ExtensionStore::configPathForScope("storage_test", "device").unwrap();
    f.host.writeBytes(&format!("{config}/settings.txt"), b"configuration").unwrap();
    let local = operit_store::ExtensionStore::ExtensionStore::localDataPath("storage_test").unwrap();
    let localPath = format!("{local}/cache.sqlite");
    let localHandle = f.call(json!({"op":"open","path":localPath,"kind":"objects"})).await.unwrap()["handle"].as_str().unwrap().to_string();
    f.call(json!({"op":"commit","handle":localHandle,"mutations":[put("cache",json!(7))]})).await.unwrap();
    let sharedHandle = f.open("objects").await;
    f.call(json!({"op":"commit","handle":sharedHandle,"mutations":[put("memory",json!(9))]})).await.unwrap();
    let before = f.export().await;
    assert_eq!(before.len(), 1);
    for scope in ["space", "device", "space"] {
        extensions.moveScope("package", "storage_test", scope, f.host.clone()).await.unwrap();
        assert_eq!(extensions.record("package", "storage_test").await.unwrap().scope, scope);
        assert!(f.host.exists(&localPath).unwrap());
        assert!(f.host.exists(&f.path).unwrap());
        assert_eq!(f.get(&localHandle, "cache").await["value"], 7);
        assert_eq!(f.get(&sharedHandle, "memory").await["value"], 9);
        assert_eq!(f.export().await.iter().map(|operation| &operation.opId).collect::<Vec<_>>(), before.iter().map(|operation| &operation.opId).collect::<Vec<_>>());
        let config = operit_store::ExtensionStore::ExtensionStore::configPathForScope("storage_test", scope).unwrap();
        assert_eq!(f.host.readBytes(&format!("{config}/settings.txt")).unwrap(), b"configuration");
        assert!(!f.host.exists(&format!("{config}/cache.sqlite")).unwrap());
        assert!(!f.host.exists(&format!("{config}/records.sqlite")).unwrap());
    }
    f.dispose();
}

/// Rejects malformed initial remote state before any plugin database or marker is created.
#[tokio::test]
async fn malformed_remote_transactions_leave_no_database_or_catalog_entry() {
    let a = Fixture::new("a");
    let b = Fixture::new("b");
    let ah = a.open("objects").await;
    a.call(json!({"op":"commit","handle":ah,"mutations":[put("key",json!(1))]})).await
        .unwrap();
    let mut invalid = a.export().await[0].clone();
    invalid.payload["changes"][0]["collection"] = json!("");
    assert!(
        PluginStorage::applyOperation(
            b.host.clone(),
            b.host.clone(),
            invalid,
            &Default::default(),
        ).await
        .is_err()
    );
    assert!(!b.host.exists(&b.path).unwrap());
    assert!(
        !b.host
            .exists(&format!("{}.operit-storage.json", b.path))
            .unwrap()
    );
    assert!(b.export().await.is_empty());
    a.dispose();
    b.dispose();
}

/// Keeps incoming identities exportable when old local state is excluded during Space bootstrap.
#[tokio::test]
async fn bootstrap_excludes_only_preexisting_local_operations() {
    let a = Fixture::new("a");
    let b = Fixture::new("b");
    let ah = a.open("objects").await;
    let bh = b.open("objects").await;
    a.call(json!({"op":"commit","handle":ah,"mutations":[put("key",json!(1))]})).await
        .unwrap();
    b.call(json!({"op":"commit","handle":bh,"mutations":[put("local",json!(2))]})).await
        .unwrap();
    PluginStorage::prepareSpaceJoin(b.host.clone()).await.unwrap();
    b.replay(a.export().await).await;
    assert_eq!(b.export().await.len(), 1);
    assert_eq!(b.export().await[0].opId, a.export().await[0].opId);
    let (ids, errors) = PluginStorage::operationIdsSince(b.host.clone(), &SyncClock::empty()).await.unwrap();
    assert!(errors.is_empty());
    assert_eq!(ids, std::collections::BTreeSet::from([a.export().await[0].opId.clone()]));
    let mut receipt = operit_store::SyncOperationStore::SyncReceipt::default();
    receipt.observe(&a.export().await[0].originDeviceId, a.export().await[0].sequence);
    assert!(PluginStorage::operationIdsSince(b.host.clone(), &receipt).await.unwrap().0.is_empty());
    PluginStorage::prepareSpaceJoin(b.host.clone()).await.unwrap();
    assert_eq!(b.export().await.len(), 1);
    a.dispose();
    b.dispose();
}

/// Removes installation records while persistent local and shared data retain their independent lifetimes.
#[tokio::test]
async fn plugin_uninstall_preserves_independent_local_and_shared_databases() {
    let f = Fixture::new("first");
    let extensions = operit_store::ExtensionStore::ExtensionStore::new(f.host.clone());
    extensions.registerDevice("package","storage_test","",json!({"members":["storage_test"],"enabledNames":["storage_test"],"disabledNames":[],"subpackageStates":{},"order":0,"builtin":false,"installationId":"0123456789abcdef0123456789abcdef"})).await.unwrap();
    extensions.moveScope("package", "storage_test", "space", f.host.clone()).await.unwrap();
    let sharedHandle = f.open("objects").await;
    f.call(json!({"op":"commit","handle":sharedHandle,"mutations":[put("memory",json!(1))]})).await.unwrap();
    let local = operit_store::ExtensionStore::ExtensionStore::localDataPath("storage_test").unwrap();
    let localPath = format!("{local}/cache.sqlite");
    let localHandle = f.call(json!({"op":"open","path":localPath,"kind":"objects"})).await.unwrap()["handle"].as_str().unwrap().to_string();
    f.call(json!({"op":"commit","handle":localHandle,"mutations":[put("cached",json!(9))]})).await.unwrap();
    extensions.delete("package", "storage_test", f.host.clone()).await.unwrap();
    assert!(extensions.records("package").await.unwrap().is_empty());
    assert!(f.host.exists(&localPath).unwrap());
    assert!(f.host.exists(&f.path).unwrap());
    assert_eq!(f.get(&localHandle, "cached").await["value"], 9);
    assert_eq!(f.get(&sharedHandle, "memory").await["value"], 1);
    assert_eq!(f.export().await.len(), 1);
    f.dispose();
}

/// Replays released row layouts into an additive schema without erasing newer columns.
#[tokio::test]
async fn additive_schema_projects_historical_rows_and_preserves_new_fields() {
    let source = Fixture::new("historical");
    let source_handle = source.open("sqlite").await;
    source.call(json!({"op":"define_table","handle":source_handle,"table":table()})).await.unwrap();
    source.call(json!({"op":"execute","handle":source_handle,"statement":{
        "sql":"INSERT INTO records(id,count,bytes) VALUES('same',1,NULL)","params":[]
    }})).await.unwrap();
    let target = Fixture::new("current");
    let target_handle = target.open("sqlite").await;
    let mut extended = table();
    extended["columns"].as_array_mut().unwrap().insert(1,
        json!({"name":"owner_uuid","affinity":"text","nullable":true}));
    target.call(json!({"op":"define_table","handle":target_handle,"table":extended})).await.unwrap();
    target.replay(source.export().await).await;
    let rows = target.call(json!({"op":"query","handle":target_handle,"statement":{
        "sql":"SELECT id,count,owner_uuid FROM records", "params":[]
    }})).await.unwrap();
    assert_eq!(rows[0]["values"][1], json!({"kind":"integer","value":"1"}));
    assert_eq!(rows[0]["values"][2], json!({"kind":"null"}));
    target.call(json!({"op":"execute","handle":target_handle,"statement":{
        "sql":"UPDATE records SET owner_uuid='exact-owner' WHERE id='same'","params":[]
    }})).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    source.call(json!({"op":"execute","handle":source_handle,"statement":{
        "sql":"UPDATE records SET count=2 WHERE id='same'","params":[]
    }})).await.unwrap();
    target.replay(source.export().await).await;
    let rows = target.call(json!({"op":"query","handle":target_handle,"statement":{
        "sql":"SELECT count,owner_uuid FROM records WHERE id='same'", "params":[]
    }})).await.unwrap();
    assert_eq!(rows[0]["values"][0], json!({"kind":"integer","value":"2"}));
    assert_eq!(rows[0]["values"][1], json!({"kind":"text","value":"exact-owner"}));
    target.call(json!({"op":"define_table","handle":target_handle,"table":table()})).await.unwrap();
    let store = SqliteStore::openWithHost(target.host.clone(), &target.path).unwrap();
    let definition = store.queryOne("SELECT definition FROM _operit_tables WHERE name='records'", Vec::new()).await.unwrap().unwrap();
    assert_eq!(serde_json::from_str::<Value>(&definition.values[0].asString().unwrap()).unwrap(), extended);
    drop(store);
    source.dispose();
    target.dispose();
}

/// Rejects incompatible and nonnullable additions before changing the installed table.
#[tokio::test]
async fn additive_schema_rejects_unsafe_column_changes() {
    let fixture = Fixture::new("schema");
    let handle = fixture.open("sqlite").await;
    fixture.call(json!({"op":"define_table","handle":handle,"table":table()})).await.unwrap();
    let mut incompatible = table();
    incompatible["columns"][1]["affinity"] = json!("text");
    assert!(fixture.call(json!({"op":"define_table","handle":handle,"table":incompatible})).await.is_err());
    let mut required = table();
    required["columns"].as_array_mut().unwrap().push(json!({"name":"required_new","affinity":"text","nullable":false}));
    assert!(fixture.call(json!({"op":"define_table","handle":handle,"table":required})).await.is_err());
    fixture.dispose();
}

/// Guards an entire initialization transaction without suppressing independent row constraints.
#[tokio::test]
async fn initialization_guard_skips_the_whole_transaction_and_journal() {
    let fixture = Fixture::new("initialization");
    let handle = fixture.open("sqlite").await;
    fixture.call(json!({"op":"define_table","handle":handle,"table":table()})).await.unwrap();
    let request = json!({"op":"transaction","handle":handle,
        "whenAbsent":{"collection":"records","key":"state"},"statements":[
            {"sql":"INSERT INTO records VALUES('default',1,NULL)","params":[],"expectedAffectedRows":1},
            {"sql":"INSERT INTO records VALUES('state',1,NULL)","params":[],"expectedAffectedRows":1}
        ]});
    assert_eq!(fixture.call(request.clone()).await.unwrap().as_array().unwrap().len(),2);
    let operations = fixture.export().await;
    assert_eq!(fixture.call(request).await.unwrap(),json!([]));
    assert_eq!(fixture.export().await.len(),operations.len());
    assert!(fixture.call(json!({"op":"transaction","handle":handle,
        "whenAbsent":{"collection":"records","key":"different"},"statements":[
            {"sql":"INSERT INTO records VALUES('new',1,NULL)","params":[]},
            {"sql":"INSERT INTO records VALUES('default',1,NULL)","params":[]}
        ]})).await.is_err());
    let rows = fixture.call(json!({"op":"query","handle":handle,"statement":{
        "sql":"SELECT id FROM records ORDER BY id","params":[]}})).await.unwrap();
    assert_eq!(rows.as_array().unwrap().len(),2);
    fixture.dispose();
}

/// Rewrites multiple existing references cumulatively even when no plugin operation arrives.
#[tokio::test]
async fn preference_aliases_reconcile_existing_rows_without_rewriting_history() {
    let fixture = Fixture::new("references");
    let descriptor = json!({"version":3,"maxEntities":1,"maxReferences":2,"entities":[{
        "collection":"records","identityColumn":"id","nameColumn":null,
        "ignoredColumns":[],"keyEncoding":"length_prefixed_root","matchMode":"identity",
        "keyReferences":[],"childCollections":[],"references":[
            {"collection":"records","column":"provider","target":{"kind":"preference","path":"models"}},
            {"collection":"records","column":"voice","target":{"kind":"preference","path":"voices"}}
        ]}]});
    let handle = fixture.call(json!({"op":"open","path":fixture.path,"kind":"sqlite","merge":descriptor})).await.unwrap()["handle"].as_str().unwrap().to_string();
    let schema = json!({"name":"records","primaryKey":"id","columns":[
        {"name":"id","affinity":"text","nullable":false},
        {"name":"provider","affinity":"text","nullable":false},
        {"name":"voice","affinity":"text","nullable":false}]});
    fixture.call(json!({"op":"define_table","handle":handle,"table":schema})).await.unwrap();
    fixture.call(json!({"op":"execute","handle":handle,"statement":{
        "sql":"INSERT INTO records VALUES('same','old-provider','old-voice')","params":[]}})).await.unwrap();
    let original = fixture.export().await.iter().map(|op|serde_json::to_value(op).unwrap()).collect::<Vec<_>>();
    let references = std::collections::BTreeMap::from([
        ("models\u{001f}old-provider".to_string(),"retained-provider".to_string()),
        ("voices\u{001f}old-voice".to_string(),"retained-voice".to_string())]);
    let other_path = format!("{}.independent.sqlite", fixture.path);
    let other = fixture.call(json!({"op":"open","path":other_path,"kind":"sqlite","merge":descriptor})).await.unwrap()["handle"].as_str().unwrap().to_owned();
    fixture.call(json!({"op":"define_table","handle":other,"table":schema})).await.unwrap();
    fixture.call(json!({"op":"execute","handle":other,"statement":{"sql":"INSERT INTO records VALUES('same','old-provider','old-voice')","params":[]}})).await.unwrap();
    PluginStorage::reconcilePreferenceReferences(fixture.host.clone(), &fixture.path,&references).await.unwrap();
    PluginStorage::reconcilePreferenceReferences(fixture.host.clone(), &fixture.path,&references).await.unwrap();
    let rows = fixture.call(json!({"op":"query","handle":handle,"statement":{
        "sql":"SELECT provider,voice FROM records WHERE id='same'","params":[]}})).await.unwrap();
    assert_eq!(rows[0]["values"][0],json!({"kind":"text","value":"retained-provider"}));
    assert_eq!(rows[0]["values"][1],json!({"kind":"text","value":"retained-voice"}));
    assert_eq!(fixture.call(json!({"op":"query","handle":other,"statement":{"sql":"SELECT provider FROM records","params":[]}})).await.unwrap()[0]["values"][0],json!({"kind":"text","value":"old-provider"}));
    assert_eq!(fixture.export().await.iter().filter(|op|PluginStorage::syncDatasetPath(op).unwrap()==fixture.path).map(|op|serde_json::to_value(op).unwrap()).collect::<Vec<_>>(),original);
    fixture.dispose();
}

/// Opens matching native tables with an explicit dependent owner identity contract.
async fn open_merge_fixture(fixture: &Fixture) -> String {
    let descriptor = json!({"version":3,"maxEntities":2,"maxReferences":2,"entities":[
        {"collection":"items","identityColumn":"id","nameColumn":"name","ignoredColumns":[],
         "keyEncoding":"length_prefixed_root","references":[]},
        {"collection":"owners","identityColumn":"ownerKey","nameColumn":null,"ignoredColumns":[],
         "keyEncoding":"slash_root","matchMode":"identity","keyReferences":[{"target":{"kind":"collection","collection":"items"},"prefix":"owner:"}],
         "references":[{"collection":"owners","column":"document","target":{"kind":"collection","collection":"owners"},
                        "keyPrefix":"owners/","keySuffix":"/USER.md","valueEncoding":"uri_component"}]}
    ]});
    let handle = fixture.call(json!({"op":"open","path":fixture.path,"kind":"sqlite","merge":descriptor})).await.unwrap()["handle"].as_str().unwrap().to_string();
    for (name, columns) in [("items",vec!["_key","id","name","content"]),("owners",vec!["_key","ownerKey","document"])] {
        fixture.call(json!({"op":"define_table","handle":handle,"table":{"name":name,"primaryKey":"_key",
            "columns":columns.into_iter().map(|name|json!({"name":name,"affinity":"text","nullable":false})).collect::<Vec<_>>()}})).await.unwrap();
    }
    handle
}

/// Commits one independent entity and its owner through the actual journaled transaction API.
async fn seed_merge_item(fixture: &Fixture, handle: &str, id: &str, name: &str, content: &str) {
    let owner = format!("owner:{id}");
    fixture.call(json!({"op":"transaction","handle":handle,"statements":[
        {"sql":"INSERT INTO items VALUES(?,?,?,?)","params":([id,id,name,content].map(|value|json!({"kind":"text","value":value})))},
        {"sql":"INSERT INTO owners VALUES(?,?,?)","params":([owner.clone(),owner,format!("owners/owner%3A{id}/USER.md")].map(|value|json!({"kind":"text","value":value})))}
    ]})).await.unwrap();
}

/// Requires independent peers to retain the same UUID, owners and collision names in either direction.
#[tokio::test]
async fn equivalent_entities_and_dependent_owners_converge_in_uuid_order() {
    let left = Fixture::new("left"); let right = Fixture::new("right");
    let a = open_merge_fixture(&left).await; let b = open_merge_fixture(&right).await;
    seed_merge_item(&left,&a,"z-equal","Same","equal").await;
    seed_merge_item(&right,&b,"a-equal","Same","equal").await;
    seed_merge_item(&left,&a,"b-conflict","Collision","left").await;
    seed_merge_item(&right,&b,"y-conflict","Collision","right").await;
    let left_original = left.export().await; let right_original = right.export().await;
    left.replay(right_original.clone()).await; right.replay(left_original.clone()).await;
    for sql in ["SELECT * FROM items ORDER BY _key","SELECT * FROM owners ORDER BY _key"] {
        let query = async |fixture: &Fixture, handle: &str| fixture.call(json!({"op":"query","handle":handle,"statement":{"sql":sql,"params":[]}})).await.unwrap();
        assert_eq!(query(&left,&a).await,query(&right,&b).await);
        assert_eq!(query(&left,&a).await.as_array().unwrap().len(),3);
    }
    left.replay(right.export().await).await; right.replay(left.export().await).await;
    let rows = left.call(json!({"op":"query","handle":a,"statement":{"sql":"SELECT _key,name FROM items ORDER BY _key","params":[]}})).await.unwrap();
    assert_eq!(rows[0]["values"][0],json!({"kind":"text","value":"a-equal"}));
    assert_eq!(rows[1]["values"][1],json!({"kind":"text","value":"Collision"}));
    assert_eq!(rows[2]["values"][1],json!({"kind":"text","value":"Collision（1）"}));
    left.dispose();right.dispose();
}

/// Counts notifications while still driving the watched future with the executor waker.
#[derive(Default)]
struct ChangeWake {
    count: std::sync::atomic::AtomicUsize,
    executor: futures_util::task::AtomicWaker,
}
impl std::task::Wake for ChangeWake {
    fn wake(self: Arc<Self>) { self.wake_by_ref(); }
    fn wake_by_ref(self: &Arc<Self>) {
        self.count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.executor.wake();
    }
}

const WATCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
const WATCH_QUIET: std::time::Duration = std::time::Duration::from_millis(75);

/// Observes initial state, exact key isolation, deletion and recreation without reading history.
#[tokio::test]
async fn record_watch_emits_only_the_selected_record_and_tracks_absence() {
    use operit_host_api::PluginStorage::StorageRecordWatchState;
    use tokio::time::timeout;
    let f = Fixture::new("record-local");
    let handle = f.open("objects").await;
    let watch = |after| f.session.waitForRecord(handle.clone(), "keys".into(), "live".into(), after);
    assert!(matches!(timeout(WATCH_TIMEOUT, watch(None)).await, Ok(Ok(None))));
    let mut wait = Box::pin(watch(Some(StorageRecordWatchState { version: None })));
    assert!(timeout(WATCH_QUIET, wait.as_mut()).await.is_err());
    f.call(json!({"op":"commit","handle":handle,"mutations":[put("unrelated",json!(1)), {"collection":"other","key":"live","value":99,"deleted":false,"checkVersion":false}]})).await.unwrap();
    assert!(timeout(WATCH_QUIET, wait.as_mut()).await.is_err());
    let (entry, commit) = tokio::join!(timeout(WATCH_TIMEOUT, wait.as_mut()),
        f.call(json!({"op":"commit","handle":handle,"mutations":[put("live",Value::Null)]})));
    commit.unwrap();
    let entry = entry.expect("Selected record did not wake").unwrap().unwrap();
    assert_eq!(entry.value, Value::Null);
    drop(wait);
    let mut wait = Box::pin(watch(Some(StorageRecordWatchState { version: Some(entry.version) })));
    assert!(timeout(WATCH_QUIET, wait.as_mut()).await.is_err());
    let mut remove=put("live",Value::Null); remove["deleted"]=json!(true);
    let (entry, commit) = tokio::join!(timeout(WATCH_TIMEOUT, wait.as_mut()),
        f.call(json!({"op":"commit","handle":handle,"mutations":[remove]})));
    commit.unwrap();
    assert!(matches!(entry, Ok(Ok(None))));
    drop(wait);
    f.dispose();
}

/// Observes remote application while rejecting handles from other sessions and databases.
#[tokio::test]
async fn record_watch_receives_remote_changes_and_isolates_database_handles() {
    use operit_host_api::PluginStorage::StorageRecordWatchState;
    use tokio::time::timeout;
    let source=Fixture::new("record-source"); let peer=Fixture::new("record-peer");
    let local=source.open("objects").await; let handle=peer.open("objects").await;
    assert!(matches!(timeout(WATCH_TIMEOUT, source.session.waitForRecord(handle.clone(),"keys".into(),"remote".into(),None)).await, Ok(Err(_))));
    let mut wait=Box::pin(peer.session.waitForRecord(handle.clone(),"keys".into(),"remote".into(),Some(StorageRecordWatchState{version:None})));
    assert!(timeout(WATCH_QUIET, wait.as_mut()).await.is_err());
    source.call(json!({"op":"commit","handle":local,"mutations":[put("remote",json!(true))]})).await.unwrap();
    assert!(timeout(WATCH_QUIET, wait.as_mut()).await.is_err());
    let originals = source.export().await;
    let aliases = BTreeMap::new();
    let (entry, replay) = tokio::join!(timeout(WATCH_TIMEOUT, wait.as_mut()),
        PluginStorage::applyOperations(peer.host.clone(), peer.host.clone(), originals, &aliases));
    replay.unwrap();
    assert_eq!(entry.expect("Remote replay did not wake the watch").unwrap().unwrap().value,json!(true));
    drop(wait);
    source.dispose();peer.dispose();
}

/// Supports device-local state and releases pending subscriptions on close or cancellation.
#[tokio::test]
async fn record_watch_supports_device_storage_and_releases_pending_waits() {
    use std::{future::{Future, poll_fn}, sync::atomic::Ordering::SeqCst, task::{Context, Waker}};
    use operit_host_api::PluginStorage::StorageRecordWatchState;
    use tokio::time::timeout;
    let f=Fixture::withScope("record-device","device");let handle=f.open("objects").await;
    let watch = |version| f.session.waitForRecord(handle.clone(),"keys".into(),"local".into(),Some(StorageRecordWatchState{version}));
    let mut wait=Box::pin(watch(None));
    assert!(timeout(WATCH_QUIET, wait.as_mut()).await.is_err());
    let (entry, commit) = tokio::join!(timeout(WATCH_TIMEOUT, wait.as_mut()),
        f.call(json!({"op":"commit","handle":handle,"mutations":[put("local",json!(1))]})));
    commit.unwrap();
    let entry = entry.expect("Device record did not wake").unwrap().unwrap();
    drop(wait);
    let counter=Arc::new(ChangeWake::default());
    let waker=Waker::from(counter.clone());
    let mut wait=Box::pin(watch(Some(entry.version.clone())));
    assert!(timeout(WATCH_QUIET, poll_fn(|context| {
        counter.executor.register(context.waker());
        wait.as_mut().poll(&mut Context::from_waker(&waker))
    })).await.is_err());
    drop(wait);
    let before=counter.count.load(SeqCst);
    f.call(json!({"op":"commit","handle":handle,"mutations":[put("other",json!(2))]})).await.unwrap();
    assert_eq!(counter.count.load(SeqCst),before);
    let mut wait=Box::pin(watch(Some(entry.version)));
    assert!(timeout(WATCH_QUIET, wait.as_mut()).await.is_err());
    let (entry, close) = tokio::join!(timeout(WATCH_TIMEOUT, wait.as_mut()),
        f.call(json!({"op":"close","handle":handle})));
    close.unwrap();
    assert!(matches!(entry, Ok(Err(_))));
    drop(wait);
    f.dispose();
}


/// Measures actual retained storage handles, file validation and SQLite reads independently.
#[tokio::test]
#[ignore = "Manual native storage benchmark with real files and SQLite"]
async fn storage_query_roundtrip_benchmark() {
    use operit_store::SqliteStore::SqliteRowGet;
    /// Returns the median time of a fixed number of successful real host operations.
    async fn median_micros(mut operation: impl std::ops::AsyncFnMut(), iterations: usize) -> f64 {
        for _ in 0..10 { operation().await; }
        let mut samples = Vec::new();
        for _ in 0..5 {
            let started = std::time::Instant::now();
            for _ in 0..iterations { operation().await; }
            samples.push(started.elapsed().as_secs_f64() * 1e6 / iterations as f64);
        }
        samples.sort_by(f64::total_cmp);
        samples[2]
    }
    let fixture = Fixture::new("storage-benchmark");
    let handle = fixture.open("sqlite").await;
    let store = SqliteStore::openWithHost(fixture.host.clone(), &fixture.path).unwrap();
    let request = json!({"op":"query","handle":handle,"statement":{"sql":"SELECT 1 AS value","params":[]}});
    let session = median_micros(async || {
        let result = fixture.call(request.clone()).await.unwrap();
        assert_eq!(result[0]["values"][0], json!({"kind":"integer","value":"1"}));
    }, 200).await;
    let validation = median_micros(async || {
        assert!(fixture.host.exists(&fixture.path).unwrap());
        assert!(PluginStorage::ownsFile(fixture.host.clone(), &fixture.path).unwrap());
    }, 200).await;
    let query = median_micros(async || {
        assert_eq!(store.queryRows("SELECT 1 AS value", vec![]).await.unwrap()[0].get::<_,i64>(0).unwrap(), 1);
    }, 200).await;
    let transaction = median_micros(async || {
        assert_eq!(store.transaction(|tx| tx.queryRows("SELECT 1 AS value", vec![])).await.unwrap()[0].get::<_,i64>(0).unwrap(), 1);
    }, 200).await;
    eprintln!("STORAGE_BENCH session_us={session:.3} validation_us={validation:.3} query_us={query:.3} transaction_query_us={transaction:.3}");
    drop(store);
    fixture.dispose();
}


/// Allows a read-only SDK query while another connection holds SQLite's writer reservation.
#[tokio::test]
async fn sql_query_does_not_reserve_the_writer() {
    let fixture = Fixture::new("concurrent-reader");
    let handle = fixture.open("sqlite").await;
    fixture.call(json!({"op":"define_table","handle":handle,"table":table()})).await.unwrap();
    use operit_host_api::RuntimeSqliteHost;
    let mut writer = fixture.host.openSqliteDatabase(&fixture.path).unwrap();
    let transaction = writer.beginTransaction().unwrap();
    let rows = fixture.call(json!({"op":"query","handle":handle,"statement":{
        "sql":"SELECT id FROM records", "params":[],
    }})).await.unwrap();
    assert_eq!(rows, json!([]));
    transaction.commit().unwrap();
    drop(writer);
    fixture.dispose();
}

/// Opens complete JSON records with the same content matching and dependent ownership rules as SQL records.
async fn open_object_merge_fixture(fixture: &Fixture) -> String {
    fixture.call(json!({"op":"open","path":fixture.path,"kind":"objects","merge":{
        "version":3,"maxEntities":2,"maxReferences":10,"entities":[{
            "collection":"cards","identityColumn":"id","nameColumn":"name",
            "ignoredColumns":["createdAt","updatedAt"],"keyEncoding":"slash_root","matchMode":"content",
            "keyReferences":[],"childCollections":[],"references":[
                {"collection":"cards","column":"providerId","target":{"kind":"preference","path":"models"}},
                {"collection":"cards","column":"mounts/*/providerId","target":{"kind":"preference","path":"models"}},
                {"collection":"meta","column":"active/CharacterCard/id","target":{"kind":"collection","collection":"cards"}},
                {"collection":"chat_bindings","column":"selection","target":{"kind":"collection","collection":"cards"},"keyPrefix":"card:"}
            ]
        },{
            "collection":"owners","identityColumn":"ownerKey","nameColumn":null,"ignoredColumns":[],
            "keyEncoding":"slash_root","matchMode":"identity","keyReferences":[{"target":{"kind":"collection","collection":"cards"},"prefix":"character:"}],
            "childCollections":["memories"],"references":[
                {"collection":"owners","column":"ownerKey","target":{"kind":"collection","collection":"cards"},"keyPrefix":"character:"},
                {"collection":"owners","column":"userDocumentPath","target":{"kind":"collection","collection":"owners"},"keyPrefix":"owners/","keySuffix":"/USER.md","valueEncoding":"uri_component"},
                {"collection":"memories","column":"ownerKey","target":{"kind":"collection","collection":"cards"},"keyPrefix":"character:"}
            ]
        }]
    }})).await.unwrap()["handle"].as_str().unwrap().into()
}

/// Writes one complete nested JSON document through the actual object transaction engine.
async fn seed_object_card(fixture: &Fixture, handle: &str, id: &str, name: &str, content: &str) {
    fixture.call(json!({"op":"commit","handle":handle,"mutations":[{
        "collection":"cards","key":id,"value":{"id":id,"name":name,"providerId":"remote-provider","mounts":[{"providerId":"remote-provider","writable":true}],"prompt":{"text":content}},
        "deleted":false,"checkVersion":false,"expectedVersion":null
    }]})).await.unwrap();
}

/// Keeps duplicate input positions and distinguishes absent records from stored JSON null.
#[tokio::test]
async fn object_batch_reads_are_ordered_bounded_and_preserve_null_records() {
    let fixture = Fixture::new("object-batch");
    let handle = fixture.open("objects").await;
    fixture.call(json!({"op":"commit","handle":handle,"mutations":[put("one",json!({"nested":[1,2]})),put("nullable",Value::Null)]})).await.unwrap();
    let result = fixture.call(json!({"op":"get_many","handle":handle,"collection":"keys","keys":["one","missing","nullable","one"]})).await.unwrap();
    assert_eq!(result.as_array().unwrap().len(), 4);
    assert_eq!(result[0], result[3]);
    assert_eq!(result[0]["value"]["nested"], json!([1,2]));
    assert!(result[1].is_null());
    assert!(!result[2].is_null());
    assert!(result[2]["value"].is_null());
    assert!(fixture.call(json!({"op":"get_many","handle":handle,"collection":"keys","keys":[]})).await.is_err());
    assert!(fixture.call(json!({"op":"get_many","handle":handle,"collection":"keys","keys":vec!["one";1001]})).await.is_err());
    assert!(fixture.call(json!({"op":"get_many","handle":handle,"collection":"keys","keys":[""]})).await.is_err());
    fixture.dispose();
}

/// Uses the existing content deduplication, UUID ordering and name collision policy for complete JSON.
#[tokio::test]
async fn object_entities_use_the_existing_content_and_name_merge_rules() {
    let left = Fixture::new("object-left");
    let right = Fixture::new("object-right");
    let left_handle = open_object_merge_fixture(&left).await;
    let right_handle = open_object_merge_fixture(&right).await;
    let first = "11111111-1111-4111-8111-111111111111";
    let second = "22222222-2222-4222-8222-222222222222";
    seed_object_card(&left, &left_handle, first, "Same", "equal").await;
    seed_object_card(&right, &right_handle, second, "Same", "equal").await;
    seed_object_card(&left, &left_handle, "33333333-3333-4333-8333-333333333333", "Role", "left").await;
    seed_object_card(&right, &right_handle, "44444444-4444-4444-8444-444444444444", "Role", "right").await;
    let left_operations = left.export().await;
    let right_operations = right.export().await;
    left.replay(right_operations.clone()).await; right.replay(left_operations.clone()).await;
    let request = |handle: &str| json!({"op":"list","handle":handle,"collection":"cards","after":null,"limit":100});
    let left_rows = left.call(request(&left_handle)).await.unwrap();
    let right_rows = right.call(request(&right_handle)).await.unwrap();
    let values = |rows: &Value| rows.as_array().unwrap().iter().map(|row| row["value"].clone()).collect::<Vec<_>>();
    assert_eq!(values(&left_rows), values(&right_rows));
    assert_eq!(left_rows.as_array().unwrap().len(), 3);
    assert_eq!(left_rows[0]["key"], first);
    assert_eq!(left_rows[0]["value"]["id"], first);
    assert_eq!(left_rows[1]["value"]["name"], "Role");
    assert_eq!(left_rows[2]["value"]["name"], "Role（1）");
    assert_eq!(left_rows[2]["value"]["prompt"]["text"], "right");
    left.replay(right_operations.clone()).await;
    assert_eq!(left.call(request(&left_handle)).await.unwrap(), left_rows);
    let sql = SqliteStore::openWithHost(left.host.clone(), &left.path).unwrap();
    assert!(sql.queryRows("SELECT name FROM sqlite_master WHERE type='table' AND name='cards'",vec![]).await.unwrap().is_empty());
    drop(sql); left.dispose(); right.dispose();
}

/// Preserves all owner-scoped memory and rewrites existing selections when equivalent card UUIDs converge.
#[tokio::test]
async fn object_content_merge_rekeys_owners_memories_and_existing_selection_references() {
    let left = Fixture::new("object-owner-left"); let right = Fixture::new("object-owner-right");
    let a = open_object_merge_fixture(&left).await; let b = open_object_merge_fixture(&right).await;
    let low = "11111111-1111-4111-8111-111111111111";
    let high = "22222222-2222-4222-8222-222222222222";
    for (fixture, handle, id, timestamp, memory) in [(&left, &a, high, 10, "memory-left"), (&right, &b, low, 20, "memory-right")] {
        let owner = format!("character:{id}");
        fixture.call(json!({"op":"commit","handle":handle,"mutations":[
            {"collection":"cards","key":id,"value":{"id":id,"name":"Same","nested":{"array":[1,2]},"createdAt":timestamp,"updatedAt":timestamp},"deleted":false,"checkVersion":false,"expectedVersion":null},
            {"collection":"owners","key":owner,"value":{"ownerKey":owner,"userDocumentPath":format!("owners/character%3A{id}/USER.md")},"deleted":false,"checkVersion":false,"expectedVersion":null},
            {"collection":"memories","key":format!("{owner}/{memory}"),"value":{"ownerKey":owner,"record":{"id":memory,"content":memory}},"deleted":false,"checkVersion":false,"expectedVersion":null},
            {"collection":"meta","key":"state","value":{"active":{"CharacterCard":{"id":id}}},"deleted":false,"checkVersion":false,"expectedVersion":null},
            {"collection":"chat_bindings","key":memory,"value":{"selection":format!("card:{id}")},"deleted":false,"checkVersion":false,"expectedVersion":null}
        ]})).await.unwrap();
    }
    let left_ops = left.export().await; let right_ops = right.export().await;
    left.replay(right_ops.clone()).await; right.replay(left_ops.clone()).await;
    for (fixture, handle) in [(&left, &a), (&right, &b)] {
        let owner = fixture.call(json!({"op":"list","handle":handle,"collection":"owners","limit":100})).await.unwrap();
        assert_eq!(owner.as_array().unwrap().len(), 1);
        assert_eq!(owner[0]["key"],format!("character:{low}"));
        assert_eq!(owner[0]["value"]["ownerKey"],format!("character:{low}"));
        assert_eq!(owner[0]["value"]["userDocumentPath"],format!("owners/character%3A{low}/USER.md"));
        let memories = fixture.call(json!({"op":"list","handle":handle,"collection":"memories","limit":100})).await.unwrap();
        assert_eq!(memories.as_array().unwrap().len(), 2);
        for row in memories.as_array().unwrap() {
            assert!(row["key"].as_str().unwrap().starts_with(&format!("character:{low}/")));
            assert_eq!(row["value"]["ownerKey"],format!("character:{low}"));
        }
        let metadata = fixture.call(json!({"op":"get","handle":handle,"collection":"meta","key":"state"})).await.unwrap();
        assert_eq!(metadata["value"]["active"]["CharacterCard"]["id"],low);
        let bindings = fixture.call(json!({"op":"list","handle":handle,"collection":"chat_bindings","limit":100})).await.unwrap();
        assert!(bindings.as_array().unwrap().iter().all(|row|row["value"]["selection"]==format!("card:{low}")));
    }
    left.dispose(); right.dispose();
}

/// Rewrites explicit nested JSON references without changing synchronization history or document identity.
#[tokio::test]
async fn object_preference_aliases_rewrite_nested_json_without_new_operations() {
    let fixture = Fixture::new("object-reference");
    let handle = open_object_merge_fixture(&fixture).await;
    let id = "11111111-1111-4111-8111-111111111111";
    seed_object_card(&fixture, &handle, id, "Role", "Complete original JSON").await;
    let history = serde_json::to_value(fixture.export().await).unwrap();
    let references = std::collections::BTreeMap::from([("models\u{001f}remote-provider".to_string(), "canonical-provider".to_string())]);
    PluginStorage::reconcilePreferenceReferences(fixture.host.clone(), &fixture.path, &references).await.unwrap();
    let result = fixture.call(json!({"op":"get","handle":handle,"collection":"cards","key":id})).await.unwrap();
    assert_eq!(result["value"]["id"], id);
    assert_eq!(result["value"]["providerId"], "canonical-provider");
    assert_eq!(result["value"]["mounts"][0]["providerId"], "canonical-provider");
    assert_eq!(result["value"]["mounts"][0]["writable"], true);
    assert_eq!(serde_json::to_value(fixture.export().await).unwrap(), history);
    fixture.dispose();
}

/// Keeps memory ownership aligned with native preference aliases without recreating configuration catalogs in SQLite.
#[tokio::test]
async fn character_memory_contract_uses_native_preference_owner_aliases() {
    let descriptor: Value = serde_json::from_str(include_str!(concat!(env!("CARGO_MANIFEST_DIR"),
        "/../../../../plugins/packages/buildin/character_cards/src/storage/memory-merge.json"))).unwrap();
    assert_eq!(descriptor["entities"].as_array().unwrap().len(), 1);
    let fixture = Fixture::new("character-memory");
    let handle = fixture.call(json!({"op":"open","path":fixture.path,"kind":"objects","merge":descriptor})).await.unwrap()["handle"].as_str().unwrap().to_owned();
    let old = "ffffffff-ffff-4fff-8fff-ffffffffffff";
    let canonical = "00000000-0000-4000-8000-000000000001";
    let owner = format!("character:{old}");
    fixture.call(json!({"op":"commit","handle":handle,"mutations":[
        {"collection":"owners","key":owner,"value":{"ownerKey":owner,"userDocumentPath":format!("owners/character%3A{old}/USER.md")},"deleted":false,"checkVersion":false,"expectedVersion":null},
        {"collection":"memories","key":format!("{owner}/memory"),"value":{"ownerKey":owner,"record":{"id":"memory","content":"Retained content"}},"deleted":false,"checkVersion":false,"expectedVersion":null}
    ]})).await.unwrap();
    let history = serde_json::to_value(fixture.export().await).unwrap();
    let references = std::collections::BTreeMap::from([(
        format!("runtime/plugin_data/space/com.operit.character_cards/cards.preferences.json\u{001f}{old}"), canonical.to_owned()
    )]);
    PluginStorage::reconcilePreferenceReferences(fixture.host.clone(), &fixture.path, &references).await.unwrap();
    let owners = fixture.call(json!({"op":"list","handle":handle,"collection":"owners","limit":100})).await.unwrap();
    assert_eq!(owners.as_array().unwrap().len(), 1);
    assert_eq!(owners[0]["key"], format!("character:{canonical}"));
    assert_eq!(owners[0]["value"]["userDocumentPath"], format!("owners/character%3A{canonical}/USER.md"));
    let memories = fixture.call(json!({"op":"list","handle":handle,"collection":"memories","limit":100})).await.unwrap();
    assert_eq!(memories[0]["key"], format!("character:{canonical}/memory"));
    assert_eq!(memories[0]["value"]["ownerKey"], format!("character:{canonical}"));
    assert_eq!(memories[0]["value"]["record"]["content"], "Retained content");
    assert_eq!(serde_json::to_value(fixture.export().await).unwrap(), history);
    fixture.dispose();
}

/// Byte budgets bound one exported page without splitting a transaction or reordering it.
#[tokio::test]
async fn byte_budgets_bound_exported_pages_without_reordering() {
    let f = Fixture::new("first");
    let handle = f.open("objects").await;
    // Each object commit is one synchronization transaction. A 48 KiB value
    // makes a single transaction larger than a small page budget.
    for index in 0..4 {
        f.call(json!({
            "op": "commit",
            "handle": handle,
            "mutations": [put(&format!("key-{index}"), json!("x".repeat(48 * 1024)))],
        })).await
        .unwrap();
    }
    let all = f.export().await;
    assert!(all.len() >= 4, "each commit must export one transaction");
    let budget = 64 * 1024;
    let page = PluginStorage::operationsSinceWithBudget(
        f.host.clone(),
        &SyncClock::empty(),
        &[],
        1000,
        budget,
    ).await
    .unwrap();
    assert!(!page.is_empty());
    assert!(page.len() < all.len(), "the byte budget must cut the page");
    // The page is an ordered prefix of the unbounded export: no transaction is
    // split and nothing is reordered.
    let pageIds = page
        .iter()
        .map(|operation| operation.opId.clone())
        .collect::<Vec<_>>();
    let prefixIds = all
        .iter()
        .take(page.len())
        .map(|operation| operation.opId.clone())
        .collect::<Vec<_>>();
    assert_eq!(pageIds, prefixIds);
    if page.len() > 1 {
        let bytes = page
            .iter()
            .map(|operation| serde_json::to_vec(&operation.payload).unwrap().len())
            .sum::<usize>();
        assert!(bytes <= budget, "a multi-operation page must stay in budget");
    }
    f.call(json!({"op":"close","handle":handle})).await.unwrap();
    f.dispose();
}

/// Opens the owners/memory fixture whose identities follow a preference catalog.
async fn open_owner_merge_fixture(fixture: &Fixture, withMerge: bool) -> String {
    let mut request = json!({"op":"open","path":fixture.path,"kind":"objects"});
    if withMerge {
        request["merge"] = json!({"version":3,"maxEntities":1,"maxReferences":2,"entities":[{
            "collection":"owners","identityColumn":"ownerKey","nameColumn":null,"ignoredColumns":[],
            "keyEncoding":"slash_root","matchMode":"identity",
            "keyReferences":[{"prefix":"character:","target":{"kind":"preference","path":"runtime/config/preferences/cards.preferences.json"}}],
            "childCollections":["memories"],
            "references":[
                {"collection":"owners","column":"document","target":{"kind":"collection","collection":"owners"},
                 "keyPrefix":"owners/","keySuffix":"/USER.md","valueEncoding":"uri_component"},
                {"collection":"memories","column":"owner","target":{"kind":"preference","path":"runtime/config/preferences/cards.preferences.json"},
                 "keyPrefix":"character:","keySuffix":"","valueEncoding":"direct"}
            ]}]});
    }
    fixture.call(request).await.unwrap()["handle"].as_str().unwrap().to_string()
}

/// Builds one object mutation for an explicitly selected collection.
fn put_in(collection: &str, key: &str, value: Value) -> Value {
    json!({"collection":collection,"key":key,"value":value,"deleted":false,"checkVersion":false,"expectedVersion":null})
}

/// Canonicalizes one owners space plus its memory children for the alias tests.
async fn seed_aliased_owner(fixture: &Fixture, handle: &str, oldId: &str, newId: &str) {
    let oldKey = format!("character:{oldId}");
    fixture.call(json!({"op":"commit","handle":handle,"mutations":[
        put_in("owners", &oldKey, json!({"ownerKey": oldKey, "document": format!("owners/character%3A{oldId}/USER.md")})),
        put_in("memories", &format!("{oldKey}/m1"), json!({"owner": oldKey, "title": "kept"}))
    ]})).await.unwrap();
    PluginStorage::reconcilePreferenceReferences(fixture.host.clone(), &fixture.path, &std::collections::BTreeMap::from([
        (format!("runtime/config/preferences/cards.preferences.json\u{001f}{oldId}"), newId.to_string()),
    ])).await.unwrap();
}

/// Opens the same identity-mapped records in either plugin storage representation.
async fn open_alias_conflict_fixture(fixture: &Fixture, kind: &str, merge: bool) -> String {
    let mut request = json!({"op":"open","path":fixture.path,"kind":kind});
    if merge {
        request["merge"] = json!({"version":3,"maxEntities":1,"maxReferences":1,"entities":[{
            "collection":"records","identityColumn":"id","nameColumn":null,"ignoredColumns":[],
            "keyEncoding":"slash_root","matchMode":"identity","childCollections":[],"references":[],
            "keyReferences":[{"prefix":"","target":{"kind":"preference","path":"runtime/config/preferences/cards.preferences.json"}}]
        }]});
    }
    let handle = fixture.call(request).await.unwrap()["handle"].as_str().unwrap().to_owned();
    if kind == "sqlite" {
        fixture.call(json!({"op":"define_table","handle":handle,"table":{
            "name":"records","primaryKey":"id","columns":[
                {"name":"id","affinity":"text","nullable":false},
                {"name":"content","affinity":"text","nullable":false}
            ]
        }})).await.unwrap();
    }
    handle
}

/// Publishes ordered writes or deletions through the real plugin transaction API.
async fn commit_alias_records(fixture: &Fixture, handle: &str, kind: &str, records: &[(&str, Option<&str>)]) {
    if kind == "objects" {
        let mutations = records.iter().map(|(key, content)| match content {
            Some(content) => put_in("records", key, json!({"id":key,"content":content})),
            None => json!({"collection":"records","key":key,"value":null,"deleted":true,"checkVersion":false}),
        }).collect::<Vec<_>>();
        fixture.call(json!({"op":"commit","handle":handle,"mutations":mutations})).await.unwrap();
    } else {
        let statements = records.iter().map(|(key, content)| match content {
            Some(content) => json!({"sql":"INSERT INTO records VALUES(?,?) ON CONFLICT(id) DO UPDATE SET content=excluded.content",
                "params":[{"kind":"text","value":key},{"kind":"text","value":content}]}),
            None => json!({"sql":"DELETE FROM records WHERE id=?","params":[{"kind":"text","value":key}]}),
        }).collect::<Vec<_>>();
        fixture.call(json!({"op":"transaction","handle":handle,"statements":statements})).await.unwrap();
    }
}

/// Resolves same-version alias collisions deterministically while retaining immutable source transactions.
#[tokio::test]
async fn remote_alias_collisions_use_last_mutation_and_keep_original_history() {
    for kind in ["objects", "sqlite"] {
        for canonical in ["a", "z"] {
            for deleted in [false, true] {
                let source = Fixture::new("alias-source");
                let sourceHandle = open_alias_conflict_fixture(&source, kind, false).await;
                commit_alias_records(&source, &sourceHandle, kind, &[("a", Some("seed-a")), ("z", Some("seed-z"))]).await;
                let older = source.export().await.pop().unwrap();
                commit_alias_records(&source, &sourceHandle, kind, &[("a", Some("first")), ("z", if deleted { None } else { Some("last") })]).await;
                let incoming = source.export().await.pop().unwrap();
                assert_eq!(incoming.payload["changes"].as_array().unwrap().len(), 2);

                let target = Fixture::new("alias-target");
                let targetHandle = open_alias_conflict_fixture(&target, kind, true).await;
                let retired = if canonical == "a" { "z" } else { "a" };
                let aliases = std::collections::BTreeMap::from([(
                    format!("runtime/config/preferences/cards.preferences.json\u{001f}{retired}"), canonical.to_owned()
                )]);
                let mut malformed = incoming.clone();
                malformed.payload["changes"][1] = malformed.payload["changes"][0].clone();
                assert!(PluginStorage::applyOperation(target.host.clone(), target.host.clone(), malformed.clone(), &aliases).await.is_err(),
                    "duplicate keys in the source transaction must still be rejected before aliasing");
                malformed.payload["changes"][1]["key"] = json!("");
                assert!(PluginStorage::applyOperation(target.host.clone(), target.host.clone(), malformed.clone(), &aliases).await.is_err(),
                    "invalid source keys must not be hidden by collision resolution");
                PluginStorage::applyOperation(target.host.clone(), target.host.clone(), incoming.clone(), &aliases).await.unwrap();
                PluginStorage::applyOperation(target.host.clone(), target.host.clone(), older, &aliases).await.unwrap();
                PluginStorage::applyOperation(target.host.clone(), target.host.clone(), incoming.clone(), &aliases).await.unwrap();
                if kind == "objects" {
                    let row = target.call(json!({"op":"get","handle":targetHandle,"collection":"records","key":canonical})).await.unwrap();
                    if deleted { assert!(row.is_null()); }
                    else { assert_eq!(row["value"], json!({"id":canonical,"content":"last"})); }
                    assert!(target.call(json!({"op":"get","handle":targetHandle,"collection":"records","key":retired})).await.unwrap().is_null());
                } else {
                    let rows = target.call(json!({"op":"query","handle":targetHandle,"statement":{"sql":"SELECT id,content FROM records","params":[]}})).await.unwrap();
                    assert_eq!(rows.as_array().unwrap().len(), if deleted { 0 } else { 1 });
                    if !deleted {
                        assert_eq!(rows[0]["values"], json!([{"kind":"text","value":canonical},{"kind":"text","value":"last"}]));
                    }
                }
                assert_eq!(target.export().await.into_iter().find(|op| op.opId == incoming.opId).unwrap(), incoming);

                // A newer local write must survive a not-yet-seen older remote transaction.
                commit_alias_records(&target, &targetHandle, kind, &[(canonical, Some("newer-local"))]).await;
                let fresh = Fixture::new("alias-older");
                let freshHandle = open_alias_conflict_fixture(&fresh, kind, false).await;
                commit_alias_records(&fresh, &freshHandle, kind, &[("a", Some("stale-a")), ("z", Some("stale-z"))]).await;
                let mut stale = fresh.export().await.pop().unwrap();
                stale.createdAt = incoming.createdAt.saturating_sub(1);
                PluginStorage::applyOperation(target.host.clone(), target.host.clone(), stale, &aliases).await.unwrap();
                if kind == "objects" {
                    assert_eq!(target.call(json!({"op":"get","handle":targetHandle,"collection":"records","key":canonical})).await.unwrap()["value"]["content"], "newer-local");
                } else {
                    assert_eq!(target.call(json!({"op":"query","handle":targetHandle,"statement":{"sql":"SELECT content FROM records","params":[]}})).await.unwrap()[0]["values"][0], json!({"kind":"text","value":"newer-local"}));
                }
                fresh.dispose(); source.dispose(); target.dispose();
            }
        }
    }
}

/// Redirects a live writer's pre-merge identities onto the canonical rows so a
/// background rename can never be undone by the next local commit.
#[tokio::test]
async fn local_commits_redirect_aliased_keys_onto_canonical_rows() {
    let fixture = Fixture::new("redirect");
    let oldId = "c3c356e7-17fb-4cce-b38b-4e230352564f";
    let newId = "13f64b4b-a19c-4daf-a27c-9f62ba873fe6";
    let oldKey = format!("character:{oldId}");
    let canonicalKey = format!("character:{newId}");
    let handle = open_owner_merge_fixture(&fixture, true).await;
    seed_aliased_owner(&fixture, &handle, oldId, newId).await;

    // A stale writer still holding the pre-merge identity commits again.
    fixture.call(json!({"op":"commit","handle":handle,"mutations":[
        put_in("owners", &oldKey, json!({"ownerKey": oldKey, "document": format!("owners/character%3A{oldId}/USER.md")})),
        put_in("memories", &format!("{oldKey}/m2"), json!({"owner": oldKey, "title": "resurrected"}))
    ]})).await.unwrap();

    let oldOwners = fixture.call(json!({"op":"get","handle":handle,"collection":"owners","key":oldKey})).await.unwrap();
    assert_eq!(oldOwners, json!(null), "the retired owners key must stay empty");
    let canonicalOwners = fixture.call(json!({"op":"get","handle":handle,"collection":"owners","key":canonicalKey})).await.unwrap();
    assert_eq!(canonicalOwners["value"]["ownerKey"], json!(canonicalKey));
    assert_eq!(canonicalOwners["value"]["document"], json!(format!("owners/character%3A{newId}/USER.md")));
    let resurrected = fixture.call(json!({"op":"get","handle":handle,"collection":"memories","key":format!("{canonicalKey}/m2")})).await.unwrap();
    assert_eq!(resurrected["value"]["owner"], json!(canonicalKey));
    assert_eq!(resurrected["value"]["title"], json!("resurrected"));
    assert_eq!(
        fixture.call(json!({"op":"get","handle":handle,"collection":"memories","key":format!("{oldKey}/m2")})).await.unwrap(),
        json!(null)
    );
    fixture.dispose();
}

/// Reopening a merged database moves rows that a pre-fix writer left under an
/// aliased identity back onto the canonical rows before the first read.
#[tokio::test]
async fn opening_a_database_heals_rows_written_under_aliased_identities() {
    let fixture = Fixture::new("heal");
    let oldId = "c3c356e7-17fb-4cce-b38b-4e230352564f";
    let newId = "13f64b4b-a19c-4daf-a27c-9f62ba873fe6";
    let oldKey = format!("character:{oldId}");
    let canonicalKey = format!("character:{newId}");
    let handle = open_owner_merge_fixture(&fixture, true).await;
    seed_aliased_owner(&fixture, &handle, oldId, newId).await;

    // A writer without the merge contract recreates rows under the retired key.
    let bare = open_owner_merge_fixture(&fixture, false).await;
    fixture.call(json!({"op":"commit","handle":bare,"mutations":[
        put_in("owners", &oldKey, json!({"ownerKey": oldKey, "document": format!("owners/character%3A{oldId}/USER.md")})),
        put_in("memories", &format!("{oldKey}/m2"), json!({"owner": oldKey, "title": "orphan"}))
    ]})).await.unwrap();
    fixture.call(json!({"op":"close","handle":bare})).await.unwrap();
    fixture.call(json!({"op":"close","handle":handle})).await.unwrap();

    let reopened = open_owner_merge_fixture(&fixture, true).await;
    assert_eq!(
        fixture.call(json!({"op":"get","handle":reopened,"collection":"owners","key":oldKey})).await.unwrap(),
        json!(null)
    );
    let canonicalOwners = fixture.call(json!({"op":"get","handle":reopened,"collection":"owners","key":canonicalKey})).await.unwrap();
    assert_eq!(canonicalOwners["value"]["ownerKey"], json!(canonicalKey));
    assert_eq!(canonicalOwners["value"]["document"], json!(format!("owners/character%3A{newId}/USER.md")));
    let orphan = fixture.call(json!({"op":"get","handle":reopened,"collection":"memories","key":format!("{canonicalKey}/m2")})).await.unwrap();
    assert_eq!(orphan["value"]["owner"], json!(canonicalKey));
    assert_eq!(orphan["value"]["title"], json!("orphan"));
    assert_eq!(
        fixture.call(json!({"op":"get","handle":reopened,"collection":"memories","key":format!("{oldKey}/m2")})).await.unwrap(),
        json!(null)
    );
    fixture.dispose();
}

/// Exports immutable history without parsing an obsolete catalog merge declaration.
#[tokio::test]
async fn obsolete_catalog_contract_does_not_block_history_export() {
    let source = Fixture::new("broken-contract-source");
    let target = Fixture::new("broken-contract-target");
    let handle = source.open("objects").await;
    source
        .call(json!({"op":"commit","handle":handle,"mutations":[put("pending",json!(7))]})).await
        .unwrap();
    let pending = source.export().await;
    assert!(!pending.is_empty());
    let committed = PluginStorage::localClock(source.host.clone()).await.unwrap();
    let catalog = SqliteStore::openWithHost(
        source.host.clone(),
        "runtime/extensions/device/storage/catalog.sqlite",
    )
    .unwrap();
    let invalid = json!({
        "version": 1, "maxEntities": 1, "maxReferences": 1,
        "entities": [{
            "collection":"keys", "identityColumn":"key", "nameColumn":null,
            "ignoredColumns":[], "keyEncoding":"slash_root", "references":[],
            "keyReferences":[{"collection":"cards","prefix":"character:"}]
        }]
    });
    catalog
        .execute(
            "UPDATE plugin_databases SET merge=?1 WHERE path=?2",
            vec![
                operit_host_api::SqliteValue::Text(invalid.to_string()),
                operit_host_api::SqliteValue::Text(source.path.clone()),
            ],
        ).await
        .unwrap();
    assert_eq!(
        PluginStorage::localClock(source.host.clone()).await.unwrap(),
        committed
    );
    assert_eq!(
        PluginStorage::operationsSince(
            source.host.clone(),
            &SyncClock::empty(),
            &["plugin_storage".into()],
            100,
        ).await
        .unwrap(),
        pending
    );
    assert!(
        PluginStorage::operationsSince(
            source.host.clone(),
            &SyncClock::empty(),
            &["preferences".into()],
            100,
        ).await
        .unwrap()
        .is_empty()
    );
    assert!(
        PluginStorage::localClock(target.host.clone()).await
            .unwrap()
            .sequences
            .is_empty()
    );

    catalog
        .execute("UPDATE plugin_databases SET merge=NULL", Vec::new()).await
        .unwrap();
    let retried = source.export().await;
    assert_eq!(retried, pending);
    target.replay(retried.clone()).await;
    assert_eq!(
        PluginStorage::localClock(target.host.clone()).await.unwrap(),
        committed
    );
    let targetHandle = target.open("objects").await;
    assert_eq!(target.get(&targetHandle, "pending").await["value"], json!(7));
    drop(catalog);
    source.dispose();
    target.dispose();
}

/// Migrates the historical declaration only for execution and retains byte-equivalent JSON operation content.
#[tokio::test]
async fn historical_key_reference_payload_replays_without_mutating_operation_identity() {
    let source = Fixture::new("historical-source");
    let target = Fixture::new("historical-target");
    let handle = open_object_merge_fixture(&source).await;
    seed_object_card(&source, &handle, "a", "Card", "content").await;
    let store = SqliteStore::openWithHost(source.host.clone(), &source.path).unwrap();
    for mut operation in source.export().await {
        for entity in operation.payload["manifest"]["merge"]["entities"]
            .as_array_mut()
            .unwrap()
        {
            for reference in entity["keyReferences"].as_array_mut().unwrap() {
                let collection = reference["target"]["collection"].clone();
                reference.as_object_mut().unwrap().remove("target");
                reference["collection"] = collection;
            }
        }
        store
            .execute(
                "UPDATE _operit_log SET payload=?1 WHERE origin=?2 AND sequence=?3",
                vec![
                    operit_host_api::SqliteValue::Text(operation.payload.to_string()),
                    operit_host_api::SqliteValue::Text(operation.originDeviceId),
                    operit_host_api::SqliteValue::Integer(operation.sequence),
                ],
            ).await
            .unwrap();
    }
    let originals = source.export().await;
    assert!(originals.iter().any(|operation| {
        operation.payload["manifest"]["merge"]["entities"][1]["keyReferences"][0]
            .get("collection")
            .is_some()
    }));
    target.replay(originals.clone()).await;
    target.replay(originals.clone()).await;
    assert_eq!(target.export().await, originals);
    drop(store);
    source.dispose();
    target.dispose();
}

/// Reports a broken database while exporting healthy databases in the same page.
#[tokio::test]
async fn unavailable_database_does_not_block_healthy_database_export() {
    use operit_store::SyncOperationStore::SyncReceipt;
    let source = Fixture::new("independent-databases");
    let handle = source.open("objects").await;
    source
        .call(json!({"op":"commit","handle":handle,"mutations":[put("ready",json!(7))]})).await
        .unwrap();
    let originals = source.export().await;
    let catalog = SqliteStore::openWithHost(
        source.host.clone(),
        "runtime/extensions/device/storage/catalog.sqlite",
    )
    .unwrap();
    let brokenPath = format!("{}/broken.sqlite", source.roots[0]);
    SqliteStore::openWithHost(source.host.clone(), &brokenPath).unwrap().executeBatch("CREATE TABLE unrelated(id INTEGER)").await.unwrap();
    catalog.execute("INSERT INTO plugin_databases(path,owner,kind,sync,merge) VALUES(?1,'storage_test','objects',1,NULL)", vec![operit_host_api::SqliteValue::Text(brokenPath.clone())]).await.unwrap();
    let (operations, errors) = PluginStorage::exportWithBudget(
        source.host.clone(),
        &SyncReceipt::default(),
        &[],
        100,
        100_000,
    ).await
    .unwrap();
    assert_eq!(operations, originals);
    assert_eq!(errors.len(), 1);
    assert!(errors[0].contains(&brokenPath));
    let (receipt, errors) = PluginStorage::receipt(source.host.clone()).await.unwrap();
    assert_eq!(errors.len(), 1);
    assert_eq!(
        receipt.ranges[&originals[0].originDeviceId],
        vec![[1, originals.last().unwrap().sequence]]
    );
    drop(catalog);
    source.dispose();
}

/// Ordinary references survive delivery before their preference target exists.
#[tokio::test]
async fn preference_references_do_not_block_independent_plugin_transactions() {
    let source = Fixture::new("reference-source");
    let target = Fixture::new("reference-target");
    let handle = open_owner_merge_fixture(&source, true).await;
    source.call(json!({"op":"commit","handle":handle,"mutations":[put_in("owners", "character:a", json!({"ownerKey":"character:a", "document":"owners/character%3Aa/USER.md"}))]})).await.unwrap();
    let originals = source.export().await;
    for _ in 0..2 {
        for operation in &originals {
            PluginStorage::applyOperation(
                target.host.clone(), target.host.clone(), operation.clone(), &Default::default(),
            ).await.unwrap();
        }
    }
    assert_eq!(target.export().await, originals);
    let handle = open_owner_merge_fixture(&target, true).await;
    let record = target.call(json!({"op":"get","handle":handle,"collection":"owners","key":"character:a"})).await.unwrap();
    assert_eq!(record["value"]["ownerKey"], "character:a");
    source.dispose();
    target.dispose();
}

/// Queries synchronized source envelopes through the same parameterized CTE shape as memory retrieval.
#[tokio::test]
async fn object_queries_rank_vectors_after_sync_replay() {
    let first = Fixture::new("first");
    let handle = first.open("objects").await;
    first.call(json!({"op":"commit","handle":handle,"mutations":[
        put("source", json!({"record":{"content":"source"},"embedding":{"vector":[1.0,0.0]}})),
        put("other", json!({"record":{"content":"other"},"embedding":{"vector":[0.0,1.0]}}))
    ]})).await.unwrap();
    let sql = "WITH query_vector AS (SELECT CAST(key AS INTEGER) AS dimension,value FROM json_each(?1)) SELECT key,(SELECT sum(q.value*v.value) FROM json_each(o.value,'$.embedding.vector') v JOIN query_vector q ON q.dimension=v.key) AS score FROM plugin_objects o WHERE collection='keys' ORDER BY score DESC LIMIT 1";
    let second = Fixture::new("second");
    second.replay(first.export().await).await;
    let other = second.open("objects").await;
    for (vector, expected) in [("[1.0,0.0]", "source"), ("[0.0,1.0]", "other")] {
        let params = json!([{"kind":"text","value":vector}]);
        let rows = first.call(json!({"op":"query","handle":handle,"statement":{"sql":sql,"params":params}})).await.unwrap();
        assert_eq!(rows[0]["values"][0]["value"], expected);
        assert_eq!(rows[0]["values"][1]["value"], 1.0);
        assert_eq!(rows, second.call(json!({"op":"query","handle":other,"statement":{"sql":sql,"params":params}})).await.unwrap());
    }
    for statement in [
        "SELECT * FROM _operit_log",
        "DELETE FROM plugin_objects",
        "SELECT * FROM sqlite_master",
        "WITH hidden AS (SELECT * FROM _operit_log) SELECT * FROM hidden",
        "WITH hidden AS (SELECT * FROM sqlite_master) SELECT * FROM hidden",
        "WITH keys AS (SELECT key FROM plugin_objects) DELETE FROM plugin_objects WHERE key IN (SELECT key FROM keys)",
    ] {
        assert!(first.call(json!({"op":"query","handle":handle,"statement":{"sql":statement,"params":[]}})).await.is_err());
    }
    first.dispose(); second.dispose();
}

/// Rejects a source write when related owner metadata changed while the caller awaited a provider.
#[tokio::test]
async fn object_record_guards_are_checked_before_source_publication() {
    let f = Fixture::new("first");
    let handle = f.open("objects").await;
    f.call(json!({"op":"commit","handle":handle,"mutations":[put("owner",json!({"model":"old"}))]})).await.unwrap();
    let version = f.get(&handle,"owner").await["version"].clone();
    f.call(json!({"op":"commit","handle":handle,"mutations":[put("owner",json!({"model":"new"}))]})).await.unwrap();
    assert!(f.call(json!({"op":"commit","handle":handle,"mutations":[put("source",json!({"vector":[1.0]}))],"guards":[{"collection":"keys","key":"owner","expectedVersion":version}]})).await.is_err());
    assert!(f.get(&handle,"source").await.is_null());
    let current = f.get(&handle,"owner").await;
    f.call(json!({"op":"commit","handle":handle,"mutations":[put("source",json!({"vector":[1.0]}))],"guards":[{"collection":"keys","key":"owner","expectedVersion":current["version"]}]})).await.unwrap();
    assert_eq!(f.get(&handle,"owner").await,current);
    f.dispose();
}

/// Changes are snapshot pages shared across handles; rejected transactions publish no identities.
#[tokio::test]
async fn object_change_pages_include_other_handles_deletions_and_rollback() {
    let f = Fixture::new("first");
    let reader = f.open("objects").await;
    let writer = f.open("objects").await;
    let initial = f.call(json!({"op":"changes","handle":reader,"after":null,"limit":2})).await.unwrap();
    assert_eq!(initial["changes"], json!([]));
    f.call(json!({"op":"commit","handle":writer,"mutations":[put("a",json!({"vector":[1,0]})),put("b",json!(null))]})).await.unwrap();
    let mut cursor = initial["cursor"].clone();
    let mut found = std::collections::BTreeMap::new();
    loop {
        let page = f.call(json!({"op":"changes","handle":reader,"after":cursor,"limit":2})).await.unwrap();
        assert_eq!(page["reset"], false);
        for change in page["changes"].as_array().unwrap() { found.insert(change["key"].as_str().unwrap().to_string(), change["entry"].clone()); }
        cursor = page["cursor"].clone();
        if page["hasMore"] == false { break; }
    }
    assert_eq!(found["a"]["value"], json!({"vector":[1,0]}));
    assert!(found["b"].is_object());
    assert!(found["b"]["value"].is_null());
    assert!(f.call(json!({"op":"commit","handle":writer,"mutations":[put("rolled-back",json!(1)),{"collection":"keys","key":"a","value":2,"deleted":false,"checkVersion":true,"expectedVersion":"obsolete"}]})).await.is_err());
    assert_eq!(f.call(json!({"op":"changes","handle":reader,"after":cursor,"limit":10})).await.unwrap()["changes"],json!([]));
    f.call(json!({"op":"commit","handle":writer,"mutations":[{"collection":"keys","key":"a","value":null,"deleted":true,"checkVersion":false}]})).await.unwrap();
    let deleted = f.call(json!({"op":"changes","handle":reader,"after":cursor,"limit":10})).await.unwrap();
    assert_eq!(deleted["changes"],json!([{"collection":"keys","key":"a","entry":null}]));
    assert!(f.call(json!({"op":"changes","handle":reader,"after":null,"limit":0})).await.is_err());
    assert!(f.call(json!({"op":"changes","handle":reader,"after":"broken","limit":10})).await.is_err());
    f.dispose();
}

/// An already-open reader sees synchronized transactions and synthetic merge writes.
#[tokio::test]
async fn object_change_pages_include_sync_and_merged_identities() {
    let first = Fixture::new("first");
    let source = open_object_merge_fixture(&first).await;
    seed_object_card(&first, &source, "card-a", "same", "identical").await;
    let second = Fixture::new("second");
    let reader = open_object_merge_fixture(&second).await;
    seed_object_card(&second, &reader, "card-z", "same", "identical").await;
    let before = second.call(json!({"op":"changes","handle":reader,"after":null,"limit":1000})).await.unwrap();
    second.replay(first.export().await).await;
    let page = second.call(json!({"op":"changes","handle":reader,"after":before["cursor"],"limit":1000})).await.unwrap();
    assert_eq!(page["reset"],false);
    let changes = page["changes"].as_array().unwrap();
    assert!(changes.iter().any(|change| change["key"] == "card-a" && change["entry"].is_object()));
    assert!(changes.iter().any(|change| change["key"] == "card-z" && change["entry"].is_null()));
    first.dispose(); second.dispose();
}

/// A recreated database and a consumer falling behind bounded retention require a fresh snapshot.
#[tokio::test]
async fn object_change_pages_reset_for_foreign_and_trimmed_cursors() {
    use operit_host_api::RuntimeSqliteHost;
    let f = Fixture::new("first");
    let handle = f.open("objects").await;
    let initial = f.call(json!({"op":"changes","handle":handle,"after":null,"limit":10})).await.unwrap();
    let foreign = f.call(json!({"op":"changes","handle":handle,"after":"foreign#0","limit":10})).await.unwrap();
    assert_eq!(foreign["reset"],true);
    // Feed a real transaction through the production triggers without 66k bridge round trips.
    let mut connection = f.host.openSqliteDatabase(&f.path).unwrap();
    connection.executeBatch("BEGIN; WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<66560) INSERT INTO _operit_changes(collection,key) SELECT 'keys',CAST(i AS TEXT) FROM n; COMMIT;").unwrap();
    drop(connection);
    let page = f.call(json!({"op":"changes","handle":handle,"after":initial["cursor"],"limit":10})).await.unwrap();
    assert_eq!(page["reset"],true);
    assert_eq!(page["changes"],json!([]));
    f.dispose();
}

/// A correction carries per-record versions: an older independent row remains applicable after restart.
#[tokio::test]
async fn snapshot_correction_preserves_plugin_scope_versions_and_uncovered_late_rows() {
    let author = Fixture::new("author");
    let handle = author.open("objects").await;
    author.call(json!({"op":"commit","handle":handle,"mutations":[put("x",json!("new"))]})).await.unwrap();
    let mut initial = author.export().await;
    for operation in &mut initial { operation.createdAt = 50; }
    let source = Fixture::new("source");
    source.replay(initial.clone()).await;
    let target = Fixture::new("target");
    let target_handle = target.open("objects").await;
    let authoritative = PluginStorage::syncSnapshot(source.host.clone(), &source.path, source.device).await.unwrap();
    assert_eq!(PluginStorage::syncCoverage(source.host.clone(), &source.path).await.unwrap(), authoritative.covered);
    let capture = PluginStorage::syncSnapshot(target.host.clone(), &target.path, target.device).await.unwrap();
    assert!(target.repair(&source, &capture.token().unwrap(), &authoritative).await.unwrap());
    assert_eq!(PluginStorage::syncCoverage(target.host.clone(), &target.path).await.unwrap(), PluginStorage::syncSnapshot(target.host.clone(), &target.path, target.device).await.unwrap().covered);
    assert_eq!(PluginStorage::syncSnapshot(target.host.clone(), &target.path, target.device).await.unwrap().data, authoritative.data);
    target.call(json!({"op":"close","handle":target_handle})).await.unwrap();

    let delayed = Fixture::new("delayed");
    let delayed_handle = delayed.open("objects").await;
    delayed.call(json!({"op":"commit","handle":delayed_handle,"mutations":[put("x",json!("old")),put("y",json!("independent"))]})).await.unwrap();
    let mut late = delayed.export().await;
    for operation in &mut late { operation.createdAt = 40; }
    let reopened = Arc::new(NativeRuntimeStorageHost::new(target.root.join("runtime"), target.root.join("workspaces")));
    for operation in &late {
        PluginStorage::applyOperation(reopened.clone(), reopened.clone(), operation.clone(), &Default::default()).await.unwrap();
        PluginStorage::applyOperation(reopened.clone(), reopened.clone(), operation.clone(), &Default::default()).await.unwrap();
    }
    let target_handle = target.open("objects").await;
    assert_eq!(target.get(&target_handle,"x").await["value"], "new");
    assert_eq!(target.get(&target_handle,"y").await["value"], "independent");
    source.replay(late.clone()).await;
    assert_eq!(PluginStorage::syncSnapshot(reopened, &target.path, target.device).await.unwrap().data,
        PluginStorage::syncSnapshot(source.host.clone(), &source.path, source.device).await.unwrap().data);
    drop((authoritative, capture));
    author.dispose();source.dispose();target.dispose();delayed.dispose();
}

#[tokio::test]
async fn same_author_sql_changes_follow_sequence_when_its_clock_moves_backwards() {
    let source = Fixture::new("author");
    let handle = source.open("objects").await;
    let mut operations = Vec::new();
    for value in ["first","second"] {
        source.call(json!({"op":"commit","handle":handle,"mutations":[put("x",json!(value))]})).await.unwrap();
        operations.push(source.export().await.pop().unwrap());
    }
    assert_eq!(operations.len(),2);
    operations[0].createdAt = 50;
    operations[1].createdAt = 10;
    for reverse in [false,true] {
        let target = Fixture::new("target");
        let handle = target.open("objects").await;
        if reverse { target.replay(operations.iter().rev().cloned().collect()).await; }
        else { target.replay(operations.clone()).await; }
        assert_eq!(target.get(&handle,"x").await["value"],"second");
        target.dispose();
    }
    source.dispose();
}

/// Complete recovery replaces absent, extra-table and incompatible-column schemas and forwards the same baseline.
#[tokio::test]
async fn complete_file_correction_restores_plugin_schema_and_history() {
    for (kind, populated) in [("objects", false), ("sqlite", false), ("sqlite", true)] {
        for existing in ["absent", "empty", "extra", "columns"] {
            let source = Fixture::new("source"); let handle = source.open(kind).await;
            assert!(source.export().await.is_empty());
            if populated {
                let mut initial = table(); initial["columns"].as_array_mut().unwrap().pop();
                source.call(json!({"op":"define_table","handle":handle,"table":initial})).await.unwrap();
                let mut interleaved = table(); interleaved["columns"].as_array_mut().unwrap().swap(1, 2);
                source.call(json!({"op":"define_table","handle":handle,"table":interleaved})).await.unwrap();
                source.call(json!({"op":"execute","handle":handle,"statement":{"sql":"INSERT INTO records VALUES('one',9,X'00ff')","params":[]}})).await.unwrap();
            }
            let target = Fixture::new("target");
            if existing != "absent" {
                let handle = target.open(kind).await;
                if kind == "sqlite" && existing != "empty" {
                    let mut old = table(); old["columns"].as_array_mut().unwrap().pop();
                    target.call(json!({"op":"define_table","handle":handle,"table":old})).await.unwrap();
                    if existing == "extra" {
                        old["name"] = json!("extra");
                        target.call(json!({"op":"define_table","handle":handle,"table":old})).await.unwrap();
                    }
                }
            }
            let file = PluginStorage::syncSnapshot(source.host.clone(), &source.path, source.device).await.unwrap();
            let history = target.export().await;
            let capture = if existing != "absent" { PluginStorage::syncSnapshot(target.host.clone(), &target.path, target.device).await.unwrap().token().unwrap() } else { String::new() };
            assert!(!target.repair(&source, "stale token", &file).await.unwrap());
            if existing != "absent" { assert_eq!(PluginStorage::syncSnapshot(target.host.clone(), &target.path, target.device).await.unwrap().token().unwrap(), capture); }
            if populated && existing == "extra" {
                let definition = PluginStorage::snapshotDefinition(target.host.clone(), &target.path).await.unwrap();
                let store = SqliteStore::openWithHost(target.host.clone(), &target.path).unwrap();
                store.executeBatch("CREATE TRIGGER stop_retirement BEFORE UPDATE OF retired ON _operit_compacted BEGIN SELECT RAISE(ABORT,'injected retirement failure'); END").await.unwrap();
                assert!(target.repair(&source, &capture, &file).await.is_err());
                assert_eq!(PluginStorage::syncSnapshot(target.host.clone(), &target.path, target.device).await.unwrap().token().unwrap(), capture);
                assert_eq!(PluginStorage::snapshotDefinition(target.host.clone(), &target.path).await.unwrap(), definition);
                assert_eq!(target.export().await, history);
                store.executeBatch("DROP TRIGGER stop_retirement; UPDATE _operit_log SET payload='{invalid'").await.unwrap();
            }
            assert!(target.repair(&source, &capture, &file).await.unwrap());
            assert!(!target.repair(&source, &capture, &file).await.unwrap());
            assert_eq!(PluginStorage::syncSnapshot(target.host.clone(), &target.path, target.device).await.unwrap().data, file.data);
            let initialized = target.export().await; assert_eq!(initialized.len(), 1);
            assert_eq!(operit_store::Transaction::compaction::Initialization::decode(&initialized[0]).unwrap().unwrap().definition,
                Some(PluginStorage::snapshotDefinition(source.host.clone(), &source.path).await.unwrap()));
            let offline = Fixture::new("offline"); offline.replay(history).await; offline.replay(initialized).await;
            offline.replay(source.export().await).await; target.replay(source.export().await).await;
            assert_eq!(PluginStorage::syncSnapshot(offline.host.clone(), &offline.path, offline.device).await.unwrap().data, file.data);
            drop(file);
            source.dispose(); target.dispose(); offline.dispose();
        }
    }
}

/// Corruption remains capturable for CAS, selects an intact source, and restores without opening a plugin session.
#[tokio::test]
async fn damaged_plugin_structures_accept_complete_correction_and_forward_the_baseline() {
    for damage in ["missing-internal", "missing-business", "missing-declarations", "wrong-internal", "wrong-business", "invalid-declaration", "invalid-initialization"] {
        let source = Fixture::new("source"); let handle = source.open("sqlite").await;
        source.call(json!({"op":"define_table","handle":handle,"table":table()})).await.unwrap();
        source.call(json!({"op":"execute","handle":handle,"statement":{"sql":"INSERT INTO records VALUES('one',9,X'00ff')","params":[]}})).await.unwrap();
        let target = Fixture::new("target"); target.replay(source.export().await).await;
        if damage == "invalid-initialization" {
            let file = PluginStorage::syncSnapshot(source.host.clone(), &source.path, source.device).await.unwrap();
            let capture = PluginStorage::syncSnapshot(target.host.clone(), &target.path, target.device).await.unwrap();
            assert!(target.repair(&source, &capture.token().unwrap(), &file).await.unwrap());
        }
        let store = SqliteStore::openWithHost(target.host.clone(), &target.path).unwrap();
        store.executeBatch(match damage {
            "missing-internal" => "DROP TABLE _operit_merge_map; DROP TABLE _operit_merge_names",
            "missing-business" => "DROP TABLE records",
            "missing-declarations" => "DROP TABLE _operit_tables",
            "wrong-internal" => "DROP TABLE _operit_merge_map; CREATE TABLE _operit_merge_map(broken TEXT)",
            "wrong-business" => "DROP TABLE records; CREATE TABLE records(id TEXT PRIMARY KEY)",
            "invalid-declaration" => "UPDATE _operit_tables SET definition='{invalid'",
            "invalid-initialization" => "UPDATE _operit_transaction_initialization SET original='{invalid'",
            _ => unreachable!(),
        }).await.unwrap();
        let capture = PluginStorage::syncSnapshot(target.host.clone(), &target.path, target.device).await.unwrap();
        assert_eq!(PluginStorage::snapshotContentSummary(&capture).is_err(), !matches!(damage,"missing-internal"|"invalid-initialization"), "{damage}");
        assert_eq!(capture.manifest().unwrap().damaged, damage == "invalid-initialization");
        let file = PluginStorage::syncSnapshot(source.host.clone(), &source.path, source.device).await.unwrap();
        assert!(!target.repair(&source, "stale", &file).await.unwrap(), "{damage}");
        assert_eq!(PluginStorage::syncSnapshot(target.host.clone(), &target.path, target.device).await.unwrap(), capture);
        if damage == "missing-business" {
            let mut invalid = file.clone(); invalid.data = serde_json::from_slice(&serde_json::to_vec(&invalid.data).unwrap()).unwrap(); invalid.data.values.get_mut("records").unwrap()["columns"] = json!(["invalid"]);
            assert!(target.repair(&source, &capture.token().unwrap(), &invalid).await.is_err());
            assert_eq!(PluginStorage::syncSnapshot(target.host.clone(), &target.path, target.device).await.unwrap(), capture);
        }
        assert!(target.repair(&source, &capture.token().unwrap(), &file).await.unwrap(), "{damage}");
        let restored = PluginStorage::syncSnapshot(target.host.clone(), &target.path, target.device).await.unwrap();
        assert_eq!(restored.data, file.data, "{damage}");
        assert!(PluginStorage::snapshotContentSummary(&restored).is_ok());
        let offline = Fixture::new("offline"); offline.replay(target.export().await).await;
        assert_eq!(PluginStorage::syncSnapshot(offline.host.clone(), &offline.path, offline.device).await.unwrap().data, file.data);
        drop((store, capture, file, restored)); source.dispose(); target.dispose(); offline.dispose();
    }
}

#[tokio::test]
async fn covered_character_history_cannot_rekey_the_copied_file_through_merge_rules() {
    let old = Fixture::new("old");
    let handle = open_object_merge_fixture(&old).await;
    seed_object_card(&old, &handle, "a", "Persona", "same content").await;
    let covered = old.export().await;
    let source = Fixture::new("source");
    let handle = open_object_merge_fixture(&source).await;
    seed_object_card(&source, &handle, "z", "Persona", "same content").await;
    let mut file = PluginStorage::syncSnapshot(source.host.clone(), &source.path, source.device).await.unwrap();
    file.covered.extend(covered.iter().map(|op|op.opId.clone()));
    let target = Fixture::new("target");
    assert!(target.repair(&source, "", &file).await.unwrap());
    target.replay(covered.clone()).await;
    assert_eq!(PluginStorage::syncSnapshot(target.host.clone(), &target.path, target.device).await.unwrap().data, file.data);
    drop(file);
    old.dispose(); source.dispose(); target.dispose();
}

/// Receiving an unchanged identity records a local self mapping, not a changed business file.
#[tokio::test]
async fn incremental_object_merge_bookkeeping_does_not_require_a_full_snapshot() {
    let source = Fixture::new("digest-source");
    let handle = open_object_merge_fixture(&source).await;
    seed_object_card(&source, &handle, "same-card", "Card", "same content").await;
    let target = Fixture::new("digest-target");
    target.replay(source.export().await).await;
    let mut a = PluginStorage::syncSnapshot(source.host.clone(), &source.path, source.device).await.unwrap();
    let mut b = PluginStorage::syncSnapshot(target.host.clone(), &target.path, target.device).await.unwrap();
    a.data=serde_json::from_slice(&serde_json::to_vec(&a.data).unwrap()).unwrap();
    b.data=serde_json::from_slice(&serde_json::to_vec(&b.data).unwrap()).unwrap();
    assert_eq!(a.data.revision, b.data.revision);
    assert_ne!(a.data.values["_operit_merge_map"], b.data.values["_operit_merge_map"]);
    assert_eq!(PluginStorage::snapshotContentSummary(&a).unwrap(), PluginStorage::snapshotContentSummary(&b).unwrap());
    let mut local_cas = b.clone();
    let values = local_cas.data.values.get_mut("_operit_values").unwrap();
    let version = values["columns"].as_array().unwrap().iter().position(|column| column == "version").unwrap();
    values["rows"][0][version] = json!({"Text":"another-local-cas-token"});
    assert_eq!(PluginStorage::snapshotContentSummary(&a).unwrap(), PluginStorage::snapshotContentSummary(&local_cas).unwrap());
    assert_ne!(b.token().unwrap(), local_cas.token().unwrap());
    // Two peers holding identical records still record different last writers; that is not content drift.
    let mut last_writer = b.clone();
    let versions = last_writer.data.values.get_mut("_operit_versions").unwrap();
    let columns = versions["columns"].as_array().unwrap().clone();
    let created = columns.iter().position(|column| column == "created_at").unwrap();
    let origin = columns.iter().position(|column| column == "origin").unwrap();
    let sequence = columns.iter().position(|column| column == "sequence").unwrap();
    assert!(!versions["rows"].as_array().unwrap().is_empty());
    for row in versions["rows"].as_array_mut().unwrap() {
        row[created] = json!({"Integer": 1795317000000i64});
        row[origin] = json!({"Text": "another-device-storage-origin"});
        row[sequence] = json!({"Integer": 424242i64});
    }
    assert_eq!(PluginStorage::snapshotContentSummary(&a).unwrap(), PluginStorage::snapshotContentSummary(&last_writer).unwrap());
    assert_ne!(b.token().unwrap(), last_writer.token().unwrap());
    // The covered identities themselves remain comparable: a differing record set is real drift.
    let mut fewer = b.clone();
    let versions = fewer.data.values.get_mut("_operit_versions").unwrap();
    versions["rows"].as_array_mut().unwrap().pop();
    assert_ne!(PluginStorage::snapshotContentSummary(&a).unwrap(), PluginStorage::snapshotContentSummary(&fewer).unwrap());
    let map = local_cas.data.values.get_mut("_operit_merge_map").unwrap();
    let canonical = map["columns"].as_array().unwrap().iter().position(|column| column == "canonical_key").unwrap();
    map["rows"][0][canonical] = json!({"Text":"different-canonical-card"});
    assert_ne!(PluginStorage::snapshotContentSummary(&a).unwrap(), PluginStorage::snapshotContentSummary(&local_cas).unwrap());
    let mut changed = b.clone();
    let values = changed.data.values.get_mut("_operit_values").unwrap();
    let value = values["columns"].as_array().unwrap().iter().position(|column| column == "value").unwrap();
    values["rows"][0][value] = json!({"Text":"changed business content"});
    assert_ne!(PluginStorage::snapshotContentSummary(&a).unwrap(), PluginStorage::snapshotContentSummary(&changed).unwrap());
    source.dispose(); target.dispose();
}

/// Merge aliases describe one equivalence graph; spelling it at a different depth is not content drift.
#[tokio::test]
async fn merge_alias_chain_depth_is_not_business_content() {
    let fixture = Fixture::new("alias-closure");
    let index = PluginStorage::SyncIndex::subscribe(&(fixture.host.clone() as Arc<dyn operit_host_api::RuntimeSqliteHost>));
    let _handle = open_object_merge_fixture(&fixture).await;
    let store = SqliteStore::openWithHost(fixture.host.clone(), &fixture.path).unwrap();
    let text = |value: &str| operit_host_api::SqliteValue::Text(value.to_owned());
    // Returns both summary paths: the stored one streams from disk, the decoded one compares values,
    // so a rule that only holds in one of them cannot pass unnoticed.
    let summary = async |rows: &[(&str, &str, &str)]| {
        store.executeBatch("DELETE FROM _operit_merge_map").await.unwrap();
        for (origin, (collection, remote, canonical)) in rows.iter().enumerate() {
            store.execute("INSERT INTO _operit_merge_map VALUES(?1,?2,?3,?4)",
                vec![text(collection), text(&origin.to_string()), text(remote), text(canonical)]).await.unwrap();
        }
        let snapshot = PluginStorage::syncSnapshot(fixture.host.clone(), &fixture.path, fixture.device).await.unwrap();
        let mut decoded = snapshot.clone();
        decoded.data = serde_json::from_slice(&serde_json::to_vec(&decoded.data).unwrap()).unwrap();
        let content = PluginStorage::snapshotContentSummary(&snapshot).unwrap();
        assert_eq!(content, PluginStorage::snapshotContentSummary(&decoded).unwrap());
        let indexed = PluginStorage::syncManifest(fixture.host.clone(), &fixture.path, fixture.device).await.unwrap();
        assert_eq!((&indexed.digest, indexed.contentBytes), (&content.0, content.1));
        assert_eq!(indexed.token, snapshot.token().unwrap());
        content
    };
    // One peer rewrites `x -> b -> z` into `x -> z`; another re-declares `x -> b`. Both mean the same.
    assert_eq!(summary(&[("cards", "x", "b"), ("cards", "b", "z")]).await,
        summary(&[("cards", "x", "z"), ("cards", "b", "z")]).await);
    // A preference alias qualifies its source with the declaring file; the chain still follows.
    assert_eq!(
        summary(&[("_preference_aliases", "cards.preferences.json\u{1f}x", "b"),
            ("_preference_aliases", "cards.preferences.json\u{1f}b", "z")]).await,
        summary(&[("_preference_aliases", "cards.preferences.json\u{1f}x", "z"),
            ("_preference_aliases", "cards.preferences.json\u{1f}b", "z")]).await);
    // Names from different files are not one equivalence space, so their chains never join.
    assert_ne!(
        summary(&[("_preference_aliases", "cards.preferences.json\u{1f}x", "b"),
            ("_preference_aliases", "chats.preferences.json\u{1f}b", "z")]).await,
        summary(&[("_preference_aliases", "cards.preferences.json\u{1f}x", "z"),
            ("_preference_aliases", "cards.preferences.json\u{1f}b", "z")]).await);
    // The same depth with a different surviving identity is still an identity disagreement.
    assert_ne!(summary(&[("cards", "x", "z"), ("cards", "b", "z")]).await,
        summary(&[("cards", "x", "y"), ("cards", "b", "z")]).await);
    // An unresolvable chain keeps its recorded targets instead of inventing a closure.
    assert_ne!(summary(&[("cards", "x", "z"), ("cards", "b", "z")]).await,
        summary(&[("cards", "x", "b"), ("cards", "b", "x")]).await);
    // Ambiguity preserves every original edge, including predecessors, in both namespaces.
    for (collection, prefix) in [("cards", ""), ("_preference_aliases", "cards.preferences.json\u{1f}")] {
        let keys = ["u", "v", "w", "x"].map(|key| format!("{prefix}{key}"));
        let ambiguous = async |parent, left, right| summary(&[(collection, &keys[0], parent), (collection, &keys[1], "x"),
            (collection, &keys[2], "x"), (collection, &keys[3], left), (collection, &keys[3], right)]).await;
        assert_ne!(ambiguous("v", "a", "b").await, ambiguous("v", "c", "d").await);
        assert_ne!(ambiguous("v", "a", "b").await, ambiguous("w", "a", "b").await);
    }
    drop(index);
    drop(store); fixture.dispose();
}

#[tokio::test]
async fn corrected_plugin_logs_collapse_on_both_peers_and_initialize_an_offline_peer() {
    let source = Fixture::new("compaction-source");
    let target = Fixture::new("compaction-target");
    let sh = source.open("objects").await; let th = target.open("objects").await;
    for i in 0..40 {
        source.call(json!({"op":"commit","handle":sh,"mutations":[put("x",json!(i))]})).await.unwrap();
    }
    let original = source.export().await;
    assert_eq!(original.len(),1);
    target.replay(original.clone()).await;
    target.call(json!({"op":"commit","handle":th,"mutations":[put("corrupt",json!(true))]})).await.unwrap();
    let a = PluginStorage::syncSnapshot(source.host.clone(),&source.path,source.device).await.unwrap();
    let b = PluginStorage::syncSnapshot(target.host.clone(),&target.path,target.device).await.unwrap();
    let mut authority = a.clone(); authority.covered.extend(b.covered.iter().cloned());
    for (f,snapshot) in [(&source,&a),(&target,&b)] {
        assert!(f.repair(&source,&snapshot.token().unwrap(),&authority).await.unwrap());
        let retained = f.export().await;
        assert_eq!(retained.len(),1);
        assert!(operit_store::Transaction::compaction::Initialization::decode(&retained[0]).unwrap().is_some());
        let store = SqliteStore::openWithHost(f.host.clone(),&f.path).unwrap();
        use operit_store::SqliteRowGet;
        assert_eq!(store.queryOne("SELECT count(*) FROM _operit_log",vec![]).await.unwrap().unwrap().get::<_,i64>(0).unwrap(),0);
    }
    assert_eq!(source.export().await,target.export().await);
    let offline = Fixture::new("compaction-offline");
    offline.replay(original.clone()).await;
    let oh = offline.open("objects").await;
    offline.call(json!({"op":"commit","handle":oh,"mutations":[put("offline",json!(true))]})).await.unwrap();
    offline.replay(source.export().await).await;
    assert_eq!(offline.get(&oh,"x").await["value"],json!(39));
    assert_eq!(offline.get(&oh,"offline").await["value"],json!(true));
    let empty = Fixture::new("compaction-empty"); empty.replay(source.export().await).await;
    assert_eq!(PluginStorage::syncSnapshot(empty.host.clone(),&empty.path,empty.device).await.unwrap().data,authority.data);
    let (receipt,errors) = PluginStorage::receipt(source.host.clone()).await.unwrap(); assert!(errors.is_empty());
    assert!(PluginStorage::operationsSince(source.host.clone(),&receipt,&[],100).await.unwrap().is_empty());
    drop((a, b, authority));
    source.dispose(); target.dispose(); offline.dispose(); empty.dispose();
}

#[tokio::test]
async fn opening_a_legacy_plugin_log_backfills_the_index_and_physically_compacts_old_payloads() {
    use operit_store::{SqliteRowGet,SqliteStore::SqliteValue};
    let f = Fixture::new("legacy-compaction"); let handle = f.open("objects").await;
    let mut originals = Vec::new();
    for i in 0..20 {
        f.call(json!({"op":"commit","handle":handle,"mutations":[put("x",json!(i))]})).await.unwrap();
        originals.push(f.export().await.pop().unwrap());
    }
    let store = SqliteStore::openWithHost(f.host.clone(),&f.path).unwrap();
    store.transaction(|tx| {
        tx.execute("DELETE FROM _operit_compaction_progress",vec![])?;
        tx.execute("DELETE FROM _operit_compaction_scopes",vec![])?;
        tx.execute("DELETE FROM _operit_compacted",vec![])?;
        for op in &originals {
            tx.execute("INSERT OR IGNORE INTO _operit_log(origin,sequence,created_at,payload,outgoing) VALUES(?1,?2,?3,?4,1)",
                vec![SqliteValue::Text(op.originDeviceId.clone()),SqliteValue::Integer(op.sequence),SqliteValue::Integer(op.createdAt),SqliteValue::Text(serde_json::to_string(&op.payload).unwrap())])?;
        }
        Ok(())
    }).await.unwrap();
    assert_eq!(store.queryOne("SELECT count(*) FROM _operit_log",vec![]).await.unwrap().unwrap().get::<_,i64>(0).unwrap(),20);
    let reopened = f.open("objects").await;
    assert_eq!(f.export().await,vec![originals.pop().unwrap()]);
    assert_eq!(store.queryOne("SELECT count(*) FROM _operit_log",vec![]).await.unwrap().unwrap().get::<_,i64>(0).unwrap(),1);
    assert_eq!(f.get(&reopened,"x").await["value"],json!(19));
    f.call(json!({"op":"commit","handle":reopened,"mutations":[put("x",json!(20))]})).await.unwrap();
    assert!(f.export().await[0].sequence > 20);
    drop(store);
    f.dispose();
}

/// A retained plugin initialization must carry the declaration and preserve the peer's new key.
#[tokio::test]
async fn transaction_retention_plugin_initialization_keeps_local_keys() {
    let source = Fixture::new("retention-source");
    let handle = source.open("objects").await;
    source.call(json!({"op":"commit","handle":handle,"mutations":[put("online",json!(1))]})).await.unwrap();
    let cutoff = source.export().await[0].createdAt;
    assert!(PluginStorage::sealExpiredTransactions(source.host.clone(), &source.path, source.device, cutoff).await.unwrap());
    let page = source.export().await;
    assert_eq!(page.len(), 1);
    assert!(page[0].isSqlInitialization());
    let peer = Fixture::new("retention-peer");
    let handle = peer.open("objects").await;
    peer.call(json!({"op":"commit","handle":handle,"mutations":[put("offline",json!(2))]})).await.unwrap();
    peer.replay(page.clone()).await;
    assert_eq!(peer.get(&handle,"online").await["value"], json!(1));
    assert_eq!(peer.get(&handle,"offline").await["value"], json!(2));
}

/// Inventory and export agree across re-seals, gaps and incompatible SQL baselines.
#[tokio::test]
async fn initialization_export_waits_for_history_the_peer_cannot_rebuild() {
    use operit_store::SyncOperationStore::SyncReceipt;
    let source = Fixture::new("init-source");
    let index = PluginStorage::SyncIndex::subscribe(&(source.host.clone() as Arc<dyn operit_host_api::RuntimeSqliteHost>));
    let handle = source.open("objects").await;
    for key in ["a","b"] {
        source.call(json!({"op":"commit","handle":handle,"mutations":[put(key,json!(1))]})).await.unwrap();
    }
    let records = source.export().await;
    assert_eq!(records.len(),2);
    let mut sparse = SyncReceipt::default();
    sparse.observe(&records[1].originDeviceId, records[1].sequence);
    let complete = PluginStorage::receipt(source.host.clone()).await.unwrap().0;
    assert!(PluginStorage::operationsSince(source.host.clone(), &complete, &[], 10).await.unwrap().is_empty());
    assert_eq!(PluginStorage::operationsSince(source.host.clone(), &sparse, &[], 10).await.unwrap(), records[..1]);
    let seal = async |f:&Fixture| {
        let snapshot = PluginStorage::syncSnapshot(f.host.clone(), &f.path, f.device).await.unwrap();
        assert!(f.repair(f, &snapshot.token().unwrap(), &snapshot).await.unwrap());
    };
    let export = async |f:&Fixture, clock:&SyncReceipt| {
        let ops = PluginStorage::operationsSince(f.host.clone(),clock,&[],100).await.unwrap();
        let (ids,errors) = PluginStorage::operationIdsSince(f.host.clone(),clock).await.unwrap();
        assert!(errors.is_empty());
        assert_eq!(ids,ops.iter().map(|op|op.opId.clone()).collect());
        ops
    };
    let peer = Fixture::new("init-peer");
    peer.replay(records.clone()).await;
    let receipt = async |f:&Fixture| PluginStorage::receipt(f.host.clone()).await.unwrap().0;
    for _ in 0..2 {
        seal(&source).await;
        assert!(export(&source,&receipt(&peer).await).await.is_empty());
    }
    let mut gap = SyncReceipt::default();
    gap.observe(&records[0].originDeviceId,records[0].sequence);
    let first = export(&source,&gap).await;
    assert_eq!(first[0].operation,"initialize");
    assert_eq!(first,export(&source,&SyncReceipt::default()).await);

    // Only the checkpoint holds a and b. A newer independent baseline cannot replay them.
    let receiver = Fixture::new("init-receiver");
    receiver.replay(first.clone()).await;
    let target = receiver.open("objects").await;
    let other = Fixture::new("init-other");
    let h = other.open("objects").await;
    other.call(json!({"op":"commit","handle":h,"mutations":[put("c",json!(3))]})).await.unwrap();
    let late = other.export().await;
    seal(&other).await;
    let second = export(&other,&receipt(&receiver).await).await;
    receiver.replay(second.clone()).await;
    assert_eq!(receiver.get(&target,"a").await["value"],json!(1));
    assert!(export(&other,&receipt(&receiver).await).await.is_empty());
    assert!(export(&source,&receipt(&receiver).await).await.is_empty());
    receiver.replay(late.clone()).await;
    assert_eq!(receiver.get(&target,"c").await["value"],json!(3));
    // Explicit correction publishes a shared baseline. Later seals need no more transfers.
    let snapshot = async |f:&Fixture| PluginStorage::syncSnapshot(f.host.clone(), &f.path, f.device).await.unwrap();
    let correction = operit_store::Transaction::compare(&snapshot(&receiver).await,&snapshot(&other).await).unwrap().unwrap();
    assert!(receiver.repair(&receiver,&correction.local_token,&correction.source).await.unwrap());
    assert!(other.repair(&receiver,&correction.remote_token,&correction.source).await.unwrap());
    assert_eq!(other.get(&h,"a").await["value"],json!(1));
    assert_eq!(other.get(&h,"c").await["value"],json!(3));
    source.replay(export(&receiver,&receipt(&source).await).await).await;
    assert_eq!(source.get(&handle,"c").await["value"],json!(3));
    seal(&other).await;
    assert!(export(&other,&receipt(&receiver).await).await.is_empty());
    assert!(export(&receiver,&receipt(&other).await).await.is_empty());
    drop(index);
    drop(correction);
    for f in [source,peer,receiver,other] { f.dispose(); }
}
