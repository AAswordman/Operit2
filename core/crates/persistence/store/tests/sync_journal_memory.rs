//! Guards the journal's working set, rather than only the size of its returned page.
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_store::SyncOperationStore::{SyncClock, SyncOperationKnowledge, SyncOperationStore, SyncReceipt, SyncOperation, SyncOperationSemantics};
use operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore;
use operit_store::Transaction::{Backend, Data, Owner, Snapshot, compaction::Initialization, kernel::{Registry, Participant}};
use std::collections::{BTreeMap, BTreeSet};
use std::alloc::{GlobalAlloc, Layout, System};
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
struct MeasuredAllocator;
fn allocated(size: usize) {
    let live = LIVE.fetch_add(size, Ordering::Relaxed) + size;
    PEAK.fetch_max(live, Ordering::Relaxed);
}
unsafe impl GlobalAlloc for MeasuredAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let pointer = System.alloc(layout);
        if !pointer.is_null() {
            allocated(layout.size());
        }
        pointer
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let pointer = System.alloc_zeroed(layout);
        if !pointer.is_null() {
            allocated(layout.size());
        }
        pointer
    }
    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
        System.dealloc(pointer, layout);
    }
    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let next = System.realloc(pointer, layout, size);
        if !next.is_null() {
            LIVE.fetch_sub(layout.size(), Ordering::Relaxed);
            allocated(size);
        }
        next
    }
}
#[global_allocator]
static ALLOCATOR: MeasuredAllocator = MeasuredAllocator;

