//! Divergent re-sealed initializations of one shared SQL database must converge
//! instead of deadlocking synchronization with conflicting immutable operations.
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_store::SqliteRowGet;
use operit_store::SyncOperationStore::{SyncOperation, SyncOperationStore};
use operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore;
use operit_store::Transaction::{Backend, Data, Owner, Snapshot, compaction::Initialization};
use std::collections::BTreeSet;
use std::sync::Arc;

async fn stored_initialization(store: &operit_store::SqliteStore::SqliteStore) -> SyncOperation {
    let row = store
        .queryOne(
            "SELECT original FROM _operit_transaction_initialization WHERE id=1",
            vec![],
        ).await
        .unwrap()
        .expect("replica has no initialization");
    serde_json::from_str(&row.get::<_, String>(0).unwrap()).unwrap()
}

async fn initialization_id(store: &operit_store::SqliteStore::SqliteStore) -> Option<String> {
    store
        .queryOne(
            "SELECT operation_id FROM _operit_transaction_initialization WHERE id=1",
            vec![],
        ).await
        .unwrap()
        .map(|row| row.get::<_, String>(0).unwrap())
}

fn dataset<'a>(
    store: &'a operit_store::SqliteStore::SqliteStore,
    node: &str,
    owner: Owner,
) -> operit_store::Transaction::SqlDataset<'a> {
    operit_store::Transaction::SqlDataset {
        store,
        owner,
        node: node.into(),
        tables: &["probe"],
        revisions: "SELECT CAST(id AS TEXT),id,'probe',id FROM probe",
        cleanup: "",
        migrations: &[], restore_schema: None,
    }
}

async fn open_replica(
    host: &Arc<NativeRuntimeStorageHost>,
    path: &str,
    rows: i64,
) -> operit_store::SqliteStore::SqliteStore {
    let store = operit_store::SqliteStore::SqliteStore::openWithHost(host.clone(), path).unwrap();
    store
        .executeBatch("CREATE TABLE IF NOT EXISTS probe(id INTEGER PRIMARY KEY, content TEXT)").await
        .unwrap();
    store
        .transaction(|tx| {
            for row in 0..rows {
                tx.execute(
                    "INSERT INTO probe VALUES(?1,?2)",
                    vec![
                        operit_host_api::SqliteValue::Integer(row),
                        operit_host_api::SqliteValue::Text("x".repeat(2048)),
                    ],
                )?;
            }
            Ok(())
        }).await
        .unwrap();
    store
}

/// A snapshot whose serialized initialization exceeds the inline transport budget
/// so the operation travels as a verified content-addressed blob.
fn large_snapshot(path: &str, bytes: usize) -> Snapshot {
    let mut data = Data::empty(Owner { backend: Backend::DataStore, path: path.into(), format: 1, layout: 1 });
    for row in 0..bytes / 4096 { data.values.insert(format!("row-{row:08}"), serde_json::Value::String("x".repeat(4096))); }
    Snapshot { damage: None, node: "memory-probe".into(), data, covered: BTreeSet::new(), generation: 0 }
}

