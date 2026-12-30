//! DataStore adapter: SQL owns replay/coverage; a file carries only unfinished commit intent.
use super::{
    compaction::Initialization,
    kernel::{FileCommit, OwnerState},
    Data, Journal, Revision, Snapshot,
};
use crate::PreferencesDataStore::{
    self as file, stringPreferencesKey, Preferences, PreferencesDataStore,
    PreferencesDataStoreError as Error, PreferencesSyncedEntry,
};
use crate::SyncOperationStore::SyncOperation;
use std::collections::{BTreeMap, BTreeSet};
use std::{borrow::Cow, sync::Arc};

/// Returns the journal of a synchronized preference file.
fn journal(
    store: &PreferencesDataStore,
) -> Result<&crate::SyncOperationStore::SyncOperationStore, Error> {
    store
        .syncOperationStore
        .as_ref()
        .ok_or_else(|| Error::Message("A node-local file has no transaction owner".into()))
}
/// Lists the current owner and the historical paths routed to it.
fn owner_paths(store: &PreferencesDataStore) -> Result<Vec<String>,Error> {
    let routes = crate::PreferenceLayout::routes(store.storageHost.clone()).map_err(Error::Message)?;
    Ok(std::iter::once(store.storagePath.clone()).chain(routes.into_iter()
        .filter(|(_,target)|target == &store.storagePath).map(|(source,_)|source)).collect())
}

/// Checks for completed originals that the owner's committed coverage does not yet represent.
fn has_unapplied_history(store: &PreferencesDataStore) -> Result<bool, Error> {
    let paths = owner_paths(store)?;
    Ok(journal(store)?.withJournal(|journal| {
        for path in paths {
            if journal.owner_has_unapplied_history(&path, &store.storagePath)? { return Ok(true); }
        }
        Ok(false)
    })?)
}

/// Reads a projected owner's aliases when its file and committed coverage already absorb the inputs.
pub(crate) fn covered_aliases(
    store: &PreferencesDataStore, absorbed: impl FnOnce(&Preferences) -> Result<bool, Error>,
) -> Result<Option<BTreeMap<String, String>>, Error> {
    let _lock = store.lockTransaction();
    if !store.storageHost.exists(&store.storagePath)? { return Ok(None); }
    let values = store.readFromStorage()?;
    let format = PreferencesDataStore::readSchemaVersion(&values)?;
    if values.commit.is_some() || store.schema.as_ref().is_some_and(|schema| schema.currentVersion != format)
        || !absorbed(&values)? { return Ok(None); }
    let paths = owner_paths(store)?;
    Ok(journal(store)?.withJournal(|journal| {
        if journal.prepared_owner_format(&store.storagePath)? != Some(i64::from(format)) {
            return Ok(None);
        }
        for path in paths {
            if journal.owner_has_unapplied_history(&path, &store.storagePath)? { return Ok(None); }
        }
        Ok(Some(journal.preference_aliases(&store.storagePath)?))
    })?)
}

