//! Storage migrations and incremental SQL writes through the production preference lifecycle.
use operit_host_api::{HostManager, RuntimeStorageHost};
use operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost;
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_store::{
    PreferenceMerge::{self, PreferenceMergeSchema, PreferenceMergeStore},
    PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore},
};
use serde_json::json;
use std::{path::PathBuf, sync::Arc};

const PATH: &str = "runtime/config/preferences/relational.preferences.json";

struct Fixture { root: PathBuf, host: Arc<NativeRuntimeStorageHost> }
impl Fixture {
    /// Creates isolated native storage with the production task scheduler.
    fn new() -> Self {
        HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
        let root = std::env::temp_dir().join(format!("operit-relational-state-{}", uuid::Uuid::new_v4()));
        let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
        Self { root, host }
    }
    /// Opens the same owner with its declared schema.
    fn store(&self) -> PreferencesDataStore {
        PreferencesDataStore::newWithStorage(self.host.clone(), PATH).withMigration(1, |_, _| Ok(()))
    }
    /// Accesses SQL directly only to simulate old installations and instrument writes.
    fn sql(&self) -> rusqlite::Connection {
        rusqlite::Connection::open(self.root.join("runtime/sync/transactions.sqlite")).unwrap()
    }
    /// Recreates the native host to discard in-process preference caches.
    fn reopen(&mut self) {
        self.host = Arc::new(NativeRuntimeStorageHost::new(self.root.join("runtime"), self.root.join("workspaces")));
    }
}
impl Drop for Fixture {
    /// Removes only this test's unique temporary profile.
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.root); }
}

/// Imports old complete owner JSON once without changing identities, order or business contents.
#[tokio::test]
async fn legacy_owner_import_preserves_snapshot_and_reopens_with_bounded_header() {
    let mut f = Fixture::new();
    let store = f.store();
    store.try_edit_result(|values| values.incrementInteger(&stringPreferencesKey("counter"), 10)).await.unwrap();
    store.try_edit_result(|values| values.incrementInteger(&stringPreferencesKey("counter"), 20)).await.unwrap();
    let snapshot = store.syncSnapshot().await.unwrap();
    let legacy = json!({"current":snapshot,"format_progress":1,"layout_progress":1});
    let sql = f.sql();
    sql.execute("DELETE FROM transaction_owners WHERE path=?1", [PATH]).unwrap();
    sql.execute("INSERT INTO transaction_owners VALUES(?1,?2)", rusqlite::params![PATH, legacy.to_string()]).unwrap();
    f.reopen();
    assert_eq!(f.store().syncSnapshot().await.unwrap(), snapshot);
    let header: String = sql.query_row("SELECT state FROM transaction_owners WHERE path=?1", [PATH], |row| row.get(0)).unwrap();
    let header: serde_json::Value = serde_json::from_str(&header).unwrap();
    assert_eq!(header["current"]["data"]["values"], json!({}));
    assert_eq!(header["current"]["data"]["additions"], json!({}));
    assert_eq!(sql.query_row("SELECT count(*) FROM preference_additions WHERE path=?1", [PATH], |row| row.get::<_, i64>(0)).unwrap(), 2);
    f.reopen();
    assert_eq!(f.store().syncSnapshot().await.unwrap(), snapshot);
}