/// Arbitrary SQL owners use ordered steps; missing steps and failed conversions leave no partial commit.
#[tokio::test]
async fn sql_format_migrations_chain_without_rewriting_the_original() {
    use operit_store::Transaction::SqlMigration;
    let root = std::env::temp_dir().join(format!("operit-format-chain-{}", uuid::Uuid::new_v4()));
    let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
    let owner = Owner { backend: Backend::Sql, path: "runtime/probe.sqlite".into(), format: 1, layout: 1 };
    let old = open_replica(&host, &owner.path, 1).await;
    old.executeBatch("ALTER TABLE probe RENAME TO rows").await.unwrap();
    let mut previous = dataset(&old, "old", owner.clone());
    previous.tables = &["rows"];
    previous.revisions = "SELECT CAST(id AS TEXT),id,'probe',id FROM rows";
    let original = Initialization::from_snapshot(previous.snapshot().await.unwrap()).operation("plugin_storage", false).await.unwrap();
    let new = open_replica(&host, "runtime/new.sqlite", 0).await;
    new.executeBatch("ALTER TABLE probe RENAME TO rows; ALTER TABLE rows RENAME COLUMN content TO body; ALTER TABLE rows ADD COLUMN size INTEGER").await.unwrap();
    let steps = [
        SqlMigration { from: 1, apply: |tx| tx.execute("ALTER TABLE rows RENAME COLUMN content TO body", vec![]).map(|_| ()) },
        SqlMigration { from: 2, apply: |tx| { tx.execute("ALTER TABLE rows ADD COLUMN size INTEGER", vec![])?; tx.execute("UPDATE rows SET size=length(body)", vec![])?; Ok(()) } },
    ];
    let mut current = dataset(&new, "new", Owner { format: 3, ..owner });
    current.tables = previous.tables;
    current.revisions = previous.revisions;
    current.migrations = &steps[..1];
    assert!(current.receive_initialization(&original, |_, _| Ok(())).await.unwrap_err().starts_with("Missing SQL format migration from 2"));
    assert_eq!(new.queryScalar::<i64>("SELECT COUNT(*) FROM rows", vec![]).await.unwrap(), 0);
    let failed = [SqlMigration { from: 1, apply: steps[0].apply }, SqlMigration { from: 2, apply: |tx| {
        tx.execute("ALTER TABLE rows ADD COLUMN size INTEGER", vec![])?;
        Err(operit_store::SqliteStore::SqliteStoreError::Message("conversion failed".into()))
    } }];
    current.migrations = &failed;
    assert_eq!(current.receive_initialization(&original, |_, _| Ok(())).await.unwrap_err(), "conversion failed");
    current.migrations = &steps;
    assert!(current.receive_initialization(&original, |_, _| Ok(())).await.unwrap());
    assert_eq!(new.queryScalar::<i64>("SELECT size FROM rows", vec![]).await.unwrap(), 2048);
    assert_eq!(stored_initialization(&new).await, original);
    assert!(!current.manifest(|_| Ok(())).await.unwrap().damaged);
    new.executeBatch("UPDATE _operit_initialization_metadata SET data=json_set(data,'$.owner.format',1)").await.unwrap();
    assert!(!current.manifest(|_| Ok(())).await.unwrap().damaged);
    current.migrations = &steps[..1];
    assert!(current.manifest(|_| Ok(())).await.unwrap().damaged);
    current.migrations = &steps;
    assert!(!current.receive_initialization(&original, |_, _| Ok(())).await.unwrap());
    assert_eq!(stored_initialization(&new).await, original);
}

/// A blob-transported initialization must complete its journal reception under the
/// same content-hash fingerprint it was received with, whatever form is handed back.
#[tokio::test]
async fn blob_transport_initializations_complete_under_their_reception_fingerprint() {
    let root = std::env::temp_dir().join(format!("operit-init-blob-complete-{}", uuid::Uuid::new_v4()));
    let runtime = root.join("runtime");
    std::fs::create_dir_all(runtime.join("sync/operations")).unwrap();
    let host = Arc::new(NativeRuntimeStorageHost::new(runtime, root.join("workspaces")));
    let files = RuntimeFileSyncStore::new(host.clone(), "runtime/sync");
    let journal = SyncOperationStore::new(host.clone(), "runtime/sync");

    let original = Initialization::from_snapshot(&large_snapshot("runtime/config/preferences/demo.json", 96 * 1024))
        .operation("plugin_storage", false).await.unwrap();
    let wire = files.prepareTransactionForTransport(original).await.unwrap();
    assert!(
        RuntimeFileSyncStore::requiredBlob(&wire).unwrap().is_some(),
        "fixture must exercise the blob transport form"
    );

    // Production receives the hydrated operation and later completes the stored wire form.
    journal.receiveOperations(&[files.hydrateTransaction(wire.clone()).await.unwrap()]).await.unwrap();
    journal.completeOperations(std::slice::from_ref(&wire)).await.unwrap();
    assert!(
        journal.pendingOperations().await.unwrap().is_empty(),
        "completed initialization must leave the pending set"
    );

    // Repeated delivery of the same immutable operation stays conflict-free.
    journal.receiveOperations(&[files.hydrateTransaction(wire.clone()).await.unwrap()]).await.unwrap();
    journal.completeOperations(std::slice::from_ref(&wire)).await.unwrap();
    assert!(journal.pendingOperations().await.unwrap().is_empty());
}