/// A pending preference transaction may still introduce references to synchronized files.
pub fn has_pending_changes(store: &PreferencesDataStore) -> Result<bool, Error> {
    let paths = owner_paths(store)?;
    Ok(journal(store)?.withJournal(|journal| {
        for path in paths {
            if !journal.0.query("SELECT 1 FROM journal_work CROSS JOIN originals USING(id) WHERE target=?1 AND status=1 AND domain='preferences' LIMIT 1",
                vec![super::journal::text(&path)])?.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    })?)
}

/// Copies persisted business values, excluding the format stored in the owner identity.
fn business_values(preferences: &Preferences) -> BTreeMap<String, serde_json::Value> {
    preferences.iterEntries()
        .filter(|(key, _)| *key != file::PREFERENCES_SCHEMA_VERSION_KEY_NAME)
        .map(|(key, value)| (key.to_owned(), value.clone()))
        .collect()
}

/// Combines the file's business values with its journal replay metadata.
fn data(store: &PreferencesDataStore, preferences: &Preferences) -> Result<Data, Error> {
    let version = PreferencesDataStore::readSchemaVersion(preferences)?;
    let mut result = preferences
        .view
        .clone()
        .unwrap_or_else(|| Data::empty(file::preferenceOwner(&store.storagePath, version)));
    result.owner = file::preferenceOwner(&store.storagePath, version);
    result.values = business_values(preferences);
    Ok(result)
}
fn preferences(mut data: Data) -> Preferences {
    let mut result = file::emptyPreferences();
    for (key, value) in std::mem::take(&mut data.values) {
        result.set(&stringPreferencesKey(&key), value);
    }
    result.set(
        &PreferencesDataStore::schemaVersionKey(),
        data.owner.format,
    );
    result.view = Some(data);
    result
}
fn state(store: &PreferencesDataStore) -> Result<Option<OwnerState>, Error> {
    state_for_write(store, true)
}

/// Loads the replay fields required by the pending write and exports any legacy baseline once.
fn state_for_write(store: &PreferencesDataStore, additions: bool) -> Result<Option<OwnerState>, Error> {
    let mut owner = journal(store)?.withJournal(|j| j.owner_state_for_write(&store.storagePath, additions))?;
    if let Some(owner) = &mut owner {
        if let Some(baseline) = owner.legacy_baseline.take() {
            if !baseline.data.values.is_empty() || !baseline.covered.is_empty() || !baseline.data.deleted.is_empty() {
                let operation = super::compaction::Initialization::from_snapshot(baseline).operation("preferences",store.encryption.is_some()).map_err(Error::Message)?;
                journal(store)?.appendOperations(&[operation])?;
            }
            journal(store)?.withJournal(|j|j.transaction(|tx|Journal::save_owner(tx,owner)))?;
            return Ok(journal(store)?.withJournal(|journal| journal.owner_state_for_write(&store.storagePath, additions))?);
        }
    }
    Ok(owner)
}

/// Joins archival checkpoints and normalizes their schema contracts for replay.
fn replay_start<'a>(store: &PreferencesDataStore, history: impl IntoIterator<Item = &'a SyncOperation>, format: u32, local: &Preferences,
    checkpoints: BTreeMap<String, Initialization>) -> Result<Snapshot,Error> {
    // Schema-only checkpoints carry unversioned engine metadata. Resolve it
    // before joining checkpoints, including contracts in covered originals.
    // Normalize replay views only; immutable originals retain their payloads.
    let mut initializations = Vec::new();
    let mut contract = crate::PluginPreferenceSchema::contract_with_initializations(
        history, checkpoints,
        |operation, initialization| initializations.push((operation, initialization)),
    )?;
    if let Some(value) = local.get(&stringPreferencesKey(crate::PluginPreferenceSchema::KEY)) {
        let local = serde_json::from_value(value.clone())?;
        contract = Some(match contract {
            Some(incoming) => crate::PluginPreferenceSchema::combine(&local,&incoming)?,
            None => local,
        });
    }
    let contract = contract.as_ref().map(serde_json::to_value).transpose()?;
    let mut snapshot = Snapshot { damage: None, node:journal(store)?.localDeviceId()?,data:Data::empty(file::preferenceOwner(&store.storagePath,format)),covered:BTreeSet::new(),generation:0 };
    snapshot.covered = initializations.iter().flat_map(|(operation, initialization)|
        initialization.covered.iter().chain(std::iter::once(&operation.opId)))
        .cloned().collect();
    let covered = initializations.iter().flat_map(|(_, initialization)| initialization.covered.iter())
        .cloned().collect::<BTreeSet<_>>();
    for (index, (_, initialization)) in initializations.into_iter()
        .filter(|(original, _)| !covered.contains(&original.opId)).enumerate() {
        let mut source = initialization.data;
        source.relocate(&store.storagePath).map_err(Error::Message)?;
        let migration_source = (source.owner.format != format).then(|| source.clone());
        let mut values = preferences(source);
        if let Some(contract) = &contract {
            values.set(&stringPreferencesKey(crate::PluginPreferenceSchema::KEY), contract.clone());
        }
        store.migratePreferencesToCurrentSchema(&mut values)?;
        let mut current = values.view.take().expect("checkpoint replay context");
        current.owner = file::preferenceOwner(&store.storagePath, PreferencesDataStore::readSchemaVersion(&values)?);
        current.values = business_values(&values);
        if let Some(source) = migration_source.filter(|source| source.owner.format != current.owner.format) {
            journal(store)?.withJournal(|j|j.transaction(|tx|format::save_source(tx,&source)))?;
        }
        if index == 0 { snapshot.data = current; }
        else { snapshot.data.merge(&current).map_err(Error::Message)?; }
    }
    if let Some(contract) = contract {
        snapshot.data.values.insert(crate::PluginPreferenceSchema::KEY.into(), contract);
    }
    Ok(snapshot)
}

fn initialization(store: &PreferencesDataStore, snapshot: &Snapshot) -> Result<SyncOperation,Error> {
    super::compaction::Initialization::from_snapshot(snapshot).operation("preferences",store.encryption.is_some()).map_err(Error::Message)
}

/// Record only known-safe local effects. Replay can seed this same index from
/// the originals it already loaded; ordinary commits never load old payloads.
fn compact_local<'a>(
    tx: &mut dyn operit_host_api::RuntimeSqliteTransaction,
    path: &str, format: u32, node: &str, originals: impl IntoIterator<Item = &'a SyncOperation>,
) -> Result<(), crate::SyncOperationStore::SyncOperationStoreError> {
    let local_origin = format!("{node}:preferences");
    if tx.query("SELECT 1 FROM preference_compaction_policy WHERE path=?1 AND format=?2 AND safe=1",
        vec![super::text(path), operit_host_api::SqliteValue::Integer(format.into())])?.is_empty() { return Ok(()); }
    for original in originals.into_iter().filter(|op| op.originDeviceId == local_origin
        && op.payload["contractVersion"] == 1 && op.operation != "initialize"
        && !crate::PreferenceMerge::isMergeMetadata(op)) {
        let transaction = PreferencesSyncedEntry::fromOperation(original).and_then(|entry| entry.transaction())
            .map_err(|error| crate::SyncOperationStore::SyncOperationStoreError::Message(error.to_string()))?;
        let super::Target::Data(owner) = &transaction.target else { continue; };
        if owner.path != path || owner.format != format || transaction.edits.iter()
            .any(|edit| crate::PluginPreferenceSchema::reserved(edit.key())) { continue; }
        let retired = super::compaction::record_preference(tx, original, &transaction)?;
        Journal::retire_ids(tx, retired)?;
    }
    Ok(())
}