// This binary intentionally has one test, so measurements do not include other tests.
#[tokio::test]
async fn small_pages_and_metadata_queries_do_not_materialize_or_pin_business_history() {
    operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(
        operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new(),
    ));
    token_counter_sync_does_not_retain_growing_replay_history().await;
    Box::pin(production_sync_memory_budget()).await;
    let root = std::env::temp_dir().join(format!("operit-journal-memory-{}", uuid::Uuid::new_v4()));
    let runtime = root.join("runtime");
    std::fs::create_dir_all(runtime.join("sync/operations")).unwrap();
    std::fs::write(runtime.join("sync/devices.json"), b"[\"probe\"]").unwrap();
    let host = Arc::new(NativeRuntimeStorageHost::new(
        runtime.clone(),
        root.join("workspaces"),
    ));
    let weak_host = Arc::downgrade(&host);
    let path = runtime.join("sync/operations/probe.jsonl");
    {
        let mut output = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
        let fields = (0..128)
            .map(|key| format!("\"field_{key}\":{key}"))
            .collect::<Vec<_>>()
            .join(",");
        for sequence in 1..=4096 {
            writeln!(output, "{{\"opId\":\"probe:{sequence}\",\"originDeviceId\":\"probe\",\"sequence\":{sequence},\"domain\":\"preferences\",\"entityType\":\"entry\",\"entityId\":\"entry-{sequence}\",\"operation\":\"upsert\",\"semantics\":\"entity_state\",\"payload\":{{\"storagePath\":\"runtime/data/probe.json\",\"data\":{{{fields}}}}},\"createdAt\":{sequence},\"schemaVersion\":1}}").unwrap();
        }
    }
    let bytes = std::fs::metadata(&path).unwrap().len();
    assert!(bytes > 8 * 1024 * 1024);
    let baseline = LIVE.load(Ordering::Relaxed);
    let domains = ["preferences".to_owned()];
    for mode in 0..3 {
        PEAK.store(LIVE.load(Ordering::Relaxed), Ordering::Relaxed);
        let store = SyncOperationStore::new(host.clone(), "runtime/sync");
        if mode == 0 {
            assert!(store.preferenceMergeHistory().await.unwrap().is_empty());
        } else {
            let filter = if mode == 1 { &domains[..] } else { &[] };
            let page = store
                .operationsSinceWithBudget(&SyncClock::empty(), filter, 1, 32 * 1024, |_| true).await
                .unwrap();
            assert_eq!(page.len(), 1);
            assert_eq!(page[0].sequence, 1);
        }
        let peak = PEAK.load(Ordering::Relaxed).saturating_sub(baseline);
        // The old paths use 69–123 MB on exactly this 8.6 MB fixture.
        // Leave ample room for metadata/index overhead across architectures.
        assert!(
            peak < 12 * 1024 * 1024,
            "mode={mode}: hidden history working set {peak} bytes"
        );
        drop(store);
        let retained = LIVE.load(Ordering::Relaxed).saturating_sub(baseline);
        assert!(
            retained < 256 * 1024,
            "mode={mode}: released journal pinned {retained} bytes"
        );
    }
    // Legacy replay intent must migrate/count without constructing its full Value map.
    std::fs::create_dir_all(runtime.join("received")).unwrap();
    let ledger = runtime.join("received/receive_state.json");
    {
        let mut output = std::io::BufWriter::new(std::fs::File::create(&ledger).unwrap());
        let fields = (0..128)
            .map(|key| format!("\"field_{key}\":{key}"))
            .collect::<Vec<_>>()
            .join(",");
        write!(
            output,
            "{{\"receipt\":{{\"ranges\":{{\"probe\":[[1,512]]}}}},\"pending\":{{"
        )
        .unwrap();
        for sequence in 1..=512 {
            if sequence != 1 {
                write!(output, ",").unwrap();
            }
            write!(output, "\"probe:{sequence}\":{{\"opId\":\"probe:{sequence}\",\"originDeviceId\":\"probe\",\"sequence\":{sequence},\"domain\":\"preferences\",\"entityType\":\"entry\",\"entityId\":\"entry-{sequence}\",\"operation\":\"upsert\",\"semantics\":\"entity_state\",\"payload\":{{\"data\":{{{fields}}}}},\"createdAt\":{sequence},\"schemaVersion\":1}}").unwrap();
        }
        write!(output, "}},\"fingerprints\":{{}}}}").unwrap();
    }
    let before = LIVE.load(Ordering::Relaxed);
    PEAK.store(before, Ordering::Relaxed);
    let store = SyncOperationStore::new(host.clone(), "runtime/received");
    assert_eq!(store.pendingOperationCount().await.unwrap(), 512);
    assert!(store.receipt().await.unwrap().containsSequence("probe", 512));
    assert!(PEAK.load(Ordering::Relaxed).saturating_sub(before) < 4 * 1024 * 1024);
    assert_eq!(
        store
            .operationsSinceWithBudget(&SyncClock::empty(), &[], 1, 32 * 1024, |_| true).await
            .unwrap()
            .len(),
        1
    );
    assert!(PEAK.load(Ordering::Relaxed).saturating_sub(before) < 4 * 1024 * 1024);
    drop(store);
    assert!(LIVE.load(Ordering::Relaxed).saturating_sub(before) < 256 * 1024);
    drop(host);
    assert!(
        weak_host.upgrade().is_none(),
        "the registry must not own a Host"
    );
    std::fs::remove_dir_all(root).unwrap();
}