/// Updating another field performs no writes to retained increments; a new increment appends one row.
#[tokio::test]
async fn commits_write_only_changed_relational_records() {
    let f = Fixture::new();
    let store = f.store();
    let key = stringPreferencesKey("counter");
    for _ in 0..12 { store.try_edit_result(|values| values.incrementInteger(&key, 1)).await.unwrap(); }
    let sql = f.sql();
    sql.execute_batch("CREATE TABLE observed_writes(kind TEXT);
        CREATE TRIGGER count_addition_insert AFTER INSERT ON preference_additions BEGIN INSERT INTO observed_writes VALUES('insert'); END;
        CREATE TRIGGER count_addition_update AFTER UPDATE ON preference_additions BEGIN INSERT INTO observed_writes VALUES('update'); END;
        CREATE TRIGGER count_addition_delete AFTER DELETE ON preference_additions BEGIN INSERT INTO observed_writes VALUES('delete'); END;").unwrap();
    store.edit(|values| values.set(&stringPreferencesKey("other"), true)).await.unwrap();
    assert_eq!(sql.query_row("SELECT count(*) FROM observed_writes", [], |row| row.get::<_, i64>(0)).unwrap(), 0);
    store.try_edit_result(|values| values.incrementInteger(&key, 1)).await.unwrap();
    assert_eq!(sql.query_row("SELECT group_concat(kind) FROM observed_writes", [], |row| row.get::<_, String>(0)).unwrap(), "insert");
    assert_eq!(store.data().await.unwrap().get(&key), Some(&json!(13)));
}

/// A failed relational commit rolls back every table and can recover its file intent exactly once.
#[tokio::test]
async fn interrupted_commit_recovers_all_relational_tables_without_duplicate_increments() {
    let mut f = Fixture::new();
    f.store().try_edit_result(|values| values.incrementInteger(&stringPreferencesKey("counter"), 10)).await.unwrap();
    let before = f.store().syncSnapshot().await.unwrap();
    let sql = f.sql();
    sql.execute_batch("CREATE TRIGGER reject_increment BEFORE INSERT ON preference_additions BEGIN SELECT RAISE(ABORT,'interrupted relational commit'); END;").unwrap();
    assert!(f.store().try_edit_result(|values| values.incrementInteger(&stringPreferencesKey("counter"), 5)).await.is_err());
    assert_eq!(sql.query_row("SELECT count(*) FROM preference_additions", [], |row| row.get::<_, i64>(0)).unwrap(), 1);
    sql.execute_batch("DROP TRIGGER reject_increment").unwrap();
    f.reopen();
    let after = f.store().syncSnapshot().await.unwrap();
    assert_eq!(after.data.values["counter"], json!(15));
    assert_eq!(after.generation, before.generation + 1);
    assert_eq!(sql.query_row("SELECT count(*) FROM preference_additions", [], |row| row.get::<_, i64>(0)).unwrap(), 2);
    f.reopen();
    assert_eq!(f.store().syncSnapshot().await.unwrap(), after);
}

/// Coverage is an independent committed index and does not parse unrelated business payloads.
#[tokio::test]
async fn coverage_query_does_not_materialize_owner_values() {
    let f = Fixture::new();
    f.store().edit(|values| values.set(&stringPreferencesKey("value"), true)).await.unwrap();
    let schema = PreferenceMergeSchema { stores: vec![PreferenceMergeStore::values(PATH, false, |host, path| {
        PreferencesDataStore::newWithStorage(host, path).withMigration(1, |_, _| Ok(()))
    })] };
    let registry = PreferenceMerge::registry(f.host.clone(), &schema, [], |_, _| true).await.unwrap();
    let covered = f.store().syncSnapshot().await.unwrap().covered;
    f.sql().execute("UPDATE preference_values SET value='invalid-json' WHERE path=?1", [PATH]).unwrap();
    assert_eq!(registry.owners[PATH].coverage.run().await.unwrap(), covered);
}

/// A mixed intent must not expand unrelated sealed counters, even across lost SQL commits.
#[tokio::test]
async fn mixed_edit_recovers_only_changed_contributions() {
    let mut f = Fixture::new();
    let counter = stringPreferencesKey("counter");
    let other = stringPreferencesKey("other");
    let reset = stringPreferencesKey("reset");
    let setting = stringPreferencesKey("setting");
    f.store().edit(|p| {
        p.incrementInteger(&counter, 10).unwrap();
        p.incrementInteger(&other, 20).unwrap();
        p.incrementInteger(&reset, 30).unwrap();
    }).await.unwrap();
    let schema = PreferenceMergeSchema { stores: vec![PreferenceMergeStore::values(PATH, false, |host, path| {
        PreferencesDataStore::newWithStorage(host, path).withMigration(1, |_, _| Ok(()))
    })] };
    assert_eq!(PreferenceMerge::seal_expired_transactions(f.host.clone(), &schema, i64::MAX, &Default::default()).await.unwrap(), 1);
    let before = f.store().syncSnapshot().await.unwrap();
    let sql = f.sql();
    sql.execute_batch("CREATE TRIGGER interrupt BEFORE INSERT ON preference_additions BEGIN SELECT RAISE(ABORT,'stop'); END;").unwrap();
    assert!(f.store().edit(|p| {
        p.set(&setting, 37);
        p.set(&reset, 0);
        p.incrementInteger(&counter, 5).unwrap();
    }).await.is_err());
    let file: serde_json::Value = serde_json::from_slice(&f.host.readBytes(PATH).unwrap()).unwrap();
    let intent = &file["__operit_transaction_commit"];
    assert_eq!(intent["covered"].as_array().unwrap().len(), 1);
    assert_eq!(intent["additions"].as_object().unwrap().len(), 1);
    assert_eq!(intent["additions"][r#"["counter",[]]"#].as_array().unwrap().len(), 1);
    assert_eq!(intent["replaced_additions"], json!([r#"["reset",[]]"#]));
    sql.execute_batch("DROP TRIGGER interrupt").unwrap();
    f.reopen();
    let after = f.store().syncSnapshot().await.unwrap();
    assert!(before.covered.is_subset(&after.covered));
    assert_eq!(after.data.values["setting"], json!(37));
    assert_eq!(after.data.values["other"], json!(20));
    assert_eq!(after.data.values["counter"], json!(15));
    assert_eq!(after.data.values["reset"], json!(0));
    assert_eq!(after.data.additions.values().map(Vec::len).sum::<usize>(), 3);
    assert!(!after.data.additions.contains_key(r#"["reset",[]]"#));
    f.host.writeBytesAtomically(PATH, &serde_json::to_vec(&file).unwrap()).unwrap();
    f.reopen();
    assert_eq!(f.store().syncSnapshot().await.unwrap(), after);
}