/// Checks whether the file still needs SQL replay before publishing a cold snapshot.
pub(crate) fn hasLegacyOwner(store: &PreferencesDataStore) -> Result<bool, Error> {
    Ok(journal(store)?.withJournal(|j| j.has_legacy_preference_owner(&store.storagePath))?)
}

/// Complete a file/SQL handoff before reading its replay state or accepting another edit.
pub(crate) fn recover(store: &PreferencesDataStore, values: &mut Preferences) -> Result<(), Error> {
    let Some(commit) = values.commit.clone() else {
        if values.view.is_none() && (!store.schemaIsCurrent(values)?
            || hasLegacyOwner(store)?) {
            if let Some(owner) = state(store)? { values.setReplayContext(&owner.current.data); }
        }
        return Ok(());
    };
    let version = PreferencesDataStore::readSchemaVersion(values)?;
    let current = Snapshot { damage: None,
        node: journal(store)?.localDeviceId()?,
        data: Data {
            values: business_values(values),
            aliases: commit.aliases.clone(),
            deleted: commit.deleted.clone(),
            revision: commit.revision.clone(),
            versions: commit.versions.clone(),
            additions: commit.additions.clone(),
            ..Data::empty(file::preferenceOwner(&store.storagePath, version))
        },
        covered: commit.covered.clone(),
        generation: commit.generation,
    };
    finish_commit(store, values, current, &commit, None)
}

/// Publishes the SQL half of the durable file intent and then removes the intent.
fn finish_commit(
    store: &PreferencesDataStore, values: &mut Preferences, mut current: Snapshot, commit: &FileCommit,
    previous: Option<&OwnerState>,
) -> Result<(), Error> {
    let mut originals: Cow<'_, [SyncOperation]> = Cow::Borrowed(&commit.originals);
    if commit.legacy_reset && !originals.iter().any(|op|op.operation == "initialize") {
        originals.to_mut().push(initialization(store,&current)?);
    }
    if let Err(error) = if commit.completed.is_empty() { journal(store)?.appendOperations(&originals) }
        else if !originals.is_empty() { journal(store)?.observeOperations(originals.iter()) }
        else { Ok(()) } {
        // Recover only this device's unfinished legacy import through a complete initialization.
        if !commit.completed.is_empty() || originals.is_empty() || !originals.iter().all(|op|op.originDeviceId.starts_with("~import:"))
            || !error.to_string().contains("Conflicting immutable operation") { return Err(error.into()); }
        originals = Cow::Owned(vec![initialization(store,&current)?]);
        journal(store)?.appendOperations(&originals)?;
    }
    current.covered.extend(history_initialization_ids(&originals));
    let owner = OwnerState {
        legacy_baseline: None,
        format_progress: current.data.owner.format,
        layout_progress: current.data.owner.layout,
        current,
    };
    let mut sealed = BTreeSet::<String>::new();
    for original in originals.iter().filter(|op|op.operation == "initialize") {
        if previous.is_some() && !commit.completed.is_empty() {
            // The live delivery validated this very payload in replay_start. Recovery has no
            // in-memory proof and must check the complete immutable initialization again.
            sealed.extend(<Vec<String> as serde::Deserialize>::deserialize(&original.payload["initialization"]["covered"])?);
        } else if let Some(initialization) = Initialization::decode(original).map_err(Error::Message)? {
            sealed.extend(initialization.covered);
        }
    }
    sealed.retain(|id| !originals.iter().any(|op|&op.opId == id));
    let paths = originals.iter().any(|op| op.operation == "initialize")
        .then(|| owner_paths(store)).transpose()?;
    let compact = originals.iter().any(|op| op.operation != "initialize");
    journal(store)?.withJournal(|j| {
        j.transaction(|tx| {
            super::preference_state::save_delta(tx, &owner, commit.append_additions, previous, &commit.replaced_additions)?;
            #[cfg(feature = "full")]
            if previous.is_none_or(|old| owner.current.data.values != old.current.data.values) {
                Journal::index_owner_blobs(tx, &store.storagePath)?;
            }
            Journal::mark_complete(tx, &commit.completed)?;
            if let Some(paths) = &paths {
                Journal::retire_covered(tx, paths, &sealed)?;
            }
            Journal::retire_ids(tx, commit.retired.iter().cloned())?;
            if compact {
                compact_local(tx, &store.storagePath, owner.format_progress, &owner.current.node, originals.iter())?;
            }
            Ok(())
        })
    })?;
    let wrote_intent = values.commit.take().is_some();
    values.legacy = None;
    let mut context = owner.current.data;
    context.values.clear();
    values.view = Some(context);
    // Failure to remove a finished intent is safe: the next open repeats the same SQL commit.
    if wrote_intent {
        match &commit.file {
            Some(file) => store.writePlaintextFile(file)?,
            None => store.writeStoredPreferencesUnlocked(values)?,
        }
    }
    store.publishCommitted(values);
    Ok(())
}