/// Repeated real counter commits and bidirectional replication must release their replay worksets.
async fn token_counter_sync_does_not_retain_growing_replay_history() {
    use operit_store::PreferenceMerge::{applyOperations, PreferenceMergeSchema, PreferenceMergeStore};
    use operit_store::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore};

    let root = std::env::temp_dir().join(format!("operit-counter-memory-{}", uuid::Uuid::new_v4()));
    let hosts = ["phone", "server"].map(|node| Arc::new(NativeRuntimeStorageHost::new(
        root.join(node).join("runtime"), root.join(node).join("workspaces"))));
    let path = "runtime/config/preferences/api_settings.json";
    let schema = PreferenceMergeSchema { stores: vec![PreferenceMergeStore::values(path, false,
        |host, path| PreferencesDataStore::newWithStorage(host, path).withSchema(1, |_, _| Ok(())))] };
    let stores = hosts.each_ref().map(|host| (schema.stores[0].open)(host.clone(), path));
    let journals = hosts.each_ref().map(|host| SyncOperationStore::new(host.clone(), "runtime/sync"));
    let keys = ["token_input_test", "token_cached_input_test", "token_output_test"].map(stringPreferencesKey);
    // Measure the transient peak with a live suffix, before the steady-state replication check.
    let host = Arc::new(NativeRuntimeStorageHost::new(root.join("seal/runtime"), root.join("seal/workspaces")));
    let store = (schema.stores[0].open)(host.clone(), path);
    let mut cutoff = 0;
    for round in 1..=256 {
        store.edit(|values| {
            for key in &keys { values.incrementInteger(key, 1).unwrap(); }
        }).await.unwrap();
        if round == 128 { cutoff = store.syncSnapshot().await.unwrap().data.revision.unwrap().createdAt; }
    }
    let checkpoint = Initialization::from_snapshot(snapshot(path, 0)).inline_operation("preferences", false).unwrap();
    let (_, peak) = measured("preference_replay", async || {
        applyOperations(host.clone(), &schema, &[], &[checkpoint], |_, _| true).await.unwrap()
    }).await;
    assert!(peak < 1024 * 1024, "preference replay used {peak} bytes");
    let (sealed, peak) = measured("preference_retention", async || {
        operit_store::PreferenceMerge::seal_expired_transactions(host, &schema, cutoff, &BTreeSet::new()).await.unwrap()
    }).await;
    assert_eq!(sealed, 1);
    assert!(peak < 1024 * 1024, "preference retention used {peak} bytes");
    let snapshot = store.syncSnapshot().await.unwrap();
    assert_eq!(snapshot.data.additions.values().map(Vec::len).sum::<usize>(), 256 * keys.len());
    drop(snapshot);
    drop(store);
    let mut samples = Vec::new();
    let mut completed = 0;
    for target in [64, 256, 512] {
        for round in completed..target {
            for store in &stores {
                store.try_edit_result(|values| {
                    for key in &keys { values.incrementInteger(key, 1)?; }
                    Ok::<_, operit_store::PreferencesDataStore::PreferencesDataStoreError>(())
                }).await.unwrap();
            }
            if (round + 1) % 8 != 0 { continue; }
            for (source, destination) in [(0, 1), (1, 0)] {
                loop {
                    let operations = journals[source].operationsSinceWithBudget(
                        &journals[destination].receipt().await.unwrap(), &["preferences".into()],
                        32, 64 * 1024, |_| true).await.unwrap();
                    if operations.is_empty() { break; }
                    // Duplicate transport delivery must neither increase counts nor retain another workset.
                    for _ in 0..2 {
                        applyOperations(hosts[destination].clone(), &schema, &[], &operations, |_, _| true).await.unwrap();
                    }
                }
            }
        }
        completed = target;
        for (store, journal) in stores.iter().zip(&journals) {
            let values = store.data().await.unwrap();
            for key in &keys { assert_eq!(values.get(key), Some(&serde_json::json!(target * 2))); }
            assert_eq!(journal.pendingOperationCount().await.unwrap(), 0);
        }
        let live = LIVE.load(Ordering::SeqCst);
        println!("SYNC_MEMORY counter_rounds={target} live_bytes={live}");
        samples.push(live);
    }
    let growth = samples[2].saturating_sub(samples[0]);
    assert!(growth < 128 * 1024,
        "settled counter sync retained {growth} bytes of growing history: {samples:?}");
    drop(stores);
    drop(journals);
    drop(hosts);
    std::fs::remove_dir_all(root).unwrap();
}

/// Measures peak allocation while the scenario runs to completion.
async fn measured<T>(label: &str, action: impl std::ops::AsyncFnOnce() -> T) -> (T, usize) {
    let baseline = LIVE.load(Ordering::SeqCst);
    PEAK.store(baseline, Ordering::SeqCst);
    let value = action().await;
    let peak = PEAK.load(Ordering::SeqCst).saturating_sub(baseline);
    println!("SYNC_MEMORY {label} peak_bytes={peak}");
    (value, peak)
}
fn new_registry(journal: SyncOperationStore) -> Registry<'static> {
    Registry { journal, domains: BTreeSet::new(), owners: BTreeMap::new(), sources: Vec::new(), routes: BTreeMap::new(), retired: BTreeSet::new(), locate: Box::new(|op| Ok(op.entityId.clone())) }
}
fn snapshot(path: &str, bytes: usize) -> Snapshot {
    let mut data = Data::empty(Owner { backend: Backend::DataStore, path: path.into(), format: 1, layout: 1 });
    // Many bounded records reflect a large database rather than one unusually large string.
    for row in 0..bytes / 4096 { data.values.insert(format!("row-{row:08}"), serde_json::Value::String("x".repeat(4096))); }
    Snapshot { damage: None, node: "memory-probe".into(), data, covered: BTreeSet::new(), generation: 0 }
}