/// Reuse rows across independent storage roots without inheriting the receiver's history.
#[tokio::test]
async fn sealed_sql_delta_restores_exact_bytes_and_only_original_coverage() {
    let root = std::env::temp_dir().join(format!("operit-sealed-delta-{}", uuid::Uuid::new_v4()));
    let [a, b] = ["a", "b"].map(|node| Arc::new(NativeRuntimeStorageHost::new(
        root.join(node).join("runtime"), root.join(node).join("workspaces"))));
    let sender = RuntimeFileSyncStore::new(a.clone(), "runtime/sync");
    let receiver = RuntimeFileSyncStore::new(b.clone(), "runtime/sync");
    let journal = SyncOperationStore::new(b.clone(), "runtime/sync");
    let owner = Owner { backend: Backend::Sql, path: "runtime/probe.sqlite".into(), format: 1, layout: 1 };
    let source = open_replica(&a, &owner.path, 129).await;
    let empty = open_replica(&b, "runtime/empty.sqlite", 0).await;
    let blank = dataset(&empty, "B", owner.clone()).snapshot().await.unwrap();
    assert!(receiver.snapshotCoverage(blank, true).await.unwrap().is_none());
    drop(empty);
    let destination = open_replica(&b, &owner.path, 128).await;
    let mut local = dataset(&destination, "B", owner.clone()).snapshot().await.unwrap();
    local.covered.insert("offline:1".into());
    let coverage = receiver.snapshotCoverage(local, true).await.unwrap().unwrap();
    sender.writeBlob(&coverage, receiver.readBlob(&coverage).await.unwrap()).await.unwrap();
    destination.executeBatch("UPDATE probe SET content='offline' WHERE id=1").await.unwrap();
    for (domain, encrypted) in [("chat", false), ("plugin_storage", true)] {
        let mut original = Initialization::from_snapshot(dataset(&source, "A", owner.clone()).snapshot().await.unwrap());
        original.covered.insert("source:1".into());
        if domain == "plugin_storage" { original.definition = Some(serde_json::json!({"tables":["probe"]})); }
        let expected_coverage = original.covered.clone();
        let operation = original.operation(domain, encrypted).await.unwrap();
        let reference = RuntimeFileSyncStore::requiredBlob(&operation).unwrap().unwrap();
        let delta = sender.exportInitialization(&operation, &coverage).await.unwrap();
        assert!(coverage.size + delta.size < reference.size / 4, "coverage={} delta={} full={}", coverage.size, delta.size, reference.size);
        receiver.writeBlob(&delta, sender.readBlob(&delta).await.unwrap()).await.unwrap();
        let mut forged = operation.clone();
        forged.createdAt += 1;
        assert!(receiver.stageInitialization(&forged, &coverage, &delta).await.is_err());
        assert!(!receiver.hasBlob(&reference).await.unwrap());
        receiver.stageInitialization(&operation, &coverage, &delta).await.unwrap();
        assert_eq!(receiver.readBlob(&reference).await.unwrap(), sender.readBlob(&reference).await.unwrap());
        let restored = receiver.readSqlInitialization(&operation).await.unwrap();
        assert_eq!(restored.covered, expected_coverage);
        assert!(!restored.covered.contains("offline:1"));
        assert!(!journal.receipt().await.unwrap().ranges.contains_key(&operation.originDeviceId));
        assert_eq!(destination.queryScalar::<String>("SELECT content FROM probe WHERE id=1", vec![]).await.unwrap(), "offline");
    }
    drop((source, destination, sender, receiver, journal, a, b));
    std::fs::remove_dir_all(root).unwrap();
}