fn save(
    store: &PreferencesDataStore,
    values: &mut Preferences,
    snapshot: Snapshot,
    originals: Vec<SyncOperation>,
    completed: Vec<String>,
    reset: bool,
) -> Result<(), Error> {
    save_file(store, values, snapshot, originals, completed, reset, None, BTreeSet::new(), None, None, true)
}

fn save_file(
    store: &PreferencesDataStore, values: &mut Preferences, snapshot: Snapshot,
    originals: Vec<SyncOperation>, completed: Vec<String>, reset: bool, file: Option<String>,
    retired: BTreeSet<String>,
    delta: Option<BTreeSet<String>>, previous: Option<&OwnerState>, write_projection: bool,
) -> Result<(), Error> {
    let mut originals = originals;
    if reset { originals.push(initialization(store,&snapshot)?); }
    let commit = Arc::new(FileCommit {
        originals,
        retired,
        completed,
        covered: snapshot.covered.clone(),
        aliases: snapshot.data.aliases.clone(),
        deleted: snapshot.data.deleted.clone(),
        revision: snapshot.data.revision.clone(),
        versions: snapshot.data.versions.clone(),
        additions: snapshot.data.additions.clone(),
        append_additions: delta.is_some(),
        replaced_additions: delta.unwrap_or_default(),
        generation: snapshot.generation,
        legacy_reset: false,
        file,
    });
    if write_projection {
        values.commit = Some(commit.clone());
        values.legacy = None;
        store.writeStoredPreferencesUnlocked(values)?;
        store.publishCommitted(values);
    }
    finish_commit(store, values, snapshot, &commit, previous)
}

/// Opens the replay state, importing the legacy projection once when needed.
fn initialize(store: &PreferencesDataStore, values: &mut Preferences, additions: bool) -> Result<OwnerState, Error> {
    if values.commit.is_some() { recover(store, values)?; }
    if let Some(mut existing) = state_for_write(store, additions)? {
        if existing.current.data.owner.format != PreferencesDataStore::readSchemaVersion(values)? {
            if !additions {
                existing = state(store)?.ok_or_else(|| Error::Message("Preference migration owner is missing".into()))?;
            }
            let history = journal(store)?.archivedPreferenceHistory(&store.storagePath)?;
            let source = replay_start(store,&history,existing.current.data.owner.format,values, BTreeMap::new())?.data;
            let mut converted = preferences(existing.current.data.clone());
            store.migratePreferencesToCurrentSchema(&mut converted)?;
            existing.current.data = data(store,&converted)?;
            existing.format_progress = existing.current.data.owner.format;
            journal(store)?.withJournal(|j| j.transaction(|tx| {
                format::save_source(tx, &source)?;
                Journal::save_owner(tx, &existing)
            }))?;
        }
        if !additions {
            existing.current.data.additions.clear();
            existing.current.covered.clear();
        }
        values.setReplayContext(&existing.current.data);
        return Ok(existing);
    }
    let paths = owner_paths(store)?;
    let history = journal(store)?.withJournal(|journal| {
        let mut history = Vec::new();
        for path in paths {
            history.extend(journal.preference_revisions(&path)?);
        }
        Ok(history)
    })?;
    let mut baseline = Snapshot { damage: None,
        node: journal(store)?.localDeviceId()?,
        data: data(store, values)?,
        covered: BTreeSet::new(),
        generation: 0,
    };
    if !baseline.data.values.is_empty() {
        baseline.covered = history.iter().map(|(id, _)| id.clone()).collect();
    }
    baseline.data.revision = history.into_iter().map(|(_, revision)| revision)
        .chain(baseline.data.revision).max();
    let originals = if !baseline.data.values.is_empty() {
        // One immutable import carries a legacy file to an empty peer. Its business
        // time comes from the imported history, never from this device's migration time.
        let mutation = file::local_mutation(store, &file::emptyPreferences(), values)?
            .ok_or_else(|| Error::Message("Nonempty import has no mutation".into()))?;
        let mut payload = mutation.payload;
        payload["importCoverage"] = serde_json::to_value(&baseline.covered)?;
        payload["contractVersion"] = serde_json::json!(1);
        payload["logicalTime"] =
            serde_json::json!(baseline.data.revision.as_ref().map_or(1, |r| r.createdAt));
        let mut original = SyncOperation {
            opId: String::new(),
            originDeviceId: String::new(),
            sequence: 1,
            domain: mutation.domain,
            entityType: mutation.entityType,
            entityId: mutation.entityId,
            operation: mutation.operation,
            semantics: mutation.semantics,
            payload,
            createdAt: baseline.data.revision.as_ref().map_or(1, |r| r.createdAt),
            schemaVersion: 1,
        };
        original.originDeviceId = format!("~import:{}", super::operation_digest(&original).map_err(Error::Message)?);
        original.opId = format!("{}:1", original.originDeviceId);
        baseline.covered.insert(original.opId.clone());
        baseline
            .data
            .apply(&PreferencesSyncedEntry::fromOperation(&original)?.transaction()?)
            .map_err(Error::Message)?;
        vec![original]
    } else { vec![] };
    let mut owner = OwnerState {
        legacy_baseline: None,
        current: baseline,
        format_progress: PreferencesDataStore::readSchemaVersion(values)?,
        layout_progress: 1,
    };
    if originals.is_empty() {
        journal(store)?.withJournal(|j| j.transaction(|tx| Journal::save_owner(tx, &owner)))?;
        values.setReplayContext(&owner.current.data);
    } else {
        // The import commit already persists the owner and its coverage together.
        save(store, values, owner.current.clone(), originals, vec![], false)?;
    }
    if !additions {
        owner.current.data.additions.clear();
        owner.current.covered.clear();
    }
    Ok(owner)
}