// One test keeps allocator measurements isolated from other test threads.
async fn production_sync_memory_budget() {
    let observe = std::env::var_os("OPERIT_SYNC_MEMORY_BASELINE").is_some();
    let mib = std::env::var("OPERIT_SYNC_PROBE_MIB").ok().and_then(|v| v.parse::<usize>().ok()).unwrap_or(32);
    let sql_mib=std::env::var("OPERIT_SYNC_SQL_PROBE_MIB").ok().and_then(|v|v.parse::<usize>().ok()).unwrap_or(mib);
    let root = std::env::temp_dir().join(format!("operit-transaction-memory-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
    let journal = SyncOperationStore::new(host.clone(), "runtime/sync");
    for sequence in 1..=64 {
        let op = SyncOperation { opId: format!("probe:{sequence}"), originDeviceId: "probe".into(), sequence, domain: "runtime_file".into(), entityType: "file".into(), entityId: format!("file-{sequence}"), operation: "upsert".into(), semantics: SyncOperationSemantics::Transaction, payload: serde_json::json!({"content":"x".repeat(512 * 1024)}), createdAt: sequence, schemaVersion: 1 };
        journal.appendOperations(&[op]).await.unwrap();
    }
    let registry = new_registry(journal.clone());
    let (page, export_peak) = measured("registry_export_32MiB", async || registry.export(&SyncReceipt::default(), &[], 512, None, async |operation| Ok(operation)).await.unwrap().0).await;
    println!("SYNC_MEMORY registry_export returned_records={}", page.len());
    drop(page);
    drop(registry);

    let files = RuntimeFileSyncStore::new(host.clone(), "runtime/sync");
    let ((wire, expected), encode_peak) = measured("initialization_export_from_snapshot", async || {
        let original = Initialization::from_snapshot(snapshot("runtime/config/preferences/memory.preferences.json", mib * 1024 * 1024)).operation("preferences", false).await.unwrap();
        let expected = operit_store::Transaction::digest(&original).unwrap();
        (files.prepareTransactionForTransport(original).await.unwrap(), expected)
    }).await;
    let reference = RuntimeFileSyncStore::requiredBlob(&wire).unwrap().unwrap();
    println!("SYNC_MEMORY initialization blob_bytes={}", reference.size);
    let (restored, decode_peak) = measured("initialization_receive", async || files.hydrateTransaction(wire).await.unwrap()).await;
    assert_eq!(operit_store::Transaction::digest(&restored).unwrap(), expected);
    drop(restored);

    // Exercise actual SQL installation, rollback, redelivery and CAS, not just transport decoding.
    let source = operit_store::SqliteStore::SqliteStore::openWithHost(host.clone(), "runtime/source.db").unwrap();
    let target = operit_store::SqliteStore::SqliteStore::openWithHost(host.clone(), "runtime/target.db").unwrap();
    for store in [&source, &target] { store.executeBatch("CREATE TABLE probe(id INTEGER PRIMARY KEY, content TEXT)").await.unwrap(); }
    source.transaction(|tx| {
        for row in 0..sql_mib * 256 { tx.execute("INSERT INTO probe VALUES(?1,?2)", vec![operit_host_api::SqliteValue::Integer(row as i64), operit_host_api::SqliteValue::Text("x".repeat(4096))])?; }
        Ok(())
    }).await.unwrap();
    let dataset = |store| operit_store::Transaction::SqlDataset { store, owner: Owner { backend: Backend::Sql,
        path: operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH.into(), format: 1, layout: 1 }, node: "probe".into(), tables: &["probe"],
        revisions: "SELECT CAST(id AS TEXT),0,'probe',id FROM probe", cleanup: "", migrations: &[], restore_schema: None };
    println!("SYNC_MEMORY sql_fixture_mib={sql_mib}");
    let ((wire, source_digest), snapshot_peak) = measured("sql_initialization_export_from_database", async || {
        let source_data = dataset(&source).snapshot().await.unwrap();
        let digest = operit_store::Transaction::digest(&source_data.data).unwrap();
        let operation = Initialization::from_snapshot(&source_data).operation("chat", false).await.unwrap();
        drop(source_data);
        (files.prepareTransactionForTransport(operation).await.unwrap(), digest)
    }).await;
    println!("SYNC_MEMORY sql_blob_bytes={}",RuntimeFileSyncStore::requiredBlob(&wire).unwrap().unwrap().size);
    let sql_owner = dataset(&target);
    let empty = sql_owner.snapshot().await.unwrap();
    let (_, apply_peak) = measured("sql_initialization_receive_from_blob", async || {
        let sql_op = files.hydrateTransaction(wire).await.unwrap();
        assert!(sql_owner.receive_initialization(&sql_op, |_,_| Err(operit_store::SqliteStore::SqliteStoreError::Message("injected rollback".into()))).await.is_err());
        assert_eq!(sql_owner.snapshot().await.unwrap(), empty);
        assert!(sql_owner.receive_initialization(&sql_op, |_,_| Ok(())).await.unwrap());
        assert!(!sql_owner.receive_initialization(&sql_op, |_,_| Ok(())).await.unwrap());
    }).await;
    let (_, verify_peak) = measured("sql_initialization_verify_and_stale_cas", async || {
        let installed = sql_owner.snapshot().await.unwrap();
        assert_eq!(operit_store::Transaction::digest(&installed.data).unwrap(), source_digest);
        assert!(!sql_owner.repair(&empty.token().unwrap(), &installed).await.unwrap());
    }).await;
    drop(empty); drop(source); drop(target);

    let mut registry = new_registry(journal);
    for owner in 0..16 {
        let path = format!("runtime/config/preferences/probe-{owner}.json");
        let source = path.clone();
        let manifest_source = path.clone();
        registry.register(Participant { path, prepare: Box::new(async ||Ok(())), validate:None,
            apply: Box::new(async |_: &[SyncOperation], _: &BTreeMap<String, String>| Ok(BTreeMap::new())), project: None,
            snapshot:Some(Box::new(async move || Ok(snapshot(&source, 2 * 1024 * 1024)))),
            manifest:Some(Box::new(async move || snapshot(&manifest_source, 2 * 1024 * 1024).manifest())),
            definition:None, coverage:Box::new(async ||Ok(BTreeSet::new())), content_summary:Snapshot::content_summary, repair:None }).unwrap();
    }
    let ((manifests, _, errors), manifest_peak) = measured("sixteen_2MiB_manifests", async || registry.manifests().await.unwrap()).await;
    assert_eq!(manifests.len(), 16); assert!(errors.is_empty());
    if !observe {
        assert!(export_peak < 16 * 1024 * 1024, "export materialized hidden pages: {export_peak}");
        assert!(manifest_peak < 8 * 1024 * 1024, "manifests retained other owners: {manifest_peak}");
    }
    drop(registry); drop(files); drop(host);
    std::fs::remove_dir_all(root).unwrap();
    // A constant ceiling: increasing the fixture must never increase the permitted working set.
    // These Rust-only peaks can prove failure; passing also requires native/RSS measurements.
    if !observe {
        for (stage, peak) in [("source initialization", encode_peak), ("hydrate", decode_peak),
            ("SQL export", snapshot_peak), ("SQL receive", apply_peak), ("SQL verify", verify_peak)] {
            assert!(peak <= 64 * 1024 * 1024, "{stage}: preferences={mib} MiB SQL={sql_mib} MiB exceeded the fixed 64 MiB sync budget: {peak} bytes");
        }
    }
}
