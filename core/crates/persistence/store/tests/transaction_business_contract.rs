//! Acceptance scenarios run through real preference files, owner rules and the production journal.
use operit_host_api::{PluginStorage::StoragePreferencesMergeDescriptor, RuntimeStorageHost};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_store::{
    PreferenceLayout::PreferenceLayout,
    PreferenceMerge::{self, PreferenceMergeSchema, PreferenceMergeStore},
    PreferencesDataStore::{
        stringPreferencesKey, Preferences, PreferencesDataStore, PreferencesDataStoreError,
    },
    SyncOperationStore::{SyncOperation, SyncOperationKnowledge, SyncOperationStore, SyncReceipt},
    Transaction,
};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

const CURRENT: &str = "runtime/config/preferences/contract.preferences.json";
const OLD: &str = "runtime/config/preferences/old-contract.preferences.json";
const LAYOUT: &str = "runtime/sync/contract-layout.preferences.json";

struct Fixture {
    root: PathBuf,
    host: Arc<NativeRuntimeStorageHost>,
    open: fn(Arc<dyn RuntimeStorageHost>, &str) -> PreferencesDataStore,
}
impl Fixture {
    /// Creates an owner with the context-dependent migration used by business scenarios.
    fn new() -> Self {
        Self::with_store(current_store)
    }
    /// Creates an owner with the exact store contract required by the scenario.
    fn with_store(open: fn(Arc<dyn RuntimeStorageHost>, &str) -> PreferencesDataStore) -> Self {
        operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(
            operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new()));
        let root =
            std::env::temp_dir().join(format!("operit-business-contract-{}", uuid::Uuid::new_v4()));
        let host = Arc::new(NativeRuntimeStorageHost::new(
            root.join("runtime"),
            root.join("workspaces"),
        ));
        Self { root, host, open }
    }
    /// Opens the scenario's declared current owner.
    fn store(&self) -> PreferencesDataStore {
        (self.open)(self.host.clone(), CURRENT)
    }
    fn journal(&self) -> SyncOperationStore {
        SyncOperationStore::new(self.host.clone(), "runtime/sync")
    }
    fn reopen(&self) -> Arc<NativeRuntimeStorageHost> {
        Arc::new(NativeRuntimeStorageHost::new(
            self.root.join("runtime"),
            self.root.join("workspaces"),
        ))
    }
    /// Applies originals using the same contract as local reads and writes.
    async fn apply(&self, originals: &[SyncOperation]) {
        let mut declarations = schema();
        declarations.stores[0].open = self.open;
        PreferenceMerge::applyOperations(self.host.clone(), &declarations, &[], originals, |_,_|true).await.unwrap();
    }
    async fn value(&self, key: &str) -> Option<Value> {
        self.store()
            .data()
            .await
            .unwrap()
            .get(&stringPreferencesKey(key))
            .cloned()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn assert_history_represented(before: &[SyncOperation], after: &[SyncOperation]) {
    let mut covered: std::collections::BTreeSet<_> =
        after.iter().map(|op| op.opId.clone()).collect();
    for operation in after {
        if let Some(initialization) =
            Transaction::compaction::Initialization::decode(operation).unwrap()
        {
            covered.extend(initialization.covered);
        } else if let Some(original) = before.iter().find(|op| op.opId == operation.opId) {
            assert_eq!(
                operation, original,
                "layout must preserve business operation identity"
            );
        }
    }
    assert!(
        before.iter().all(|op| covered.contains(&op.opId)),
        "every prior operation must remain represented"
    );
}

fn migrate(
    from: u32,
    context: &mut Transaction::migration::Context,
) -> Result<(), PreferencesDataStoreError> {
    if from == 1 {
        Transaction::Rule::SplitRecords {
            key: "cards".into(),
            prefix: "card_".into(),
            identity: "id".into(),
        }
        .apply(context)
        .map_err(PreferencesDataStoreError::Message)?;
        Transaction::Rule::RenameKey {
            from: "name".into(),
            to: "displayName".into(),
        }
        .apply(context)
        .map_err(PreferencesDataStoreError::Message)?;
        let encoded = |data: &Transaction::Data| data.values.contains_key("encodedSettings");
        if encoded(&context.before) || encoded(&context.after) {
            context.map_preferences(from, &|_, values| {
                let key = stringPreferencesKey("encodedSettings");
                if let Some(value) = values.get(&key).cloned() {
                    let decoded: Value =
                        serde_json::from_str(value.as_str().ok_or_else(|| {
                            PreferencesDataStoreError::Message("Expected encoded settings".into())
                        })?)?;
                    values.set(&key, decoded);
                }
                Ok(())
            })?;
        }
        Transaction::Rule::SplitObject {
            key: "encodedSettings".into(),
            fields: std::collections::BTreeMap::from([
                ("theme".into(), "theme".into()),
                ("binding".into(), "binding".into()),
            ]),
        }
        .apply(context)
        .map_err(PreferencesDataStoreError::Message)?;
    }
    Ok(())
}
fn current_store(host: Arc<dyn RuntimeStorageHost>, path: &str) -> PreferencesDataStore {
    PreferencesDataStore::newWithStorage(host, path).withMigration(2, migrate)
}
/// Opens plain preferences without an opaque migration that requires retained history.
fn plain_store(host: Arc<dyn RuntimeStorageHost>, path: &str) -> PreferencesDataStore {
    PreferencesDataStore::newWithStorage(host, path)
}
fn schema() -> PreferenceMergeSchema {
    PreferenceMergeSchema {
        stores: vec![PreferenceMergeStore {
            path: CURRENT.into(),
            encrypted: false,
            open: current_store,
            merge: StoragePreferencesMergeDescriptor {
                version: 1,
                catalog: None,
                references: vec![],
                projection: None,
            },
        }],
    }
}
/// Applies incoming preference operations to the test fixture.
async fn apply(host: Arc<dyn RuntimeStorageHost>, originals: &[SyncOperation]) {
    PreferenceMerge::applyOperations(host, &schema(), &[], originals, |_, _| true).await.unwrap();
}

/// Authored operations are captured once, with controlled business clocks to model delayed devices.
async fn authored(
    path: &str,
    format: u32,
    revision: i64,
    edit: impl FnOnce(&mut Preferences),
) -> Vec<SyncOperation> {
    let source = Fixture::new();
    PreferencesDataStore::newWithStorage(source.host.clone(), path)
        .withSchema(format, |_, _| Ok(()))
        .edit(edit)
        .await
        .unwrap();
    source
        .journal()
        .preferenceHistory()
        .await
        .unwrap()
        .into_iter()
        .map(|mut operation| {
            operation.createdAt = revision;
            operation.payload["logicalTime"] = json!(revision);
            operation
        })
        .collect()
}

#[tokio::test]
async fn atomic_partial_overwrites_converge_in_both_arrival_orders() {
    let first = authored(CURRENT, 2, 10, |state| {
        state.set(&stringPreferencesKey("x"), 1);
        state.set(&stringPreferencesKey("y"), 2);
    }).await;
    let second = authored(CURRENT, 2, 20, |state| {
        state.set(&stringPreferencesKey("x"), 3)
    }).await;
    let a = Fixture::new();
    let b = Fixture::new();
    for (target, early, late) in [(&a, &first, &second), (&b, &second, &first)] {
        target.apply(early).await;
        target.apply(late).await;
        target.apply(late).await;
        assert_eq!(target.value("x").await, Some(json!(3)));
        assert_eq!(target.value("y").await, Some(json!(2)));
    }
    assert_eq!(
        a.store().syncSnapshot().await.unwrap().data,
        b.store().syncSnapshot().await.unwrap().data
    );
}

async fn correct(source: &Fixture, target: &Fixture) {
    target.store().prepareSync().await.unwrap();
    let local = target.store().syncSnapshot().await.unwrap();
    let remote = source.store().syncSnapshot().await.unwrap();
    // These scenarios explicitly install the named source, independently of automatic authority ranking.
    let mut baseline = remote.clone();
    baseline.covered.extend(local.covered.iter().cloned());
    assert!(target
        .store()
        .repairSyncedSnapshot(&local.token().unwrap(), &baseline)
        .await
        .unwrap());
    assert!(
        Transaction::compare(&target.store().syncSnapshot().await.unwrap(), &remote)
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn corrected_x_at_50_preserves_late_y_at_40_and_blocks_only_stale_x() {
    let source = Fixture::new();
    source.apply(&authored(CURRENT, 2, 50, |state| {
        state.set(&stringPreferencesKey("x"), "new")
    }).await).await;
    let target = Fixture::new();
    correct(&source, &target).await;
    let late = authored(CURRENT, 2, 40, |state| {
        state.set(&stringPreferencesKey("x"), "old");
        state.set(&stringPreferencesKey("y"), "independent");
    }).await;
    apply(target.reopen(), &late).await;
    let state = current_store(target.reopen(), CURRENT).data().await.unwrap();
    assert_eq!(state.get(&stringPreferencesKey("x")), Some(&json!("new")));
    assert_eq!(
        state.get(&stringPreferencesKey("y")),
        Some(&json!("independent"))
    );
    apply(source.host.clone(), &late).await;
    assert_eq!(
        current_store(target.reopen(), CURRENT)
            .syncSnapshot()
            .await
            .unwrap()
            .data,
        source.store().syncSnapshot().await.unwrap().data
    );
}

#[tokio::test]
async fn correction_preserves_tombstones_while_unrelated_older_writes_apply() {
    let source = Fixture::new();
    let create = authored(CURRENT, 2, 10, |state| {
        state.set(&stringPreferencesKey("x"), "deleted")
    }).await;
    source.apply(&create).await;
    let delete_source = Fixture::new();
    let writer = delete_source.store();
    writer
        .edit(|state| state.set(&stringPreferencesKey("x"), "deleted"))
        .await
        .unwrap();
    let prior = delete_source
        .journal()
        .preferenceHistory()
        .await
        .unwrap()
        .into_iter()
        .map(|op| op.opId)
        .collect::<std::collections::BTreeSet<_>>();
    writer
        .edit(|state| state.remove(&stringPreferencesKey("x")))
        .await
        .unwrap();
    let deletion = delete_source
        .journal()
        .preferenceHistory()
        .await
        .unwrap()
        .into_iter()
        .filter(|op| !prior.contains(&op.opId))
        .map(|mut op| {
            op.createdAt = 50;
            op.payload["logicalTime"] = json!(50);
            op
        })
        .collect::<Vec<_>>();
    assert!(!deletion.is_empty());
    source.apply(&deletion).await;
    assert_eq!(source.value("x").await, None);
    let target = Fixture::new();
    target.apply(&create).await;
    correct(&source, &target).await;
    let late = authored(CURRENT, 2, 40, |state| {
        state.set(&stringPreferencesKey("x"), "stale resurrection");
        state.set(&stringPreferencesKey("y"), true);
    }).await;
    apply(target.reopen(), &late).await;
    let state = current_store(target.reopen(), CURRENT).data().await.unwrap();
    assert_eq!(state.get(&stringPreferencesKey("x")), None);
    assert_eq!(state.get(&stringPreferencesKey("y")), Some(&json!(true)));
}

#[tokio::test]
async fn combined_layout_and_format_conversion_keeps_original_identity_and_business_priority() {
    let target = Fixture::new();
    target.apply(&authored(CURRENT, 2, 30, |state| {
        state.set(&stringPreferencesKey("displayName"), "丙")
    }).await).await;
    let layout = PreferenceLayout::new(target.host.clone(), LAYOUT)
        .withSchema(1, |_, migration| {
            migration.moveFile(OLD, &current_store(migration.storage.clone(), CURRENT))
        });
    layout.prepare().await.unwrap();
    let delayed = authored(OLD, 1, 20, |state| {
        state.set(&stringPreferencesKey("name"), "乙")
    }).await;
    target.apply(&delayed).await;
    assert_eq!(target.value("displayName").await, Some(json!("丙")));
    let later = authored(OLD, 1, 40, |state| {
        state.set(&stringPreferencesKey("name"), "丁")
    }).await;
    target.apply(&later).await;
    assert_eq!(target.value("displayName").await, Some(json!("丁")));
    assert_eq!(target.value("name").await, None);
    let archive = target.journal().preferenceHistory().await.unwrap();
    for original in delayed.iter().chain(&later) {
        assert!(archive.contains(original));
    }
    assert!(!target.host.exists(OLD).unwrap());
}

#[tokio::test]
async fn one_owner_converter_handles_encoded_record_split_for_state_and_transactions() {
    let payload = json!({"theme":"dark", "binding":"role-id"}).to_string();
    let incoming = authored(CURRENT, 1, 10, |state| {
        state.set(&stringPreferencesKey("encodedSettings"), payload.clone())
    }).await;
    let from_history = Fixture::new();
    from_history.apply(&incoming).await;
    let from_state = Fixture::new();
    let old = PreferencesDataStore::newWithStorage(from_state.host.clone(), CURRENT)
        .withSchema(1, |_, _| Ok(()));
    old.edit(|state| state.set(&stringPreferencesKey("encodedSettings"), payload))
        .await
        .unwrap();
    let before = from_state.journal().preferenceHistory().await.unwrap();
    let state = from_state.store().data().await.unwrap();
    assert_eq!(from_state.journal().preferenceHistory().await.unwrap(), before);
    for key in ["theme", "binding", "encodedSettings"] {
        assert_eq!(
            from_history.value(key).await,
            state.get(&stringPreferencesKey(key)).cloned()
        );
    }
    assert_eq!(from_history.value("theme").await, Some(json!("dark")));
    assert_eq!(from_history.value("binding").await, Some(json!("role-id")));
    assert_eq!(from_history.value("encodedSettings").await, None);
    assert_eq!(
        from_history.journal().preferenceHistory().await.unwrap(),
        incoming
    );
}

#[tokio::test]
async fn migrating_a_mixed_set_and_increment_retains_each_edit_semantics() {
    let target = Fixture::new();
    target.apply(&authored(CURRENT, 2, 10, |state| {
        state.set(&stringPreferencesKey("quota"), 100)
    }).await).await;
    let mixed = authored(CURRENT, 1, 20, |state| {
        state
            .incrementInteger(&stringPreferencesKey("counter"), 2)
            .unwrap();
        state.set(&stringPreferencesKey("quota"), 10);
    }).await;
    target.apply(&mixed).await;
    target.apply(&mixed).await;
    assert_eq!(target.value("quota").await, Some(json!(10)));
    assert_eq!(target.value("counter").await, Some(json!(2)));
}

/// A correction retains additive effects, so an older assignment cannot erase a later increment.
#[tokio::test]
async fn correction_and_replay_agree_when_an_assignment_precedes_a_covered_increment() {
    let source = Fixture::new();
    source.apply(&authored(CURRENT, 2, 10, |state| {
        state.set(&stringPreferencesKey("counter"), 10)
    }).await).await;
    source.apply(&authored(CURRENT, 2, 50, |state| {
        state
            .incrementInteger(&stringPreferencesKey("counter"), 3)
            .unwrap();
    }).await).await;
    let target = Fixture::new();
    correct(&source, &target).await;
    let late = authored(CURRENT, 2, 40, |state| {
        state.set(&stringPreferencesKey("counter"), 20)
    }).await;
    source.apply(&late).await;
    apply(target.reopen(), &late).await;
    assert_eq!(source.value("counter").await, Some(json!(23)));
    let restarted = current_store(target.reopen(), CURRENT);
    assert_eq!(
        restarted
            .data()
            .await
            .unwrap()
            .get(&stringPreferencesKey("counter")),
        Some(&json!(23))
    );
    assert_eq!(
        restarted.syncSnapshot().await.unwrap().data,
        source.store().syncSnapshot().await.unwrap().data
    );
}

#[tokio::test]
async fn production_registry_verifies_replacement_and_rejects_a_stale_capture() {
    let source = Fixture::new();
    source.apply(&authored(CURRENT, 2, 50, |state| {
        state.set(&stringPreferencesKey("x"), "authority")
    }).await).await;
    let target = Fixture::new();
    target.apply(&authored(CURRENT, 2, 10, |state| {
        state.set(&stringPreferencesKey("x"), "old")
    }).await).await;
    let schema = schema();
    let mut registry =
        PreferenceMerge::registry(target.host.clone(), &schema, &[], |_, _| true).await.unwrap();
    let authoritative = source.store().syncSnapshot().await.unwrap();
    let capture = registry.snapshot(&authoritative.data.owner).await.unwrap();
    registry.owners.get_mut(CURRENT).unwrap().repair = Some(Box::new(
        async |_: &str, _: &Transaction::Snapshot, _: Option<&str>, _: Option<&Value>| Ok(true),
    ));
    assert!(registry
        .repair(
            &capture.data.owner,
            &capture.token().unwrap(),
            &authoritative
        )
        .await
        .unwrap_err()
        .contains("verification failed"));
    target
        .store()
        .edit(|state| state.set(&stringPreferencesKey("x"), "new local write"))
        .await
        .unwrap();
    assert!(!registry
        .repair(
            &capture.data.owner,
            &capture.token().unwrap(),
            &authoritative
        )
        .await
        .unwrap());
    assert_eq!(target.value("x").await, Some(json!("new local write")));
}

#[tokio::test]
async fn migrated_checkpoint_retains_priority_before_correction_and_delayed_history() {
    let source = Fixture::new();
    let originals = authored(CURRENT, 1, 50, |p| {
        p.set(&stringPreferencesKey("name"), "new")
    }).await;
    let old_schema = PreferenceMergeSchema {
        stores: vec![PreferenceMergeStore::values(
            CURRENT,
            false,
            |host, path| {
                PreferencesDataStore::newWithStorage(host, path).withSchema(1, |_, _| Ok(()))
            },
        )],
    };
    PreferenceMerge::applyOperations(source.host.clone(), &old_schema, &[], &originals, |_, _| {
        true
    })
    .await
    .unwrap();
    // Force the old data to be a baseline: the next migration cannot repair its
    // scope versions by replaying this original again.
    let old = PreferencesDataStore::newWithStorage(source.host.clone(), CURRENT)
        .withSchema(1, |_, _| Ok(()));
    let capture = old.syncSnapshot().await.unwrap();
    assert!(old
        .repairSyncedSnapshot(&capture.token().unwrap(), &capture)
        .await
        .unwrap());
    let upgraded = source.store().syncSnapshot().await.unwrap();
    let scope = serde_json::to_string(&("displayName", Vec::<Transaction::Path>::new())).unwrap();
    assert_eq!(
        upgraded.data.versions.get(&scope).map(|r| r.createdAt),
        Some(50),
        "state migration must carry the scope revision to its destination"
    );
    let target = Fixture::new();
    correct(&source, &target).await;
    let delayed = authored(CURRENT, 1, 40, |p| {
        p.set(&stringPreferencesKey("name"), "stale")
    }).await;
    for f in [&source, &target] {
        apply(f.reopen(), &delayed).await;
        assert_eq!(f.value("displayName").await, Some(json!("new")));
    }
    assert_eq!(
        source.store().syncSnapshot().await.unwrap().data,
        target.store().syncSnapshot().await.unwrap().data
    );
}

#[tokio::test]
async fn migrated_collection_checkpoint_blocks_absent_old_ids_after_correction() {
    let source = Fixture::new();
    let original = authored(CURRENT, 1, 50, |p| {
        p.set(
            &stringPreferencesKey("cards"),
            json!([{"id":"a","count":20}]),
        )
    }).await;
    let old_schema = PreferenceMergeSchema {
        stores: vec![PreferenceMergeStore::values(
            CURRENT,
            false,
            |host, path| {
                PreferencesDataStore::newWithStorage(host, path).withSchema(1, |_, _| Ok(()))
            },
        )],
    };
    PreferenceMerge::applyOperations(source.host.clone(), &old_schema, &[], &original, |_, _| {
        true
    })
    .await
    .unwrap();
    let old = PreferencesDataStore::newWithStorage(source.host.clone(), CURRENT)
        .withSchema(1, |_, _| Ok(()));
    let snapshot = old.syncSnapshot().await.unwrap();
    assert!(old
        .repairSyncedSnapshot(&snapshot.token().unwrap(), &snapshot)
        .await
        .unwrap());
    let target = Fixture::new();
    correct(&source, &target).await;
    let delayed = authored(CURRENT, 1, 40, |p| {
        p.set(
            &stringPreferencesKey("cards"),
            json!([{"id":"a","count":0},{"id":"unseen","count":1}]),
        )
    }).await;
    for f in [&source, &target] {
        apply(f.reopen(), &delayed).await;
        assert_eq!(f.value("card_a").await, Some(json!({"id":"a","count":20})));
        assert_eq!(f.value("card_unseen").await, None);
        assert_eq!(f.value("cards").await, None);
    }
    assert_eq!(
        source.store().syncSnapshot().await.unwrap().data,
        target.store().syncSnapshot().await.unwrap().data
    );
}

#[tokio::test]
async fn layout_and_format_move_preserve_the_complete_checkpoint_without_reimporting_it() {
    let fixture = Fixture::new();
    let originals = authored(OLD, 1, 50, |p| {
        p.set(&stringPreferencesKey("name"), "new");
        p.set(&stringPreferencesKey("counter"), 10);
    }).await;
    let old_schema = PreferenceMergeSchema {
        stores: vec![PreferenceMergeStore::values(OLD, false, |host, path| {
            PreferencesDataStore::newWithStorage(host, path).withSchema(1, |_, _| Ok(()))
        })],
    };
    PreferenceMerge::applyOperations(
        fixture.host.clone(),
        &old_schema,
        &[],
        &originals,
        |_, _| true,
    )
    .await
    .unwrap();
    let old = PreferencesDataStore::newWithStorage(fixture.host.clone(), OLD)
        .withSchema(1, |_, _| Ok(()));
    old.try_edit_result(|p| p.incrementInteger(&stringPreferencesKey("counter"), 3))
        .await
        .unwrap();
    let snapshot = old.syncSnapshot().await.unwrap();
    let history = fixture.journal().preferenceHistory().await.unwrap();
    PreferenceLayout::new(fixture.host.clone(), LAYOUT)
        .withSchema(1, |_, layout| {
            layout.moveFile(OLD, &current_store(layout.storage.clone(), CURRENT))
        })
        .prepare()
        .await
        .unwrap();
    let moved = fixture.store().syncSnapshot().await.unwrap();
    assert_eq!(moved.data.revision, snapshot.data.revision);
    assert!(snapshot.covered.is_subset(&moved.covered));
    assert_eq!(moved.data.additions, snapshot.data.additions);
    assert_eq!(moved.data.values["counter"], 13);
    assert_eq!(moved.data.values["displayName"], "new");
    assert_history_represented(&history, &fixture.journal().preferenceHistory().await.unwrap());
    fixture.apply(&history).await;
    assert_eq!(
        fixture.value("counter").await,
        Some(json!(13)),
        "covered increments must not be replayed twice"
    );
}

/// Deliberately violates state conversion when a transaction's real source is available.
fn invalid_migration_store(host: Arc<dyn RuntimeStorageHost>, path: &str) -> PreferencesDataStore {
    PreferencesDataStore::newWithStorage(host, path)
        .withMigration(2, |_, context| {
            if context.original.is_some() {
                context.after.versions.clear();
            }
            Ok(())
        })
}

/// Rejects an invalid converter with retained source state while unrelated owners continue.
#[tokio::test]
async fn invalid_migration_skips_owner_until_initialization_and_other_owners_continue() {
    let target = Fixture::new();
    let mut legacy = schema();
    legacy.stores[0].open = |host, path| PreferencesDataStore::newWithStorage(host, path).withSchema(1, |_,_|Ok(()));
    PreferenceMerge::applyOperations(target.host.clone(), &legacy, &[], &authored(CURRENT, 1, 10, |state| {
        state.set(&stringPreferencesKey("x"), "committed")
    }).await, |_,_|true).await.unwrap();
    let before = target.store().syncSnapshot().await.unwrap();
    let bytes = target.host.readBytes(CURRENT).unwrap();
    let invalid = authored(CURRENT, 1, 20, |state| {
        state.set(&stringPreferencesKey("x"), "rejected");
        state.set(&stringPreferencesKey("y"), "atomic sibling");
    }).await;
    let independent = "runtime/config/preferences/independent.preferences.json";
    let ready = authored(independent, 2, 30, |state| {
        state.set(&stringPreferencesKey("ready"), true)
    }).await;
    let mut declarations = schema();
    declarations.stores[0].open = invalid_migration_store;
    let mut other = declarations.stores[0].clone();
    other.path = independent.into();
    other.open = current_store;
    declarations.stores.push(other);
    let originals = invalid.iter().chain(&ready).cloned().collect::<Vec<_>>();
    let outcomes = PreferenceMerge::applyIndependentOperations(
        target.host.clone(),
        &declarations,
        &[],
        &originals,
        |_, _| true,
    ).await;
    assert!(outcomes.iter().any(|outcome| outcome
        .result
        .as_ref()
        .is_err_and(|error| error.contains("violates"))));
    assert_eq!(target.host.readBytes(CURRENT).unwrap(), bytes);
    assert_eq!(target.store().syncSnapshot().await.unwrap(), before);
    assert!(target.journal().pendingOperations().await.unwrap().is_empty());
    assert_eq!(target.journal().skippedOperations().await.unwrap(), invalid);
    assert_eq!(
        current_store(target.host.clone(), independent)
            .data()
            .await
            .unwrap()
            .get(&stringPreferencesKey("ready")),
        Some(&json!(true))
    );
    // A later page for this owner is skipped too, without running the failing migration again.
    let later = authored(CURRENT, 2, 40, |state| state.set(&stringPreferencesKey("z"), "later")).await;
    PreferenceMerge::applyIndependentOperations(target.host.clone(), &declarations, &[], &later, |_,_|true).await;
    assert!(target.journal().pendingOperations().await.unwrap().is_empty());
    let skipped = target.journal().skippedOperations().await.unwrap();
    assert_eq!(skipped.len(), invalid.len() + later.len());
    let exported = target.journal().operationsSince(&operit_store::SyncOperationStore::SyncReceipt::default(), &[], usize::MAX).await.unwrap();
    assert!(skipped.iter().all(|operation|exported.contains(operation)), "skip still relays original identity and order");
    let registry = PreferenceMerge::registry(target.host.clone(), &declarations, &[], |_,_|true).await.unwrap();
    let capture = registry.snapshot(&before.data.owner).await.unwrap();
    let mut authoritative = before.clone();
    authoritative.covered.extend(skipped.iter().map(|operation|operation.opId.clone()));
    assert!(registry.repair(&capture.data.owner, &capture.token().unwrap(), &authoritative).await.unwrap());
    assert!(target.journal().skippedOperations().await.unwrap().is_empty());
    assert_eq!(target.value("x").await, Some(json!("committed")));
    assert_eq!(target.value("y").await, None);
    assert_eq!(target.value("z").await, None);
    let history = target.journal().preferenceHistory().await.unwrap();
    assert!(!history.iter().any(|operation|skipped.contains(operation)));
    assert_history_represented(&skipped, &history);
}

#[tokio::test]
async fn missing_preference_route_is_skipped_without_rewriting_the_original() {
    for path in [None, Some(Value::Null), Some(json!(42)), Some(json!(""))] {
        let target = Fixture::new();
        target.apply(&authored(CURRENT, 2, 10, |state| state.set(&stringPreferencesKey("x"), "committed")).await).await;
        let mut invalid = authored(CURRENT, 2, 20, |state| state.set(&stringPreferencesKey("x"), "rejected")).await;
        match path {
            Some(value) => { invalid[0].payload["storagePath"] = value; }
            None => { invalid[0].payload.as_object_mut().unwrap().remove("storagePath"); }
        }
        target.journal().receiveOperations(&invalid).await.unwrap();
        let declarations = schema();
        let registry = PreferenceMerge::registry(target.host.clone(), &declarations, &invalid, |_,_|true).await.unwrap();
        assert_eq!(registry.apply_pending().await.unwrap().skipped, invalid.len());
        assert!(registry.pending_owners().await.unwrap().is_empty());
        assert_eq!(target.journal().skippedOperations().await.unwrap(), invalid);
        assert_eq!(registry.skipped().await.unwrap()[CURRENT], invalid);
        let before = target.store().syncSnapshot().await.unwrap();
        let mut corrected = before.clone();
        corrected.covered.extend(invalid.iter().map(|op| op.opId.clone()));
        assert!(registry.repair(&before.data.owner, &before.token().unwrap(), &corrected).await.unwrap());
        assert!(target.journal().skippedOperations().await.unwrap().is_empty());
        assert_eq!(target.value("x").await, Some(json!("committed")));
        let manifests = registry.manifests().await.unwrap();
        assert!(manifests.1.is_empty() && manifests.2.is_empty());
        invalid[0].opId = format!("{}:999", invalid[0].originDeviceId);
        invalid[0].sequence = 999;
        invalid[0].entityId = "unrecognizable legacy identity".into();
        invalid[0].payload.as_object_mut().unwrap().remove("storagePath");
        target.journal().receiveOperations(&invalid).await.unwrap();
        let registry = PreferenceMerge::registry(target.host.clone(), &declarations, &invalid, |_,_|true).await.unwrap();
        assert!(registry.pending_owners().await.unwrap().is_empty());
        assert!(registry.skipped().await.unwrap().is_empty());
        assert_eq!(registry.manifests().await.unwrap(), manifests);
        assert_eq!(target.journal().skippedOperations().await.unwrap(), invalid);
        assert_eq!(target.value("x").await, Some(json!("committed")));
    }
}

/// A peer behind the retained window gets a baseline, keeps its own contribution, and rejoins once.
#[tokio::test]
async fn transaction_retention_checkpoint_preserves_live_suffix_and_offline_edits() {
    let source = Fixture::new();
    let peer = Fixture::new();
    let key = stringPreferencesKey("counter");
    let first = authored(CURRENT, 2, 10, |p| p.incrementInteger(&key, 3).unwrap()).await;
    let second = authored(CURRENT, 2, 20, |p| p.incrementInteger(&key, 5).unwrap()).await;
    let live = authored(CURRENT, 2, 30, |p| p.incrementInteger(&key, 7).unwrap()).await;
    let offline = authored(CURRENT, 2, 15, |p| p.incrementInteger(&key, 11).unwrap()).await;
    for ops in [&first, &second, &live] { source.apply(ops).await; }
    peer.apply(&first).await;
    peer.apply(&offline).await;
    let seal = |cutoff| {
        let host = source.host.clone();
        async move {
            PreferenceMerge::seal_expired_transactions(host, &schema(), cutoff, &Default::default()).await.unwrap()
        }
    };
    let before = source.journal().receipt().await.unwrap();
    let export = async |clock: &SyncReceipt| source.journal().operationsSince(clock, &[], usize::MAX).await.unwrap();
    assert_eq!(seal(9).await, 0);
    let before_data = source.store().syncSnapshot().await.unwrap().data;
    assert_eq!(seal(20).await, 1);
    let counts = |fixture: &Fixture| {
        let db = rusqlite::Connection::open_with_flags(fixture.root.join("runtime/sync/transactions.sqlite"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        db.query_row("SELECT (SELECT count(*) FROM preference_additions WHERE path=?1),
            (SELECT sum(json_array_length(entries)) FROM preference_addition_baselines WHERE path=?1)",
            [CURRENT], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))).unwrap()
    };
    assert_eq!(counts(&source), (1, 2));
    assert_eq!(current_store(source.reopen(), CURRENT).syncSnapshot().await.unwrap().data, before_data);
    assert_eq!(seal(20).await, 0);
    assert_eq!(source.value("counter").await, Some(json!(15)));
    assert!(export(&before).await.is_empty(), "a covered peer needs no replacement");
    let page = export(&peer.journal().receipt().await.unwrap()).await;
    assert_eq!(page.len(), 2);
    assert!(page.contains(&live[0]));
    let base = page.iter().find_map(|op| Transaction::compaction::Initialization::decode(op).unwrap()).unwrap();
    assert_eq!(base.data.values["counter"], json!(8));
    assert!(!base.covered.contains(&live[0].opId));
    peer.apply(&page).await;
    peer.apply(&page).await;
    source.apply(&offline).await;
    assert_eq!(peer.value("counter").await, Some(json!(26)));
    assert_eq!(peer.value("counter").await, source.value("counter").await);
    assert!(export(&peer.journal().receipt().await.unwrap()).await.is_empty());
    assert_eq!(counts(&peer), (2, 2));
    // A reset arriving between the two sealed contributions must retain only the later one.
    let reset = authored(CURRENT, 2, 17, |p| p.set(&key, 0)).await;
    for node in [&source, &peer] {
        node.apply(&reset).await;
        assert_eq!(node.value("counter").await, Some(json!(12)));
        assert_eq!(counts(node), (1, 1));
    }
    assert_eq!(seal(30).await, 1);
    assert_eq!(counts(&source), (0, 2));
    assert_eq!(source.store().syncSnapshot().await.unwrap().data, peer.store().syncSnapshot().await.unwrap().data);
}

#[tokio::test]
async fn resetting_transactions_preserves_current_data_and_exports_only_initialization() {
    let target = Fixture::new();
    let committed = authored(CURRENT, 2, 10, |state|state.set(&stringPreferencesKey("x"), "current")).await;
    target.apply(&committed).await;
    let pending = authored(CURRENT, 2, 20, |state|state.set(&stringPreferencesKey("x"), "unapplied")).await;
    let mut orphan = pending[0].clone();
    orphan.opId = format!("{}:999", orphan.originDeviceId);
    orphan.sequence = 999;
    orphan.entityId = "unlocatable".into();
    orphan.payload.as_object_mut().unwrap().remove("storagePath");
    let incoming = pending.iter().cloned().chain([orphan]).collect::<Vec<_>>();
    target.journal().receiveOperations(&incoming).await.unwrap();
    let before = target.store().syncSnapshot().await.unwrap().data;
    let bytes = target.host.readBytes(CURRENT).unwrap();
    let declarations = schema();
    let registry = PreferenceMerge::registry(target.host.clone(), &declarations, &incoming, |_,_|true).await.unwrap();
    assert_eq!(registry.reset_transactions().await.unwrap(), 1);
    assert_eq!(target.host.readBytes(CURRENT).unwrap(), bytes);
    assert_eq!(target.store().syncSnapshot().await.unwrap().data, before);
    assert!(target.journal().pendingOperations().await.unwrap().is_empty());
    assert!(target.journal().skippedOperations().await.unwrap().is_empty());
    let export = target.journal().operationsSince(&SyncReceipt::default(), &[], usize::MAX).await.unwrap();
    assert_eq!(export.len(), 1);
    let initialization = Transaction::compaction::Initialization::decode(&export[0]).unwrap().unwrap();
    assert_eq!(initialization.data, before);
    assert!(pending.iter().all(|op|initialization.covered.contains(&op.opId)));
    target.journal().receiveOperations(&incoming).await.unwrap();
    assert!(target.journal().pendingOperations().await.unwrap().is_empty(), "old originals remain sealed");
    let peer = Fixture::new();
    peer.apply(&export).await;
    assert_eq!(peer.value("x").await, Some(json!("current")));
    assert_eq!(registry.reset_transactions().await.unwrap(), 1);
    assert_eq!(target.journal().operationsSince(&SyncReceipt::default(), &[], usize::MAX).await.unwrap().len(), 1);
}

/// Keeps all owner histories intact when a snapshot cannot be captured.
#[tokio::test]
async fn reset_read_failure_keeps_existing_history() {
    let target = Fixture::new();
    target.apply(&authored(CURRENT, 2, 10, |state|state.set(&stringPreferencesKey("x"), "current")).await).await;
    let declarations = schema();
    let mut registry = PreferenceMerge::registry(target.host.clone(), &declarations, &[], |_,_|true).await.unwrap();
    let before = target.journal().operationsSince(&SyncReceipt::default(), &[], usize::MAX).await.unwrap();
    registry.owners.get_mut(CURRENT).unwrap().snapshot = Some(Box::new(async || Err("injected read failure".into())));
    assert!(registry.reset_transactions().await.is_err());
    assert_eq!(target.journal().operationsSince(&SyncReceipt::default(), &[], usize::MAX).await.unwrap(), before);
    assert_eq!(target.value("x").await, Some(json!("current")));
}

/// Reads later owners' definitions before replacing even the first owner's history.
#[tokio::test]
async fn reset_definition_read_failure_keeps_all_owner_histories() {
    let target = Fixture::new();
    target.apply(&authored(CURRENT, 2, 10, |state|state.set(&stringPreferencesKey("x"), "current")).await).await;
    let second = current_store(target.host.clone(), OLD);
    second.edit(|state|state.set(&stringPreferencesKey("x"), "second")).await.unwrap();
    let mut declarations = schema();
    declarations.stores.push(PreferenceMergeStore::values(OLD, false, current_store));
    let mut registry = PreferenceMerge::registry(target.host.clone(), &declarations, &[], |_,_|true).await.unwrap();
    let before = target.journal().operationsSince(&SyncReceipt::default(), &[], usize::MAX).await.unwrap();
    let first_snapshot = target.store().syncSnapshot().await.unwrap();
    let second_snapshot = second.syncSnapshot().await.unwrap();
    registry.owners.get_mut(OLD).unwrap().definition = Some(Box::new(async || Err("injected definition read failure".into())));
    assert_eq!(registry.reset_transactions().await.unwrap_err(), "injected definition read failure");
    assert_eq!(target.journal().operationsSince(&SyncReceipt::default(), &[], usize::MAX).await.unwrap(), before);
    assert_eq!(target.store().syncSnapshot().await.unwrap(), first_snapshot);
    assert_eq!(second.syncSnapshot().await.unwrap(), second_snapshot);
}

#[tokio::test]
async fn apply_failure_disposition_is_explicit_and_independent_of_diagnostics() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let target = Fixture::new();
    let declarations = schema();
    let operations = authored(CURRENT, 2, 10, |state|state.set(&stringPreferencesKey("x"), 1)).await;
    let mut registry = PreferenceMerge::registry(target.host.clone(), &declarations, &[], |_,_|true).await.unwrap();
    let attempts = Arc::new(AtomicUsize::new(0));
    let calls = attempts.clone();
    registry.owners.get_mut(CURRENT).unwrap().apply = Box::new(async move |_: &[SyncOperation], _: &BTreeMap<String, String>| {
        calls.fetch_add(1, Ordering::SeqCst);
        Err(Transaction::kernel::ApplyError::Retry("database is locked; invalid format".into()))
    });
    for expected in 1..=2 {
        let report = if expected == 1 {
            registry.receive(&operations).await
        } else {
            registry.apply_pending().await
        }.unwrap();
        assert!(!report.errors.is_empty());
        assert_eq!(attempts.load(Ordering::SeqCst), expected);
        assert_eq!(target.journal().pendingOperations().await.unwrap(), operations);
        assert!(target.journal().skippedOperations().await.unwrap().is_empty());
    }
    let (manifests,pending,errors) = registry.manifests().await.unwrap();
    assert!(errors.is_empty());
    assert!(pending.contains(CURRENT));
    assert!(manifests.iter().any(|m|m.owner.path==CURRENT), "pending replay must not hide materialized contents from correction");
    let before = target.store().syncSnapshot().await.unwrap();
    let mut corrected = registry.snapshot(&before.data.owner).await.unwrap();
    assert!(registry.repair(&before.data.owner, &before.token().unwrap(), &corrected).await.is_err(), "pending originals require explicit coverage");
    corrected.covered.extend(operations.iter().map(|op|op.opId.clone()));
    assert!(registry.repair(&before.data.owner, &before.token().unwrap(), &corrected).await.unwrap());
    assert!(target.journal().pendingOperations().await.unwrap().is_empty());
    assert!(registry.receive(&operations).await.unwrap().pending.is_empty(), "covered originals must never re-enter pending");
    assert_eq!(attempts.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn capability_failure_retires_originals_until_correction() {
    let target = Fixture::new();
    let declarations = schema();
    let operations = authored(CURRENT, 2, 10, |state|state.set(&stringPreferencesKey("x"), 1)).await;
    let mut registry = PreferenceMerge::registry(target.host.clone(), &declarations, &[], |_,_|true).await.unwrap();
    registry.journal.receiveOperations(&operations).await.unwrap();
    registry.owners.get_mut(CURRENT).unwrap().apply = Box::new(async |_: &[SyncOperation], _: &BTreeMap<String, String>| {
        Err(Transaction::kernel::ApplyError::Capability("database is locked; invalid format".into()))
    });
    assert_eq!(registry.apply_pending().await.unwrap().skipped, operations.len());
    assert!(target.journal().pendingOperations().await.unwrap().is_empty());
    assert_eq!(target.journal().skippedOperations().await.unwrap(), operations);
}

#[tokio::test]
async fn unregistered_preference_is_ignored_without_opening_or_syncing_its_file() {
    let source = Fixture::new();
    let target = Fixture::new();
    let path = "runtime/config/preferences/unknown.preferences.json";
    PreferencesDataStore::newWithStorage(source.host.clone(),path)
        .edit(|state|state.set(&stringPreferencesKey("x"), "authority")).await.unwrap();
    let operations = source.journal().operationsSince(
        &operit_store::SyncOperationStore::SyncReceipt::default(), &[], usize::MAX).await.unwrap();
    target.host.writeBytesAtomically(path,b"user file; not preference JSON").unwrap();
    let declarations = PreferenceMergeSchema::default();
    let registry = PreferenceMerge::registry(target.host.clone(), &declarations, &[], |_,_|true).await.unwrap();
    let report = registry.receive(&operations).await.unwrap();
    assert!(report.errors.is_empty() && report.pending.is_empty());
    assert!(target.journal().skippedOperations().await.unwrap().is_empty());
    assert!(registry.manifests().await.unwrap().0.is_empty());
    assert!(target.journal().operationsSince(&operit_store::SyncOperationStore::SyncReceipt::default(), &[], usize::MAX).await.unwrap().is_empty());
    assert_eq!(target.host.readBytes(path).unwrap(),b"user file; not preference JSON");
}

/// Declares both physical owners until the layout migration records their shared destination.
fn layout_schema() -> PreferenceMergeSchema {
    let mut declarations = schema();
    declarations.stores.push(PreferenceMergeStore::values(OLD, false,
        |host, path| PreferencesDataStore::newWithStorage(host, path).withSchema(1, |_, _| Ok(()))));
    declarations
}

/// Replays pre-layout transactions without retiring the other still-declared owner.
async fn apply_before_layout(target: &Fixture, operations: &[SyncOperation]) {
    PreferenceMerge::applyOperations(
        target.host.clone(),
        &layout_schema(),
        &[],
        operations,
        |_, _| true,
    )
    .await
    .unwrap();
}

async fn move_old(target: &Fixture) {
    PreferenceLayout::new(target.host.clone(), LAYOUT)
        .withSchema(1, |_, migration| {
            migration.moveFile(OLD, &current_store(migration.storage.clone(), CURRENT))
        })
        .prepare()
        .await
        .unwrap();
}

#[tokio::test]
async fn layout_with_existing_destination_commutes_with_old_path_transactions() {
    let old = authored(OLD, 1, 10, |state| {
        state.set(&stringPreferencesKey("name"), "old");
        state.set(&stringPreferencesKey("sourceOnly"), true);
    }).await;
    let destination = authored(CURRENT, 2, 20, |state| {
        state.set(&stringPreferencesKey("displayName"), "destination");
        state.set(&stringPreferencesKey("destinationOnly"), true);
    }).await;
    let transaction = authored(OLD, 1, 30, |state| {
        state.set(&stringPreferencesKey("name"), "later");
        state.set(&stringPreferencesKey("atomicSibling"), true);
    }).await;
    let left = Fixture::new();
    let right = Fixture::new();
    for target in [&left, &right] {
        apply_before_layout(target, &old).await;
        apply_before_layout(target, &destination).await;
        let old = PreferencesDataStore::newWithStorage(target.host.clone(), OLD)
            .withSchema(1, |_, _| Ok(()));
        let checkpoint = old.syncSnapshot().await.unwrap();
        old.repairSyncedSnapshot(&checkpoint.token().unwrap(), &checkpoint)
            .await
            .unwrap();
        let checkpoint = target.store().syncSnapshot().await.unwrap();
        target
            .store()
            .repairSyncedSnapshot(&checkpoint.token().unwrap(), &checkpoint)
            .await
            .unwrap();
    }
    // m_L(Apply(A,T)) = Apply(m_L(A),m_L(T)), with both physical owners in A.
    apply_before_layout(&left, &transaction).await;
    move_old(&left).await;
    move_old(&right).await;
    right.apply(&transaction).await;
    let a = left.store().syncSnapshot().await.unwrap();
    let b = right.store().syncSnapshot().await.unwrap();
    assert_eq!(
        a.data, b.data,
        "layout migration must commute when its destination already exists"
    );
    let business_ids = |snapshot: &Transaction::Snapshot| {
        snapshot
            .covered
            .iter()
            .filter(|id| !id.starts_with("~init:"))
            .cloned()
            .collect::<std::collections::BTreeSet<_>>()
    };
    assert_eq!(
        business_ids(&a),
        business_ids(&b),
        "both histories cover the same business edits"
    );
    assert_eq!(a.data.values["displayName"], "later");
    assert_eq!(a.data.values["sourceOnly"], true);
    assert_eq!(a.data.values["destinationOnly"], true);
    assert_eq!(a.data.values["atomicSibling"], true);
    let before = a.clone();
    // Retrying an interrupted move must retain edits made after its first commit.
    left.store()
        .edit(|state| state.set(&stringPreferencesKey("afterMove"), true))
        .await
        .unwrap();
    PreferenceLayout::new(
        left.host.clone(),
        "runtime/sync/retry-layout.preferences.json",
    )
    .withSchema(1, |_, migration| {
        migration.moveFile(OLD, &current_store(migration.storage.clone(), CURRENT))
    })
    .prepare()
    .await
    .unwrap();
    assert_eq!(left.value("afterMove").await, Some(json!(true)));
    assert!(left
        .store()
        .syncSnapshot()
        .await
        .unwrap()
        .covered
        .is_superset(&before.covered));
}

#[tokio::test]
async fn interrupted_occupied_layout_deduplicates_shared_increments_and_retains_newer_edits() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let target = Fixture::new();
    apply_before_layout(
        &target,
        &authored(OLD, 1, 10, |state| {
            state.set(&stringPreferencesKey("counter"), 10)
        }).await,
    ).await;
    apply_before_layout(
        &target,
        &authored(OLD, 1, 50, |state| {
            state
                .incrementInteger(&stringPreferencesKey("counter"), 3)
                .unwrap();
        }).await,
    ).await;
    let source =
        PreferencesDataStore::newWithStorage(target.host.clone(), OLD).withSchema(1, |_, _| Ok(()));
    let mut shared = source.syncSnapshot().await.unwrap();
    Transaction::Migrations {
        owners: std::collections::BTreeMap::from([(
            CURRENT.into(),
            Transaction::Owner {
                backend: Transaction::Backend::DataStore,
                path: CURRENT.into(),
                format: 2,
                layout: 1,
            },
        )]),
        layouts: std::collections::BTreeMap::from([(OLD.into(), CURRENT.into())]),
        formats: std::collections::BTreeMap::from([((CURRENT.into(), 1), vec![])]),
    }
    .migrate_data(&mut shared.data)
    .unwrap();
    target.store().prepareSync().await.unwrap();
    let capture = target.store().syncSnapshot().await.unwrap();
    target
        .store()
        .repairSyncedSnapshot(&capture.token().unwrap(), &shared)
        .await
        .unwrap();
    apply_before_layout(&target, &authored(CURRENT, 2, 70, |state| {
        state
            .incrementInteger(&stringPreferencesKey("counter"), 2)
            .unwrap();
    }).await).await;
    assert_eq!(target.value("counter").await, Some(json!(15)));
    let fail = Arc::new(AtomicBool::new(true));
    let interrupted = fail.clone();
    let layout =
        PreferenceLayout::new(target.host.clone(), LAYOUT).withSchema(1, move |_, migration| {
            migration.moveFile(OLD, &current_store(migration.storage.clone(), CURRENT))?;
            let interrupted = interrupted.clone();
            migration.run(Box::pin(async move {
                if interrupted.load(Ordering::SeqCst) {
                    return Err(PreferencesDataStoreError::Message(
                        "interrupted after destination commit".into(),
                    ));
                }
                Ok(())
            }));
            Ok(())
        });
    let history = target.journal().preferenceHistory().await.unwrap();
    assert!(layout.prepare().await.is_err());
    assert_eq!(target.value("counter").await, Some(json!(15)));
    assert!(!target.host.exists(LAYOUT).unwrap());
    assert!(!operit_store::PreferenceLayout::routes(target.host.clone())
        .unwrap()
        .contains_key(OLD));
    target
        .store()
        .edit(|state| state.set(&stringPreferencesKey("afterFailure"), true))
        .await
        .unwrap();
    let checkpoint = target.store().syncSnapshot().await.unwrap();
    let retry_history = target.journal().preferenceHistory().await.unwrap();
    fail.store(false, Ordering::SeqCst);
    layout.prepare().await.unwrap();
    layout.prepare().await.unwrap();
    assert_eq!(target.value("counter").await, Some(json!(15)));
    assert_eq!(target.value("afterFailure").await, Some(json!(true)));
    assert_eq!(target.store().syncSnapshot().await.unwrap().data, checkpoint.data);
    assert!(checkpoint
        .covered
        .is_subset(&target.store().syncSnapshot().await.unwrap().covered));
    assert_history_represented(
        &retry_history,
        &target.journal().preferenceHistory().await.unwrap(),
    );
    assert_history_represented(&history, &retry_history);
    assert!(retry_history
        .iter()
        .any(|op| op.payload["key"] == "afterFailure"));
}

#[tokio::test]
async fn occupied_layout_and_routed_object_fields_agree_after_destination_deletion() {
    let source = authored(OLD, 1, 10, |state| {
        state.set(
            &stringPreferencesKey("profile"),
            json!({"name":"old","obsolete":true}),
        );
    }).await;
    let deleting = Fixture::new();
    deleting
        .store()
        .edit(|state| {
            state.set(&stringPreferencesKey("profile"), json!({}));
        })
        .await
        .unwrap();
    deleting
        .store()
        .edit(|state| state.remove(&stringPreferencesKey("profile")))
        .await
        .unwrap();
    let mut deletion = deleting
        .journal()
        .preferenceHistory()
        .await
        .unwrap()
        .pop()
        .unwrap();
    assert_eq!(deletion.operation, "delete");
    deletion.createdAt = 20;
    deletion.payload["logicalTime"] = json!(20);
    let deletion = vec![deletion];
    for revision in [15, 30] {
        let field = authored(OLD, 1, revision, |state| {
            state
                .setObjectField(&stringPreferencesKey("profile"), "name", json!("new"))
                .unwrap();
        }).await;
        let left = Fixture::new();
        let right = Fixture::new();
        for target in [&left, &right] {
            apply_before_layout(target, &source).await;
            apply_before_layout(target, &deletion).await;
        }
        apply_before_layout(&left, &field).await;
        move_old(&left).await;
        move_old(&right).await;
        right.apply(&field).await;
        let a = left.store().syncSnapshot().await.unwrap();
        let b = right.store().syncSnapshot().await.unwrap();
        assert_eq!(a.data, b.data);
        let business_ids = |snapshot: &Transaction::Snapshot| {
            snapshot
                .covered
                .iter()
                .filter(|id| !id.starts_with("~init:"))
                .cloned()
                .collect::<std::collections::BTreeSet<_>>()
        };
        assert_eq!(
            business_ids(&a),
            business_ids(&b),
            "both histories cover the same business edits"
        );
        assert_eq!(
            left.value("profile").await,
            if revision > 20 {
                Some(json!({"name":"new"}))
            } else {
                None
            }
        );
    }
}

#[tokio::test]
async fn dynamic_space_owners_recover_pending_history_without_schema_registration() {
    use operit_store::SyncOperationStore::SyncOperationSemantics;
    use operit_util::RuntimeStorageLayout::*;
    let fixture = Fixture::new();
    let originals = [
        RUNTIME_SPACE_MEMBERS_DIR_PATH,
        RUNTIME_SPACE_DEVICE_PROFILES_DIR_PATH,
        RUNTIME_SPACE_DEVICE_PRESENCE_DIR_PATH,
    ]
    .into_iter()
    .enumerate()
    .map(|(index, directory)| {
        let path = format!("{directory}/old-peer.preferences.json");
        let record = json!({"nodeId":"old-peer","updatedAt":index});
        SyncOperation {
            opId: format!("old-peer:{}", index + 1),
            originDeviceId: "old-peer".into(),
            sequence: index as i64 + 1,
            domain: "preferences".into(),
            entityType: "entry".into(),
            entityId: serde_json::to_string(&(&path, "record")).unwrap(),
            operation: "set".into(),
            semantics: SyncOperationSemantics::EntityState,
            payload: json!({"storagePath":path,"key":"record","value":record.to_string(),
                "formatVersion":1,"encrypted":false}),
            createdAt: index as i64 + 1,
            schemaVersion: 1,
        }
    })
    .collect::<Vec<_>>();
    fixture.journal().receiveOperations(&originals).await.unwrap();
    for _ in 0..2 {
        let schema = PreferenceMergeSchema::default();
        let registry =
            PreferenceMerge::registry(fixture.reopen(), &schema, [], |_, _| true).await.unwrap();
        // A retry with no incoming batch must discover owners from the durable journal.
        let report = registry.receive(&[]).await.unwrap();
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert!(report.pending.is_empty());
        let (snapshots, pending, errors) = registry.snapshots().await.unwrap();
        assert!(pending.is_empty());
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(snapshots.len(), originals.len());
        for (index, operation) in originals.iter().enumerate() {
            let path = operation.payload["storagePath"].as_str().unwrap();
            let snapshot = snapshots
                .iter()
                .find(|snapshot| snapshot.data.owner.path == path)
                .unwrap();
            assert_eq!(
                snapshot.data.values["record"],
                json!({"nodeId":"old-peer","updatedAt":index})
            );
            assert!(snapshot.covered.contains(&operation.opId));
        }
    }
    assert_eq!(fixture.journal().preferenceHistory().await.unwrap(), originals);
}

#[test]
fn dynamic_space_owners_only_accept_declared_record_paths() {
    use operit_util::RuntimeStorageLayout::*;
    let schema = PreferenceMergeSchema::default();
    for path in [
        format!("{RUNTIME_SPACE_MEMBERS_DIR_PATH}/.hidden.preferences.json"),
        format!("{RUNTIME_SPACE_MEMBERS_DIR_PATH}/nested/peer.preferences.json"),
        format!("{RUNTIME_SPACE_MEMBERS_DIR_PATH}/peer.json"),
        CHARACTER_CARDS_PREFERENCES_PATH.into(),
        format!("{DATA_MEMORY_CHARACTERS_DIR_PATH}/default_character/settings/memory_search_settings.preferences.json"),
    ] {
        assert!(schema.owner(&path).unwrap().is_none(), "{path}");
    }
}

#[tokio::test]
async fn file_correction_seals_both_histories_and_future_edits_start_from_the_copied_file() {
    let source = Fixture::new();
    let target = Fixture::new();
    let old = authored(CURRENT, 2, 40, |values| {
        values.set(&stringPreferencesKey("discarded"), "old history")
    }).await;
    let new = authored(CURRENT, 2, 50, |values| {
        values.set(&stringPreferencesKey("x"), "original")
    }).await;
    target.apply(&old).await;
    source.apply(&new).await;
    // The materialized file is authoritative even when it cannot be reconstructed from history.
    let bytes =
        b"{\n  \"x\": \"repaired file\",\n  \"__operit_preferences_schema_version\": 2\n}\n";
    source.host.writeBytesAtomically(CURRENT, bytes).unwrap();
    let a = source.store().syncSnapshot().await.unwrap();
    let b = target.store().syncSnapshot().await.unwrap();
    let file =
        Transaction::preference::file_snapshot(&source.store(), &a.token().unwrap()).await.unwrap();
    let mut baseline = a.clone();
    baseline.covered.extend(b.covered.iter().cloned());
    for (fixture, expected) in [(&target, b.token().unwrap()), (&source, a.token().unwrap())] {
        assert!(Transaction::preference::repair_file(
            &fixture.store(),
            &expected,
            &baseline,
            Some(&file)
        )
        .await
        .unwrap());
        assert_eq!(fixture.host.readBytes(CURRENT).unwrap(), bytes);
        let reopened = current_store(fixture.reopen(), CURRENT);
        assert!(baseline
            .covered
            .is_subset(&reopened.syncSnapshot().await.unwrap().covered));
        apply(fixture.reopen(), &old).await;
        apply(fixture.reopen(), &new).await;
        assert_eq!(
            reopened.data().await.unwrap().get(&stringPreferencesKey("x")),
            Some(&json!("repaired file"))
        );
        assert!(reopened
            .data()
            .await
            .unwrap()
            .get(&stringPreferencesKey("discarded"))
            .is_none());
    }
    let next = authored(CURRENT, 2, 60, |values| {
        values.set(&stringPreferencesKey("y"), "future edit")
    }).await;
    for fixture in [&source, &target] {
        apply(fixture.reopen(), &next).await;
    }
    let a = current_store(source.reopen(), CURRENT)
        .syncSnapshot()
        .await
        .unwrap();
    let b = current_store(target.reopen(), CURRENT)
        .syncSnapshot()
        .await
        .unwrap();
    assert_eq!(a.data, b.data);
    assert_eq!(a.data.values["x"], json!("repaired file"));
    assert_eq!(a.data.values["y"], json!("future edit"));
    assert!(!a.data.values.contains_key("discarded"));
}

#[tokio::test]
async fn equal_files_with_a_half_committed_baseline_do_not_require_another_full_transfer() {
    let source = Fixture::new();
    let target = Fixture::new();
    let source_history = authored(CURRENT, 2, 50, |values| {
        values.set(&stringPreferencesKey("x"), "source")
    }).await;
    let target_history = authored(CURRENT, 2, 40, |values| {
        values.set(&stringPreferencesKey("old"), "superseded")
    }).await;
    source.apply(&source_history).await;
    target.apply(&target_history).await;
    let a = source.store().syncSnapshot().await.unwrap();
    let b = target.store().syncSnapshot().await.unwrap();
    let mut baseline = a.clone();
    baseline.covered.extend(b.covered.iter().cloned());
    assert!(target
        .store()
        .repairSyncedSnapshot(&b.token().unwrap(), &baseline)
        .await
        .unwrap());
    // Simulate disconnection before the source installs its new baseline.
    let manifests = async |fixture: &Fixture| {
        let schema = schema();
        let registry =
            PreferenceMerge::registry(fixture.reopen(), &schema, [], |_, _| true).await.unwrap();
        let manifests = registry.manifests().await.unwrap().0;
        manifests
            .into_iter()
            .find(|m| m.owner.path == CURRENT)
            .unwrap()
    };
    let local = manifests(&source).await;
    let remote = manifests(&target).await;
    assert_eq!(local.digest, remote.digest);
    assert_ne!(
        source.store().syncSnapshot().await.unwrap().covered,
        target.store().syncSnapshot().await.unwrap().covered
    );
    assert_eq!(
        Transaction::compare_manifests(&local, &remote).unwrap(),
        Transaction::Source::Equal
    );
    // Resuming the already captured correction still commits its exact coverage.
    let reopened = current_store(source.reopen(), CURRENT);
    assert!(reopened
        .repairSyncedSnapshot(&a.token().unwrap(), &baseline)
        .await
        .unwrap());
    assert_eq!(
        Transaction::compare_manifests(&manifests(&source).await, &manifests(&target).await).unwrap(),
        Transaction::Source::Equal
    );
    source.apply(&target_history).await;
    target.apply(&source_history).await;
    assert_eq!(
        source.store().syncSnapshot().await.unwrap().data,
        target.store().syncSnapshot().await.unwrap().data
    );
}

#[tokio::test]
async fn independent_preference_histories_with_equal_file_values_need_no_correction() {
    let a = Fixture::new();
    let b = Fixture::new();
    a.apply(&authored(CURRENT, 2, 20, |values| {
        values.set(&stringPreferencesKey("x"), "same")
    }).await).await;
    b.apply(&authored(CURRENT, 2, 40, |values| {
        values.set(&stringPreferencesKey("x"), "same")
    }).await).await;
    let a_snapshot = a.store().syncSnapshot().await.unwrap();
    let b_snapshot = b.store().syncSnapshot().await.unwrap();
    assert_eq!(a_snapshot.data.values, b_snapshot.data.values);
    assert_ne!(a_snapshot.data.revision, b_snapshot.data.revision);
    assert_ne!(a_snapshot.covered, b_snapshot.covered);
    assert!(Transaction::compare(&a_snapshot, &b_snapshot)
        .unwrap()
        .is_none());
    // Only an actual difference in the persisted values makes this a correction target.
    b.store()
        .edit(|values| values.set(&stringPreferencesKey("x"), "different"))
        .await
        .unwrap();
    assert!(
        Transaction::compare(&a_snapshot, &b.store().syncSnapshot().await.unwrap())
            .unwrap()
            .is_some()
    );
}

/// Retires covered assignments only for an owner whose replay is independent of history.
#[tokio::test]
async fn compaction_retires_only_fully_covered_atomic_preferences_and_keeps_receipts() {
    let first = authored(CURRENT, 0, 10, |p| {
        p.set(&stringPreferencesKey("x"), "A");
        p.set(&stringPreferencesKey("y"), 1);
    }).await;
    let second = authored(CURRENT, 0, 20, |p| p.set(&stringPreferencesKey("x"), "AB")).await;
    let third = authored(CURRENT, 0, 30, |p| p.set(&stringPreferencesKey("y"), 2)).await;
    let compacted = Fixture::with_store(plain_store);
    compacted.apply(&first).await;
    compacted.apply(&second).await;
    assert_eq!(
        compacted.journal().preferenceHistory().await.unwrap().len(),
        2,
        "the first transaction still owns y"
    );
    compacted.apply(&third).await;
    let history = compacted.journal().preferenceHistory().await.unwrap();
    assert_eq!(history.len(), 2);
    assert!(!history.iter().any(|op| op.opId == first[0].opId));
    assert!(compacted
        .journal()
        .receipt()
        .await
        .unwrap()
        .containsSequence(&first[0].originDeviceId, first[0].sequence));
    compacted.apply(&first).await;
    assert_eq!(
        compacted.journal().preferenceHistory().await.unwrap(),
        history,
        "redelivery cannot restore a retired payload"
    );
    let mut forged = first[0].clone();
    forged.createdAt += 1;
    assert!(compacted.journal().receiveOperations(&[forged]).await.is_err());
    let original = first
        .into_iter()
        .chain(second)
        .chain(third)
        .collect::<Vec<_>>();
    for revision in [5, 15, 25, 35] {
        let external = authored(CURRENT, 0, revision, |p| {
            p.set(&stringPreferencesKey("x"), "external")
        }).await;
        let a = Fixture::with_store(plain_store);
        let b = Fixture::with_store(plain_store);
        a.apply(&original).await;
        a.apply(&external).await;
        b.apply(&history).await;
        b.apply(&external).await;
        assert_eq!(
            a.store().syncSnapshot().await.unwrap().data,
            b.store().syncSnapshot().await.unwrap().data
        );
    }
}

/// Compacts a plain owner's local writes and replays corrections to empty and offline peers.
#[tokio::test]
async fn local_preference_writes_stay_compact_and_initialization_reaches_empty_and_offline_peers() {
    let source = Fixture::with_store(plain_store);
    source.apply(&[]).await; // Register the owner's plain assignment policy before writing.
    for index in 0..50 {
        source
            .store()
            .edit(|p| p.set(&stringPreferencesKey("x"), index))
            .await
            .unwrap();
    }
    assert_eq!(source.journal().preferenceHistory().await.unwrap().len(), 1);
    let before = source.store().syncSnapshot().await.unwrap();
    let offline = Fixture::with_store(plain_store);
    offline.apply(&source.journal().preferenceHistory().await.unwrap()).await;
    offline
        .store()
        .edit(|p| p.set(&stringPreferencesKey("offline"), true))
        .await
        .unwrap();
    // Simulate a damaged file and an explicitly selected authoritative replacement.
    let mut authority = before.clone();
    authority.data.values.insert("x".into(), json!("repaired"));
    assert!(source
        .store()
        .repairSyncedSnapshot(&before.token().unwrap(), &authority)
        .await
        .unwrap());
    let initialized = source.journal().preferenceHistory().await.unwrap();
    assert_eq!(initialized.len(), 1);
    assert!(
        Transaction::compaction::Initialization::decode(&initialized[0])
            .unwrap()
            .is_some()
    );
    let empty = Fixture::with_store(plain_store);
    empty.apply(&initialized).await;
    assert_eq!(empty.store().syncSnapshot().await.unwrap().data, authority.data);
    offline.apply(&initialized).await;
    assert_eq!(offline.value("x").await, Some(json!("repaired")));
    assert_eq!(offline.value("offline").await, Some(json!(true)));
    source.apply(&offline.journal().preferenceHistory().await.unwrap()).await;
    assert_eq!(
        source.store().syncSnapshot().await.unwrap().data,
        offline.store().syncSnapshot().await.unwrap().data
    );
    let receipt = source.journal().receipt().await.unwrap();
    assert!(source
        .journal()
        .operationsSince(&receipt, &[], 100)
        .await
        .unwrap()
        .is_empty());
}

/// Compacts plain owners while retaining the source history required by opaque migrations.
#[tokio::test]
async fn compaction_policy_preserves_history_for_opaque_migrations() {
    for (fixture, retained, after_edit) in [(Fixture::with_store(plain_store), 1, 1), (Fixture::new(), 30, 31)] {
        for index in 0..30 {
            fixture.store().edit(|p| p.set(&stringPreferencesKey("x"), index)).await.unwrap();
        }
        let original = fixture.store().syncSnapshot().await.unwrap().data;
        let history = fixture.journal().preferenceHistory().await.unwrap();
        assert_eq!(history.len(), 30);
        for _ in 0..2 {
            fixture.apply(&[]).await;
            assert_eq!(fixture.journal().preferenceHistory().await.unwrap().len(), retained);
            assert_eq!(fixture.store().syncSnapshot().await.unwrap().data, original);
        }
        let receipt = fixture.journal().receipt().await.unwrap();
        assert!(history.iter().all(|op|receipt.containsSequence(&op.originDeviceId, op.sequence)));
        fixture.store().edit(|p|p.set(&stringPreferencesKey("x"), 30)).await.unwrap();
        assert_eq!(fixture.journal().preferenceHistory().await.unwrap().len(), after_edit);
    }
}

#[tokio::test]
async fn unfinished_legacy_import_conflict_is_sealed_without_relaxing_identity_checks() {
    let source = Fixture::new();
    source.host.writeBytesAtomically(CURRENT, br#"{"x":"original"}"#).unwrap();
    let snapshot = PreferencesDataStore::newWithStorage(source.host.clone(), CURRENT).syncSnapshot().await.unwrap();
    let original = source.journal().preferenceHistory().await.unwrap().remove(0);
    let target = Fixture::new();
    target.journal().appendOperations(std::slice::from_ref(&original)).await.unwrap();
    let mut conflicting = original.clone();
    conflicting.payload["value"] = json!("recovered");
    let intent = json!({"x":"recovered", "__operit_preferences_schema_version":snapshot.data.owner.format,
        "__operit_transaction_commit":{"id":"interrupted-import", "originals":[conflicting.clone()],
            "completed":[], "covered":snapshot.covered, "aliases":{}, "deleted":[],
            "revision":snapshot.data.revision, "versions":snapshot.data.versions, "generation":0}});
    target.host.writeBytesAtomically(CURRENT, &serde_json::to_vec(&intent).unwrap()).unwrap();
    let restored = PreferencesDataStore::newWithStorage(target.host.clone(), CURRENT).syncSnapshot().await.unwrap();
    assert_eq!(restored.data.values["x"], json!("recovered"));
    assert!(restored.covered.contains(&original.opId));
    let history = target.journal().preferenceHistory().await.unwrap();
    assert_eq!(history.len(), 1);
    assert!(Transaction::compaction::Initialization::decode(&history[0]).unwrap().is_some());
    assert!(target.journal().appendOperations(&[conflicting]).await.is_err());
}

/// Local commits use the same hierarchical whole-transaction proof as remote
/// replay, and compacted originals remain acknowledged on repeated delivery.
#[tokio::test]
async fn local_nested_updates_and_increments_retire_only_after_all_atomic_effects_are_covered() {
    let source = Fixture::with_store(plain_store);
    source.apply(&[]).await;
    source
        .store()
        .edit(|p| {
            p.set(
                &stringPreferencesKey("settings"),
                json!({"theme":0,"keep":"initial"}),
            );
            p.set(&stringPreferencesKey("counter"), 0);
        })
        .await
        .unwrap();
    for n in 1..=24 {
        source
            .store()
            .try_edit_result(|p| {
                p.setObjectField(&stringPreferencesKey("settings"), "theme", json!(n))?;
                p.incrementInteger(&stringPreferencesKey("counter"), 1)
            })
            .await
            .unwrap();
    }
    let originals = source.journal().preferenceHistory().await.unwrap();
    assert_eq!(
        originals.len(),
        25,
        "every increment is still a live atomic effect"
    );
    source
        .store()
        .edit(|p| {
            p.set(&stringPreferencesKey("settings"), json!({"theme":"final"}));
            p.set(&stringPreferencesKey("counter"), 100);
        })
        .await
        .unwrap();
    let compacted = source.journal().preferenceHistory().await.unwrap();
    assert_eq!(
        compacted.len(),
        1,
        "the final parent assignments cover every previous effect"
    );
    let empty = Fixture::with_store(plain_store);
    empty.apply(&compacted).await;
    assert_eq!(empty.value("settings").await, Some(json!({"theme":"final"})));
    assert_eq!(empty.value("counter").await, Some(json!(100)));
    source.apply(&originals).await;
    empty.apply(&originals).await;
    assert_eq!(
        source.store().syncSnapshot().await.unwrap().data,
        empty.store().syncSnapshot().await.unwrap().data
    );
    assert_eq!(source.journal().preferenceHistory().await.unwrap(), compacted);
    let receipt = source.journal().receipt().await.unwrap();
    for original in originals {
        assert!(receipt.containsSequence(&original.originDeviceId, original.sequence));
    }
}

/// Uses the same catalog contract as model configurations, with synthetic data.
fn model_catalog_schema() -> PreferenceMergeSchema {
    use operit_host_api::PluginStorage::StoragePreferencesMergeCatalog;
    PreferenceMergeSchema { stores: vec![PreferenceMergeStore {
        path: operit_util::RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH.into(),
        encrypted: false,
        open: |host, path| PreferencesDataStore::newWithStorage(host, path),
        merge: StoragePreferencesMergeDescriptor { version: 1,
            catalog: Some(StoragePreferencesMergeCatalog {
                key_prefix: "provider_".into(), key_suffix: "".into(),
                identity_field: "id".into(), name_field: "name".into(),
                ignored_fields: vec!["createdAt".into(), "updatedAt".into()],
                retired_keys: vec!["provider_list".into()],
            }),
            references: vec![], projection: None },
    }] }
}

async fn assert_catalog_archive_retention(count: u32, models: u32) {
    let fixture = Fixture::new();
    let declaration = model_catalog_schema();
    let owner = &declaration.stores[0];
    let path = owner.path.as_str();
    let store = (owner.open)(fixture.host.clone(), path);
    let key = stringPreferencesKey("provider_diagnostic");
    let started = std::time::Instant::now();
    let provider = |revision: u32| json!({"id":"diagnostic", "name":"Fixture provider", "models": (0..models).map(|index| json!({
        "id":format!("model-{index}"), "name":format!("Model {index}"), "description":format!("{revision:04}-{index:04}-{}", "x".repeat(290)),
        "capabilitiesOverride":{"toolCall":true,"directImage":false}, "parameters":{"temperature":0.7},
    })).collect::<Vec<_>>() });
    let db_path = fixture.root.join("runtime/sync/transactions.sqlite");
    // Build each immutable original through the real preference write path.
    for revision in 0..count {
        store.edit(|p| p.set(&key, provider(revision))).await.unwrap();
    }
    let counts = || {
        let db = rusqlite::Connection::open_with_flags(&db_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
        let result = db.query_row("SELECT count(*),COALESCE(sum(length(original)),0) FROM originals WHERE target=?1 AND domain='preferences'", [path], |r| Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?))).unwrap();
        let integrity: String = db.query_row("PRAGMA quick_check", [], |r| r.get(0)).unwrap();
        assert_eq!(integrity,"ok");
        result
    };
    let hwm = || std::fs::read_to_string("/proc/self/status").unwrap_or_default().lines().filter(|line| line.starts_with("VmHWM:") || line.starts_with("VmRSS:")).collect::<Vec<_>>().join(", ");
    let before = counts();
    let before_receipt = fixture.journal().receipt().await.unwrap();
    let before_snapshot = store.syncSnapshot().await.unwrap();
    assert_eq!(before_snapshot.data.values["provider_diagnostic"], provider(count-1));
    assert_eq!(before.0, i64::from(count));
    assert_eq!(before_snapshot.covered.len(), count as usize);
    eprintln!("catalog archive before {before:?}, {} (write {:?})", hwm(), started.elapsed());
    let reopened = fixture.reopen();
    let current = (owner.open)(reopened.clone(), path);
    assert_eq!(current.data().await.unwrap().get(&key),Some(&provider(count-1)));
    assert_eq!(PreferenceMerge::seal_expired_transactions(reopened.clone(), &declaration, 0, &Default::default()).await.unwrap(),0);
    assert_eq!(counts(),before);
    let start = std::time::Instant::now();
    let sealed = PreferenceMerge::seal_expired_transactions(reopened.clone(), &declaration, i64::MAX, &Default::default()).await.unwrap();
    let after = counts();
    eprintln!("catalog archive after {after:?}, {} (seal {:?})", hwm(), start.elapsed());
    assert_eq!(sealed,1);
    assert_eq!(after.0,1);
    let post = current.syncSnapshot().await.unwrap();
    assert_eq!(before_snapshot.data,post.data);
    assert!(before_snapshot.covered.is_subset(&post.covered));
    let journal = SyncOperationStore::new(reopened,"runtime/sync");
    assert!(journal.operationsSince(&before_receipt, &[], usize::MAX).await.unwrap().is_empty());
    let peer = Fixture::new();
    let page = journal.operationsSince(&SyncReceipt::default(), &[], usize::MAX).await.unwrap();
    assert_eq!(page.len(),1);
    let checkpoint = Transaction::compaction::Initialization::decode(&page[0]).unwrap().unwrap();
    assert!(before_snapshot.covered.is_subset(&checkpoint.covered));
    PreferenceMerge::applyOperations(peer.host.clone(), &declaration, &[], &page, |_,_|true).await.unwrap();
    PreferenceMerge::applyOperations(peer.host.clone(), &declaration, &[], &page, |_,_|true).await.unwrap();
    let peer_store = (owner.open)(peer.reopen(), path);
    assert_eq!(peer_store.data().await.unwrap().get(&key),Some(&provider(count-1)));
    assert!(journal.operationsSince(&peer.journal().receipt().await.unwrap(), &[], usize::MAX).await.unwrap().is_empty());
    assert_eq!(PreferenceMerge::seal_expired_transactions(fixture.host.clone(), &declaration, i64::MAX, &Default::default()).await.unwrap(),0);
}

#[tokio::test]
async fn fully_expired_catalog_history_preserves_snapshot_and_receipt() {
    assert_catalog_archive_retention(8, 32).await;
}

/// Opt-in stress test for large preference archives; run alone to compare peak RSS.
#[tokio::test]
#[ignore = "large native SQLite fixture for memory diagnostics"]
async fn fully_expired_large_catalog_history_memory() {
    assert_catalog_archive_retention(220, 900).await;
}

/// The full-expiry path must still decode all archived bodies before sealing.
#[tokio::test]
async fn full_expiry_rejects_a_malformed_archived_original() {
    let fixture = Fixture::new();
    let declaration = model_catalog_schema();
    let owner = &declaration.stores[0];
    let path = owner.path.as_str();
    let store = (owner.open)(fixture.host.clone(), path);
    let key = stringPreferencesKey("provider_test");
    for name in ["old", "new"] {
        store.edit(|p| p.set(&key, json!({"id":"test","name":name}))).await.unwrap();
    }
    let receipt = fixture.journal().receipt().await.unwrap();
    let snapshot = store.syncSnapshot().await.unwrap();
    let db = rusqlite::Connection::open(fixture.root.join("runtime/sync/transactions.sqlite")).unwrap();
    // Inject damage only into this isolated fixture, not into production data.
    assert_eq!(db.execute("UPDATE originals SET original='{' WHERE rowid=(SELECT rowid FROM originals WHERE target=?1 ORDER BY sequence LIMIT 1)", [path]).unwrap(), 1);
    let before = fixture.host.readBytes(path).unwrap();
    assert!(PreferenceMerge::seal_expired_transactions(fixture.host.clone(), &declaration, i64::MAX, &Default::default()).await.is_err());
    assert_eq!(db.query_row("SELECT count(*) FROM originals WHERE target=?1", [path], |r| r.get::<_, i64>(0)).unwrap(), 2);
    assert_eq!(fixture.journal().receipt().await.unwrap(),receipt);
    assert_eq!(fixture.host.readBytes(path).unwrap(),before);
    assert_eq!(store.data().await.unwrap().get(&key),snapshot.data.values.get("provider_test"));
}