/// Publishes a portable format contract as migrated state, preserving business order and coverage.
pub(crate) fn declare_format(store: &PreferencesDataStore, key: &str, mut value: serde_json::Value) -> Result<(), Error> {
    let _lock = store.lockTransaction();
    store.loadUnlocked()?;
    let mut values = store.loadedPreferences().expect("loaded file");
    if let Some(existing) = values.get(&stringPreferencesKey(key)) {
        value = serde_json::to_value(crate::PluginPreferenceSchema::combine(&serde_json::from_value(existing.clone())?,&serde_json::from_value(value.clone())?)?)?;
    }
    let migrated = store.migratePreferencesToCurrentSchema(&mut values)?;
    let mut current = initialize(store,&mut values, true)?.current;
    if !migrated && values.get(&stringPreferencesKey(key)) == Some(&value) { return Ok(()); }
    values.set(&stringPreferencesKey(key),value);
    current.data = data(store,&values)?;
    current.generation += 1;
    save(store,&mut values,current,vec![],vec![],true)?;
    drop(_lock);
    store.notifyChanged();
    Ok(())
}

/// A layout move commits the migrated snapshot and exact coverage together.
/// It never reimports moved values as a newer business assignment.
pub(crate) fn move_to(
    source: &PreferencesDataStore,
    destination: &PreferencesDataStore,
) -> Result<(), Error> {
    let mut current = snapshot(source)?;
    let _lock = destination.lockTransaction();
    let existing = if destination.storageHost.exists(&destination.storagePath)? {
        destination.loadUnlocked()?;
        let mut values = destination.loadedPreferences().expect("loaded destination");
        destination.migratePreferencesToCurrentSchema(&mut values)?;
        let mut current = initialize(destination, &mut values, true)?.current;
        current.data.values = data(destination, &values)?.values;
        Some(current)
    } else {
        None
    };
    current
        .data
        .relocate(&destination.storagePath)
        .map_err(Error::Message)?;
    let mut values = preferences(current.data.clone());
    destination.migratePreferencesToCurrentSchema(&mut values)?;
    current.data = data(destination, &values)?;
    if let Some(mut existing) = existing {
        existing.data.merge(&current.data).map_err(Error::Message)?;
        existing.covered.extend(current.covered);
        current = existing;
        values = preferences(current.data.clone());
    }
    current.generation = current
        .generation
        .checked_add(1)
        .ok_or_else(|| Error::Message("Snapshot generation overflow".into()))?;
    journal(destination)?
        .registerPreferenceOutbox(&destination.storagePath, destination.encryption.is_some())?;
    save(destination, &mut values, current, vec![], vec![], true)
}

/// Checks schema readiness without opening rows that hold business or replay data.
pub fn is_prepared(store: &PreferencesDataStore) -> Result<bool, Error> {
    let format = store.syncSchemaVersion()?;
    Ok(journal(store)?.withJournal(|journal| journal.prepared_owner_format(&store.storagePath))? == Some(i64::from(format)))
}
pub fn prepare(store: &PreferencesDataStore) -> Result<(), Error> {
    if store.syncDescriptor.is_none() {
        return Ok(());
    }
    let _lock = store.lockTransaction();
    snapshot_unlocked(store).map(|_| ())
}

/// Read and correct the same materialized view under the dataset lock. Missing
/// projection files recover from SQL; an existing file remains visible to CAS.
fn snapshot_unlocked(store: &PreferencesDataStore) -> Result<Snapshot, Error> {
    let exists = store.storageHost.exists(&store.storagePath)?;
    let mut values = match store.readFromStorage() {
        Ok(values) => values,
        Err(error @ (Error::Json(_) | Error::Encryption(_) | Error::Message(_))) => {
            operit_util::AppLogger::AppLogger::w("TransactionSync", &format!("sync_consistency.damaged owner={} error={error}", store.storagePath));
            let mut capture = Snapshot { damage: None, node: journal(store)?.localDeviceId()?,
                data: Data::empty(file::preferenceOwner(&store.storagePath, store.schema.as_ref().map_or(0, |schema|schema.currentVersion))),
                covered: BTreeSet::new(), generation: 0 };
            if let Some(owner) = state(store)? { capture = owner.current; }
            capture.damage = Some(super::digest(&store.storageHost.readBytes(&store.storagePath)?).map_err(Error::Message)?);
            return Ok(capture);
        },
        Err(error) => return Err(error),
    };
    let mut restored = false;
    if !exists {
        if let Some(owner) = state(store)? {
            values = preferences(owner.current.data);
            restored = true;
        }
    }
    if values.commit.is_some() {
        recover(store, &mut values)?;
    }
    let migrated = store.migratePreferencesToCurrentSchema(&mut values)?;
    let mut current = initialize(store, &mut values, true)?.current;
    current.data.values = business_values(&values);
    // An absent, empty owner needs no placeholder. A real business deletion
    // lives in the SQL checkpoint and must not resurrect the previous record.
    if (restored || migrated) && (exists || !current.data.values.is_empty()) {
        store.writeStoredPreferencesUnlocked(&values)?;
    }
    store.publishCommitted(&values);
    Ok(current)
}