/// One shared logical database, two replicas that each re-seal their own snapshot
/// (the upgrade-repair path seals with a freshly minted initialization identity).
#[tokio::test]
async fn independently_resealed_replicas_converge_without_conflicting_operations() {
    let root = std::env::temp_dir().join(format!("operit-init-convergence-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&root).unwrap();
    let host = Arc::new(NativeRuntimeStorageHost::new(
        root.join("runtime"),
        root.join("workspaces"),
    ));
    let files = RuntimeFileSyncStore::new(host.clone(), "runtime/sync");
    let owner = Owner {
        backend: Backend::Sql,
        path: "runtime/plugin_data/space/demo/memory.sqlite".into(),
        format: 1,
        layout: 1,
    };

    let a_store = open_replica(&host, "runtime/a.db", 40).await;
    let b_store = open_replica(&host, "runtime/b.db", 40).await;

    // Shared origin: B adopts A's first sealed initialization like a joining peer.
    let a_first = dataset(&a_store, "A", owner.clone());
    let base = a_first.snapshot().await.unwrap();
    assert!(a_first.repair(&base.token().unwrap(), &base.clone()).await.unwrap());
    drop(base);
    let shared = files.prepareTransactionForTransport(stored_initialization(&a_store).await).await.unwrap();
    let b_first = dataset(&b_store, "B", owner.clone());
    let joined = files.hydrateTransaction(shared).await.unwrap();
    assert!(b_first.receive_initialization(&joined, |_, _| Ok(())).await.unwrap());
    drop(joined);
    assert_eq!(
        initialization_id(&a_store).await,
        initialization_id(&b_store).await,
        "joined replica must share the origin initialization"
    );

    // Upgrade night: both replicas re-seal their own divergent snapshots.
    a_store
        .execute("INSERT INTO probe VALUES(1000,?1)", vec![
            operit_host_api::SqliteValue::Text("a-local".repeat(640)),
        ]).await
        .unwrap();
    b_store
        .execute("INSERT INTO probe VALUES(2000,?1)", vec![
            operit_host_api::SqliteValue::Text("b-local".repeat(512)),
        ]).await
        .unwrap();
    for (store, node) in [(&a_store, "A"), (&b_store, "B")] {
        let replica = dataset(store, node, owner.clone());
        let snapshot = replica.snapshot().await.unwrap();
        assert!(replica.repair(&snapshot.token().unwrap(), &snapshot.clone()).await.unwrap());
        drop(snapshot);
    }
    assert_ne!(
        initialization_id(&a_store).await,
        initialization_id(&b_store).await,
        "each replica minted its own re-seal identity"
    );

    // Sync exchanges both re-sealed initializations in both directions.
    let a_op = files
        .hydrateTransaction(files.prepareTransactionForTransport(stored_initialization(&a_store).await).await.unwrap()).await
        .unwrap();
    let b_op = files
        .hydrateTransaction(files.prepareTransactionForTransport(stored_initialization(&b_store).await).await.unwrap()).await
        .unwrap();
    // Neither re-seal can replay the other side's local row. Compare intact
    // replicas before selecting authority, even when the smaller one is newer.
    let a = dataset(&a_store, "A", owner.clone());
    let b = dataset(&b_store, "B", owner);
    assert!(!b.receive_initialization(&a_op, |_, _| Ok(())).await.unwrap());
    assert!(!a.receive_initialization(&b_op, |_, _| Ok(())).await.unwrap());
    assert_eq!(initialization_id(&a_store).await, Some(a_op.opId));
    assert_eq!(initialization_id(&b_store).await, Some(b_op.opId));
    let left = a.snapshot().await.unwrap();
    let right = b.snapshot().await.unwrap();
    assert!(left.data.revision < right.data.revision);
    let repair = operit_store::Transaction::compare(&left, &right).unwrap().unwrap();
    assert_eq!(repair.source.data, left.data);
    assert!(a.repair(&repair.local_token, &repair.source).await.unwrap());
    assert!(b.repair(&repair.remote_token, &repair.source).await.unwrap());
    assert_eq!(a.snapshot().await.unwrap().data, b.snapshot().await.unwrap().data);
    assert_eq!(initialization_id(&a_store).await, initialization_id(&b_store).await);

    let settled = files.prepareTransactionForTransport(stored_initialization(&b_store).await).await.unwrap();
    assert!(!a.receive_initialization(&files.hydrateTransaction(settled).await.unwrap(), |_, _| Ok(())).await.unwrap());
}