/// Load only counters that an absolute edit can overwrite, after routing and alias resolution.
/// Increment-only roots use the committed total and append without reading old contributions.
pub(crate) fn load_assigned(store: &PreferencesDataStore, data: &mut Data, transactions: &[super::Transaction])
    -> Result<BTreeSet<String>, Error> {
    let mut roots = BTreeSet::new();
    let mut prefixes = BTreeSet::new();
    for edit in transactions.iter().flat_map(|tx| &tx.edits) {
        match edit {
            super::Edit::Increment { .. } => continue,
            super::Edit::ReplaceRecords { prefix, .. } => { prefixes.insert(prefix.as_str()); }
            _ => { roots.insert(edit.key()); }
        }
    }
    if roots.is_empty() && prefixes.is_empty() { return Ok(BTreeSet::new()); }
    Ok(journal(store)?.withJournal(|j| j.transaction(|tx|
        super::preference_state::load_assigned(tx, data, &roots, &prefixes)))?)
}

/// Commit one local mutation using the already locked owner as the SQL comparison base.
pub(crate) fn commit_local(
    store: &PreferencesDataStore,
    previous: &Preferences,
    values: &mut Preferences,
) -> Result<(), Error> {
    journal(store)?.registerPreferenceOutbox(&store.storagePath, store.encryption.is_some())?;
    let mut previous = previous.clone();
    let format = PreferencesDataStore::readSchemaVersion(values)?;
    let incremental = PreferencesDataStore::readSchemaVersion(&previous)? == format;
    let mut owner = initialize(store, &mut previous, !incremental)?;
    if owner.current.data.owner.format != format {
        owner.current.data.owner.format = format;
        owner.format_progress = format;
        journal(store)?.withJournal(|j| j.transaction(|tx| Journal::save_owner(tx, &owner)))?;
    }
    let Some(mutation) = file::local_mutation(store, &previous, values)? else {
        return store.writeStoredPreferencesUnlocked(values);
    };
    let origin = format!("{}:preferences", journal(store)?.localDeviceId()?);
    let original = journal(store)?.withJournal(|j| j.reserve(&origin, mutation))?;
    let entry = PreferencesSyncedEntry::fromOperation(&original)?;
    let transaction = entry.transaction()?;
    let mut current = owner.current.clone();
    let edits = std::slice::from_ref(&transaction);
    let delta = incremental.then(|| load_assigned(store, &mut current.data, edits)).transpose()?;
    current.data = current.data.into_applied_batch(edits).map_err(Error::Message)?;
    current.data.values = business_values(values);
    current.covered.insert(original.opId.clone());
    current.generation += 1;
    save_file(store, values, current, vec![original], vec![], false, None, BTreeSet::new(), delta, Some(&owner), true)
}

pub fn snapshot(store: &PreferencesDataStore) -> Result<Snapshot, Error> {
    let _lock = store.lockTransaction();
    snapshot_unlocked(store)
}

/// Completes an interrupted file intent before querying the committed identity index.
pub(crate) fn coverage(store: &PreferencesDataStore) -> Result<BTreeSet<String>, Error> {
    let _lock = store.lockTransaction();
    if let Some(mut values) = store.loadedPreferences() {
        if values.commit.is_some() { recover(store, &mut values)?; }
    }
    Ok(journal(store)?.withJournal(|journal| journal.owner_coverage(&store.storagePath))?)
}
/// Checkpoint only the expired prefix. A live suffix must reproduce the full committed state.
#[cfg(feature = "sqlite-journal")]
pub(crate) fn seal_expired(store: &PreferencesDataStore, cutoff: i64) -> Result<bool, Error> {
    let _lock = store.lockTransaction();
    let current = snapshot_unlocked(store)?;
    if current.damage.is_some() || has_unapplied_history(store)? { return Ok(false); }
    let log = journal(store)?;
    let history = log.archivedPreferenceHistory(&store.storagePath)?;
    if history.iter().any(|op| !current.covered.contains(&op.opId)) { return Ok(false); }
    let ordered = super::ordered(history.iter().filter(|op| op.operation != "initialize"),
        |op| &op.opId, |op| Revision::fromOperation(op)).map_err(Error::Message)?;
    let count = ordered.iter().take_while(|op| Revision::fromOperation(op).createdAt <= cutoff).count();
    if count == 0 { return Ok(false); }
    let baseline = if count == ordered.len() {
        current
    } else {
        // Only split native edits. A migration, catalog projection or alias can depend on the
        // rest of its owner; keep that history until the complete owner can be sealed.
        let format = current.data.owner.format;
        if ordered.iter().any(|op| op.payload["schemaVersion"].as_u64() != Some(u64::from(format))
            || op.originDeviceId.starts_with("~import:") || crate::PreferenceMerge::isMergeMetadata(op)) {
            return Ok(false);
        }
        let mut prefix = replay_start(store, &history, format, &preferences(current.data.clone()), BTreeMap::new())?;
        let mut edits = Vec::new();
        for op in &ordered {
            let mut entry = PreferencesSyncedEntry::fromOperation(op)?;
            entry.routeTo(&store.storagePath);
            edits.push(entry.transaction()?);
        }
        prefix.data = prefix.data.into_applied_batch(&edits[..count]).map_err(Error::Message)?;
        if prefix.data.clone().into_applied_batch(&edits[count..]).map_err(Error::Message)? != current.data {
            return Ok(false);
        }
        prefix.covered.extend(ordered[..count].iter().map(|op| op.opId.clone()));
        prefix
    };
    let operation = initialization(store, &baseline)?;
    log.seal_preference_history(&operation, &owner_paths(store)?, &baseline.covered)?;
    Ok(true)
}

/// Export a complete file and its checkpoint under the same dataset lock.
pub fn file_snapshot(store: &PreferencesDataStore, expected: &str) -> Result<String, Error> {
    let _lock = store.lockTransaction();
    let current = snapshot_unlocked(store)?;
    if current.token().map_err(Error::Message)? != expected {
        return Err(Error::Message("File changed before export".into()));
    }
    if store.storageHost.exists(&store.storagePath)? {
        store.readPlaintextFile()
    } else {
        let format = current.data.owner.format;
        let mut entries = current.data.values;
        entries.insert("__operit_preferences_schema_version".into(), serde_json::json!(format));
        Ok(serde_json::to_string_pretty(&entries)?)
    }
}

pub fn repair(store: &PreferencesDataStore, expected: &str, source: &Snapshot) -> Result<bool, Error> {
    repair_file(store, expected, source, None)
}

pub fn repair_file(store: &PreferencesDataStore, expected: &str, source: &Snapshot, file: Option<&str>) -> Result<bool, Error> {
    let lock = store.lockTransaction();
    let absent = expected.is_empty() && state(store)?.is_none() && !store.storageHost.exists(&store.storagePath)?;
    if expected.is_empty() && !absent { return Ok(false); }
    let mut current = if absent {
        // A new generic file adopts the source format; it has no old format to migrate.
        if source.data.owner != file::preferenceOwner(&store.storagePath, source.data.owner.format)
            || store.schema.as_ref().is_some_and(|schema| schema.currentVersion != source.data.owner.format) {
            return Err(Error::Message("Source file format/layout is not supported".into()));
        }
        Snapshot { damage: None, node: journal(store)?.localDeviceId()?, data: Data::empty(source.data.owner.clone()),
            covered: BTreeSet::new(), generation: 0 }
    } else { snapshot_unlocked(store)? };
    let expected = if absent { current.token().map_err(Error::Message)? } else { expected.to_owned() };
    let unchanged = !absent && current.damage.is_none() && current.data == source.data && match file {
        Some(file) => store.storageHost.exists(&store.storagePath)? && store.readPlaintextFile()? == file,
        None => true,
    };
    if !current.replace(&expected, source).map_err(Error::Message)? { return Ok(false); }
    let mut values = match file {
        Some(file) => {
            let values: Preferences = serde_json::from_str(file)?;
            if values.commit.is_some() || values.legacy.is_some() || data(store, &values)?.values != source.data.values
                || PreferencesDataStore::readSchemaVersion(&values)? != source.data.owner.format {
                return Err(Error::Message("File differs from its baseline".into()));
            }
            values
        },
        None => preferences(current.data.clone()),
    };
    journal(store)?.registerPreferenceOutbox(&store.storagePath, store.encryption.is_some())?;
    if unchanged {
        // Only SQL changes when the correct file already exists. No file/SQL handoff is needed.
        values.setReplayContext(&current.data);
        let original = initialization(store,&current)?;
        journal(store)?.appendOperations(&[original.clone()])?;
        let sealed = current.covered.clone();
        current.covered.insert(original.opId);
        let owner = OwnerState { legacy_baseline: None, format_progress: current.data.owner.format,
            layout_progress: current.data.owner.layout, current };
        let paths = owner_paths(store)?;
        journal(store)?.withJournal(|j| j.transaction(|tx| {
            Journal::retire_covered(tx,&paths,&sealed)?;
            Journal::save_owner(tx,&owner)
        }))?;
        store.publishCommitted(&values);
    } else {
        save_file(store, &mut values, current, vec![], vec![], true, file.map(str::to_owned), BTreeSet::new(), None, None, true)?;
        drop(lock);
        store.notifyChanged();
    }
    Ok(true)
}

fn history_initialization_ids(originals: &[SyncOperation]) -> impl Iterator<Item=String> + '_ {
    originals.iter().filter(|op|op.operation == "initialize").map(|op|op.opId.clone())
}

/// One owner commit, with its business merge rule operating on a private replay view.
pub(crate) fn apply<F>(
    store: &PreferencesDataStore,
    originals: &[SyncOperation],
    reindex: bool,
    checkpoints: BTreeMap<String, Initialization>,
    rule: F,
) -> Result<BTreeMap<String, String>, Error>
where
    F: FnOnce(&mut Preferences, &[&SyncOperation], Option<&mut BTreeSet<String>>) -> Result<(BTreeMap<String, String>, BTreeSet<String>), Error>,
{
    let _lock = store.lockTransaction();
    store.loadUnlocked()?;
    let mut values = store.loadedPreferences().expect("loaded file");
    let projection = values.values.clone();
    let legacy_projection = values.legacy.is_some();
    store.migratePreferencesToCurrentSchema(&mut values)?;
    let version = PreferencesDataStore::readSchemaVersion(&values)?;
    let increments = !originals.is_empty() && originals.iter().all(|operation| {
        // Native increments cannot remove retained contributions. The merge rule
        // still decodes and validates every original before any intent is written.
        operation.payload["schemaVersion"].as_u64() == Some(u64::from(version))
            && operation.payload["formatVersion"] == 2
            && (operation.operation == "increment" || operation.operation == "transaction"
                && operation.payload["entries"].as_array().is_some_and(|entries|
                    !entries.is_empty() && entries.iter().all(|entry| entry["operation"] == "increment")))
    });
    let incremental = !reindex && !originals.is_empty() && originals.iter().all(|op|
        op.operation != "initialize" && !op.originDeviceId.starts_with("~import:")
        && !crate::PreferenceMerge::isMergeMetadata(op)
        && op.payload["schemaVersion"].as_u64() == Some(u64::from(version)) && op.payload["formatVersion"] == 2);
    let mut owner = initialize(store, &mut values, !incremental)?;
    let replay = reindex || originals.iter().any(|op| op.operation == "initialize"
        || crate::PreferenceMerge::isMergeMetadata(op)
        || !increments && owner.current.data.revision.as_ref().is_some_and(|latest| !super::newer(&Revision::fromOperation(op), latest))
        || op.payload.get("schemaVersion").and_then(serde_json::Value::as_u64).unwrap_or(0) < u64::from(owner.current.data.owner.format))
        || has_unapplied_history(store)?;
    if replay && incremental {
        owner = state(store)?.ok_or_else(|| Error::Message("Initialized preference owner is missing".into()))?;
    }
    let archived = if replay { journal(store)?.archivedPreferenceHistory(&store.storagePath)? } else { Vec::new() };
    let history = super::ordered(
        archived.iter().chain(originals),
        |op| &op.opId,
        |op| Revision::fromOperation(op),
    )
    .map_err(Error::Message)?;
    let start = if replay { replay_start(store, history.iter().copied(), owner.current.data.owner.format, &values, checkpoints)? }
        else { owner.current.clone() };
    values = preferences(start.data);
    let mut covered = start.covered;
    for operation in &history {
        if operation.originDeviceId.starts_with("~import:") {
            if let Some(ids) = operation.payload.get("importCoverage") {
                covered.extend(serde_json::from_value::<BTreeSet<String>>(ids.clone())?);
            }
        }
    }
    let uncovered = history
        .into_iter()
        .filter(|op| op.operation != "initialize" && !covered.contains(&op.opId))
        .collect::<Vec<_>>();
    let mut delta = (incremental && !replay).then(BTreeSet::new);
    let (aliases, retired) = rule(&mut values, &uncovered, delta.as_mut())?;
    let mut data = values.view.take().expect("replayed view");
    data.owner = file::preferenceOwner(&store.storagePath, PreferencesDataStore::readSchemaVersion(&values)?);
    data.values = business_values(&values);
    let mut current = Snapshot { damage: None,
        node: owner.current.node.clone(),
        data,
        covered,
        generation: owner.current.generation + 1,
    };
    current.covered.extend(history_initialization_ids(originals));
    current.covered.extend(uncovered.iter().map(|op| op.opId.clone()));
    let local_origin = format!("{}:preferences", current.node);
    let has_local_effects = uncovered.iter().any(|op| op.originDeviceId == local_origin);
    if current.data == owner.current.data && current.covered == owner.current.covered {
        if !retired.is_empty() || has_local_effects {
            journal(store)?.withJournal(|j|j.transaction(|tx| {
                Journal::retire_ids(tx, retired.iter().cloned())?;
                compact_local(tx, &store.storagePath, current.data.owner.format, &current.node, uncovered.iter().copied())
            }))?;
        }
        if !originals.is_empty() { journal(store)?.completeOperations(originals)?; }
        return Ok(aliases);
    }
    // Received edits already have durable journal originals. Only initialization publication
    // needs its payload during recovery to retire the history it explicitly covers.
    // The committed file already represents a metadata-only transition, including after restart.
    // initialize() has already completed any interrupted file commit.
    let write_projection = values.values != projection || legacy_projection;
    save_file(store, &mut values, current, originals.iter().filter(|operation| operation.operation == "initialize").cloned().collect(),
        originals.iter().map(|op| op.opId.clone()).collect(), false, None, retired, delta, Some(&owner), write_projection)?;
    // Validation already materialized this batch. Seed surviving local effects
    // here without adding any history query to the ordinary commit path.
    if has_local_effects {
        journal(store)?.withJournal(|j|j.transaction(|tx|
            compact_local(tx, &store.storagePath, values.view.as_ref().expect("replayed view").owner.format,
                &owner.current.node, uncovered.iter().copied())))?;
    }
    drop(_lock);
    store.notifyChanged();
    Ok(aliases)
}

#[path = "PreferenceMigration.rs"]
mod format;
pub(crate) use format::migrate_entries;
