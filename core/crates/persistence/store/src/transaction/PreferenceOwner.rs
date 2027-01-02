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
use crate::RuntimeStorageHost::{storageFuture, storageOperation};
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
async fn has_unapplied_history(store: &PreferencesDataStore) -> Result<bool, Error> {
    let paths = owner_paths(store)?;
    let owner = store.storagePath.clone();
    Ok(journal(store)?.writeJournal(move |journal| {
        for path in paths {
            if journal.owner_has_unapplied_history(&path, &owner)? { return Ok(true); }
        }
        Ok(false)
    }).await?)
}

/// Reads a projected owner's aliases when its file and committed coverage already absorb the inputs.
pub(crate) async fn covered_aliases(
    store: &PreferencesDataStore, absorbed: impl FnOnce(&Preferences) -> Result<bool, Error>,
) -> Result<Option<BTreeMap<String, String>>, Error> {
    let _lock = store.lockSnapshot().await;
    if !store.storageHost.exists(&store.storagePath)? { return Ok(None); }
    let values = store.readSnapshot().await?;
    let format = PreferencesDataStore::readSchemaVersion(&values)?;
    if values.commit.is_some() || store.schema.as_ref().is_some_and(|schema| schema.currentVersion != format)
        || !absorbed(&values)? { return Ok(None); }
    let paths = owner_paths(store)?;
    let owner = store.storagePath.clone();
    Ok(journal(store)?.writeJournal(move |journal| {
        if journal.prepared_owner_format(&owner)? != Some(i64::from(format)) {
            return Ok(None);
        }
        for path in paths {
            if journal.owner_has_unapplied_history(&path, &owner)? { return Ok(None); }
        }
        Ok(Some(journal.preference_aliases(&owner)?))
    }).await?)
}

/// A pending preference transaction may still introduce references to synchronized files.
pub async fn has_pending_changes(store: &PreferencesDataStore) -> Result<bool, Error> {
    let paths = owner_paths(store)?;
    Ok(journal(store)?.writeJournal(move |journal| {
        for path in paths {
            if !journal.0.query("SELECT 1 FROM journal_work CROSS JOIN originals USING(id) WHERE target=?1 AND status=1 AND domain='preferences' LIMIT 1",
                vec![super::journal::text(&path)])?.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }).await?)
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
/// Separates the business projection from its replay metadata.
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
/// Loads the complete persisted replay state for an owner.
async fn state(store: &PreferencesDataStore) -> Result<Option<OwnerState>, Error> {
    state_for_write(store, true).await
}

/// Read a complete replay base on a private Host snapshot without holding the journal writer.
async fn read_replay_owner(store: &PreferencesDataStore) -> Result<Option<OwnerState>, Error> {
    let mut reader = journal(store)?.journalReader().await?;
    let path = store.storagePath.clone();
    let host = store.storageHost.clone();
    Ok(storageFuture(store.storageHost.as_ref(), "preferences.replay.read", async move {
        reader.read_owner(&path, true, host.as_ref()).await
    }).await??)
}

/// Loads the replay fields required by the pending write and exports any legacy baseline once.
async fn state_for_write(store: &PreferencesDataStore, additions: bool) -> Result<Option<OwnerState>, Error> {
    let log = journal(store)?;
    let mut reader = log.journalReader().await?;
    let path = store.storagePath.clone();
    let host = store.storageHost.clone();
    let owner_from_reader = storageFuture(store.storageHost.as_ref(), "preferences.writeBase", async move {
        if reader.has_legacy_preference_owner(&path)? { return Ok::<_, Error>(None); }
        Ok(Some(reader.read_owner(&path, additions, host.as_ref()).await?))
    }).await??;
    let owner = if let Some(owner) = owner_from_reader {
        owner
    } else {
        let path = store.storagePath.clone();
        log.writeJournal(move |j| j.owner_state_for_write(&path, additions)).await?
    };
    let Some(mut owner) = owner else { return Ok(None); };
    if let Some(baseline) = owner.legacy_baseline.take() {
        if !baseline.data.values.is_empty() || !baseline.covered.is_empty() || !baseline.data.deleted.is_empty() {
            let operation = super::compaction::Initialization::from_snapshot(baseline).inline_operation("preferences",store.encryption.is_some()).map_err(Error::Message)?;
            log.appendOperations(&[operation]).await?;
        }
        log.writeJournal(move |j| j.transaction(|tx| Journal::save_owner(tx, &owner))).await?;
        let path = store.storagePath.clone();
        return Ok(log.writeJournal(move |j| j.owner_state_for_write(&path, additions)).await?);
    }
    Ok(Some(owner))
}

/// Merge owned checkpoints on the Host in the same deterministic replay order.
async fn merge_checkpoints(store: &PreferencesDataStore, mut left: Data, right: Data) -> Result<Data, Error> {
    let host = store.storageHost.clone();
    storageFuture(store.storageHost.as_ref(), "merge preference checkpoints", async move {
        left.merge(&right, || {
            let turn = host.yieldStorageTurn();
            async move { turn.await.map_err(|e| e.to_string()) }
        }).await.map_err(Error::Message)?;
        Ok(left)
    }).await?
}

/// Only typed checkpoints and the combined portable schema survive the metadata pass.
#[derive(Default)]
struct ReplayInputs {
    contract: Option<operit_host_api::PluginStorage::StoragePreferencesSchema>,
    initializations: Vec<(String, Initialization)>,
}

impl ReplayInputs {
    /// Reuse a validated incoming checkpoint only after checking its immutable envelope.
    fn observe(&mut self, op: &SyncOperation, cached: Option<Initialization>) -> Result<(), Error> {
        if let Some(init) = crate::PluginPreferenceSchema::observe(&mut self.contract, op, cached)? {
            self.initializations.push((op.opId.clone(), init));
        }
        Ok(())
    }
}

/// Joins archival checkpoints and normalizes their schema contracts for replay.
async fn replay_start(store: &PreferencesDataStore, format: u32, local_contract: Option<&serde_json::Value>,
    ReplayInputs { mut contract, mut initializations }: ReplayInputs,
) -> Result<Snapshot, Error> {
    if let Some(value) = local_contract {
        let local = serde_json::from_value(value.clone())?;
        contract = Some(match contract {
            Some(incoming) => crate::PluginPreferenceSchema::combine(&local,&incoming)?,
            None => local,
        });
    }
    let contract = contract.as_ref().map(serde_json::to_value).transpose()?;
    let mut snapshot = Snapshot { damage: None, node:journal(store)?.localDeviceId().await?,data:Data::empty(file::preferenceOwner(&store.storagePath,format)),covered:BTreeSet::new(),generation:0 };
    // Identify superseded checkpoints before recording the incoming checkpoint IDs.
    for (_, initialization) in &mut initializations {
        snapshot.covered.append(&mut initialization.covered);
    }
    let mut first = true;
    for (id, initialization) in initializations {
        if !snapshot.covered.insert(id) { continue; }
        let replay_store = store.clone();
        let replay_contract = contract.clone();
        let (current, migration_source) = storageOperation(store.storageHost.as_ref(), "normalize preference checkpoint", move || {
            let mut source = initialization.data;
            source.relocate(&replay_store.storagePath).map_err(Error::Message)?;
            let migration_source = (source.owner.format != format).then(|| source.clone());
            let mut values = preferences(source);
            if let Some(contract) = replay_contract {
                values.set(&stringPreferencesKey(crate::PluginPreferenceSchema::KEY), contract);
            }
            replay_store.migratePreferencesToCurrentSchema(&mut values)?;
            let mut current = values.view.take().expect("checkpoint replay context");
            current.owner = file::preferenceOwner(&replay_store.storagePath, PreferencesDataStore::readSchemaVersion(&values)?);
            let mut entries = Arc::unwrap_or_clone(values.values);
            entries.remove(file::PREFERENCES_SCHEMA_VERSION_KEY_NAME);
            current.values = entries.into_iter().collect();
            Ok::<_, Error>((current, migration_source))
        }).await??;
        if let Some(source) = migration_source.filter(|source| source.owner.format != current.owner.format) {
            journal(store)?.writeJournal(move |j|j.transaction(|tx|format::save_source(tx,&source))).await?;
        }
        if first { snapshot.data = current; first = false; }
        else {
            snapshot.data = merge_checkpoints(store, snapshot.data, current).await?;
        }
    }
    if let Some(contract) = contract {
        snapshot.data.values.insert(crate::PluginPreferenceSchema::KEY.into(), contract);
    }
    Ok(snapshot)
}

/// Encodes a checkpoint as a portable preference operation.
fn initialization(store: &PreferencesDataStore, snapshot: &Snapshot) -> Result<SyncOperation,Error> {
    super::compaction::Initialization::from_snapshot(snapshot).inline_operation("preferences",store.encryption.is_some()).map_err(Error::Message)
}

/// Selects the immutable local originals that can contribute compaction effects.
fn local_compaction_candidate(original: &SyncOperation, local_origin: &str) -> bool {
    original.originDeviceId == local_origin && original.payload["contractVersion"] == 1
        && original.operation != "initialize" && !crate::PreferenceMerge::isMergeMetadata(original)
}

/// Record only known-safe local effects. Ordinary commits never load old payloads.
fn compact_local<'a>(
    tx: &mut dyn operit_host_api::RuntimeSqliteTransaction,
    path: &str, format: u32, node: &str, originals: impl IntoIterator<Item = &'a SyncOperation>,
) -> Result<(), crate::SyncOperationStore::SyncOperationStoreError> {
    let local_origin = format!("{node}:preferences");
    if tx.query("SELECT 1 FROM preference_compaction_policy WHERE path=?1 AND format=?2 AND safe=1",
        vec![super::text(path), operit_host_api::SqliteValue::Integer(format.into())])?.is_empty() { return Ok(()); }
    for original in originals.into_iter().filter(|op| local_compaction_candidate(op, &local_origin)) {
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
pub(crate) async fn hasLegacyOwner(store: &PreferencesDataStore) -> Result<bool, Error> {
    let path = store.storagePath.clone();
    Ok(journal(store)?.readJournalTask(move |reader| reader.has_legacy_preference_owner(&path)).await?)
}

/// Complete a file/SQL handoff before reading its replay state or accepting another edit.
pub(crate) async fn recover(store: &PreferencesDataStore, values: &mut Preferences) -> Result<(), Error> {
    let Some(commit) = values.commit.clone() else {
        if values.view.is_none() && (!store.schemaIsCurrent(values)?
            || hasLegacyOwner(store).await?) {
            if let Some(owner) = state(store).await? { values.setReplayContext(&owner.current.data); }
        }
        return Ok(());
    };
    let version = PreferencesDataStore::readSchemaVersion(values)?;
    let current = Snapshot { damage: None,
        node: journal(store)?.localDeviceId().await?,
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
    finish_commit(store, values, current, &commit, None).await?;
    store.queueChanged();
    Ok(())
}

/// Publishes the SQL half of the durable file intent and then removes the intent.
async fn finish_commit(
    store: &PreferencesDataStore, values: &mut Preferences, mut current: Snapshot, commit: &Arc<FileCommit>,
    previous: Option<OwnerState>,
) -> Result<(), Error> {
    let mut originals: Cow<'_, [SyncOperation]> = Cow::Borrowed(&commit.originals);
    if commit.legacy_reset && !originals.iter().any(|op|op.operation == "initialize") {
        originals.to_mut().push(initialization(store,&current)?);
    }
    if let Err(error) = if commit.completed.is_empty() { journal(store)?.appendOperations(&originals).await }
        else if !originals.is_empty() { journal(store)?.observeOperations(originals.iter()).await }
        else { Ok(()) } {
        // Recover only this device's unfinished legacy import through a complete initialization.
        if !commit.completed.is_empty() || originals.is_empty() || !originals.iter().all(|op|op.originDeviceId.starts_with("~import:"))
            || !error.to_string().contains("Conflicting immutable operation") { return Err(error.into()); }
        originals = Cow::Owned(vec![initialization(store,&current)?]);
        journal(store)?.appendOperations(&originals).await?;
    }
    current.covered.extend(history_initialization_ids(&originals));
    let owner = OwnerState {
        legacy_baseline: None,
        format_progress: current.data.owner.format,
        layout_progress: current.data.owner.layout,
        current,
    };
    let paths = originals.iter().any(|op| op.operation == "initialize")
        .then(|| owner_paths(store)).transpose()?;
    let replacement = match originals {
        Cow::Borrowed(_) => None,
        Cow::Owned(replacement) => Some(replacement),
    };
    let intent = commit.clone();
    let validate = previous.is_none() || commit.completed.is_empty();
    let sealed = storageOperation(store.storageHost.as_ref(), "preferences.coverage", move || {
        let originals = replacement.as_deref().unwrap_or(&intent.originals);
        let mut sealed = BTreeSet::<String>::new();
        for original in originals.iter().filter(|op| op.operation == "initialize") {
            if validate {
                if let Some(initialization) = Initialization::decode(original).map_err(Error::Message)? {
                    sealed.extend(initialization.covered);
                }
            } else {
                // Live replay already validated the complete original. Recovery validates it again.
                sealed.extend(<Vec<String> as serde::Deserialize>::deserialize(&original.payload["initialization"]["covered"])?);
            }
        }
        sealed.retain(|id| !originals.iter().any(|op| &op.opId == id));
        Ok::<_, Error>((sealed, replacement))
    }).await??;
    let (sealed, replacement) = sealed;
    let path = store.storagePath.clone();
    let intent = commit.clone();
    let context = journal(store)?.writeJournal(move |j| {
        let originals = replacement.as_deref().unwrap_or(&intent.originals);
        j.transaction(|tx| {
            super::preference_state::save_delta(tx, &owner, intent.append_additions, previous.as_ref(), &intent.replaced_additions)?;
            #[cfg(feature = "full")]
            if previous.as_ref().is_none_or(|old| owner.current.data.values != old.current.data.values) {
                Journal::index_owner_blobs(tx, &path)?;
            }
            Journal::mark_complete(tx, &intent.completed)?;
            if let Some(paths) = &paths { Journal::retire_covered(tx, paths, &sealed)?; }
            Journal::retire_ids(tx, intent.retired.iter().cloned())?;
            if originals.iter().any(|op| op.operation != "initialize") {
                compact_local(tx, &path, owner.format_progress, &owner.current.node, originals.iter())?;
            }
            Ok(())
        })?;
        let mut context = owner.current.data;
        context.values.clear();
        Ok(context)
    }).await?;
    let wrote_intent = values.commit.take().is_some();
    values.legacy = None;
    values.view = Some(context);
    // Failure to remove a finished intent is safe: the next open repeats the same SQL commit.
    if wrote_intent {
        match &commit.file {
            Some(file) => store.writePlaintextFile(file).await?,
            None => store.writeStoredPreferencesUnlocked(values).await?,
        }
    }
    store.publishCommitted(values);
    Ok(())
}

/// Saves a projection and the replay state that produced it.
async fn save(
    store: &PreferencesDataStore,
    values: &mut Preferences,
    snapshot: Snapshot,
    originals: Vec<SyncOperation>,
    completed: Vec<String>,
    reset: bool,
) -> Result<(), Error> {
    save_file(store, values, snapshot, originals, completed, reset, None, BTreeSet::new(), None, None, true).await
}

/// Prepares the durable file intent and publishes both halves of the commit.
async fn save_file(
    store: &PreferencesDataStore, values: &mut Preferences, snapshot: Snapshot,
    originals: Vec<SyncOperation>, completed: Vec<String>, reset: bool, file: Option<String>,
    retired: BTreeSet<String>,
    delta: Option<BTreeSet<String>>, previous: Option<OwnerState>, write_projection: bool,
) -> Result<(), Error> {
    let mut originals = originals;
    if reset { originals.push(initialization(store,&snapshot)?); }
    let commit = file_intent(&snapshot, originals, completed, file, retired, delta);
    let bytes = prepare_projection(store, values, &commit, write_projection).await?;
    publish_file(store, values, snapshot, &commit, previous, bytes).await
}

/// Retain the exact intent for recovery across the file and SQL publications.
fn file_intent(snapshot: &Snapshot, originals: Vec<SyncOperation>, completed: Vec<String>, file: Option<String>,
    retired: BTreeSet<String>, delta: Option<BTreeSet<String>>) -> Arc<FileCommit> {
    Arc::new(FileCommit {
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
    })
}

/// Prepare the recoverable bytes privately. Only the atomic rename needs owner admission.
async fn prepare_projection(store: &PreferencesDataStore, values: &mut Preferences, commit: &Arc<FileCommit>,
    write_projection: bool) -> Result<Option<Vec<u8>>, Error> {
    if !write_projection { return Ok(None); }
    values.commit = Some(commit.clone());
    values.legacy = None;
    store.encodeStoredPreferences(values).await.map(Some)
}

/// Publish a validated intent and complete the same recovery protocol as a local edit.
async fn publish_file(store: &PreferencesDataStore, values: &mut Preferences, snapshot: Snapshot, commit: &Arc<FileCommit>,
    previous: Option<OwnerState>, bytes: Option<Vec<u8>>) -> Result<(), Error> {
    if let Some(bytes) = bytes {
        store.publishBytes(bytes).await?;
        store.publishCommitted(values);
    }
    finish_commit(store, values, snapshot, commit, previous).await
}

/// Opens the replay state, importing the legacy projection once when needed.
async fn initialize(store: &PreferencesDataStore, values: &mut Preferences, additions: bool) -> Result<OwnerState, Error> {
    if values.commit.is_some() { recover(store, values).await?; }
    if let Some(mut existing) = state_for_write(store, additions).await? {
        if existing.current.data.owner.format != PreferencesDataStore::readSchemaVersion(values)? {
            if !additions {
                existing = state(store).await?.ok_or_else(|| Error::Message("Preference migration owner is missing".into()))?;
            }
            let inputs = journal(store)?.foldArchivedPreferenceOriginals(
                &store.storagePath, true, ReplayInputs::default(), |inputs, op| inputs.observe(&op, None)
                    .map_err(|error| crate::SyncOperationStore::SyncOperationStoreError::Message(error.to_string())),
            ).await?;
            let source = replay_start(store, existing.current.data.owner.format,
                values.get(&stringPreferencesKey(crate::PluginPreferenceSchema::KEY)), inputs).await?.data;
            let mut converted = preferences(existing.current.data.clone());
            store.migratePreferencesToCurrentSchema(&mut converted)?;
            existing.current.data = data(store,&converted)?;
            existing.format_progress = existing.current.data.owner.format;
            existing = journal(store)?.writeJournal(move |j| {
                j.transaction(|tx| {
                    format::save_source(tx, &source)?;
                    Journal::save_owner(tx, &existing)
                })?;
                Ok(existing)
            }).await?;
        }
        if !additions {
            existing.current.data.additions.clear();
            existing.current.covered.clear();
        }
        values.setReplayContext(&existing.current.data);
        return Ok(existing);
    }
    let paths = owner_paths(store)?;
    let baseline = Snapshot { damage: None,
        node: journal(store)?.localDeviceId().await?,
        data: data(store, values)?,
        covered: BTreeSet::new(),
        generation: 0,
    };
    // Import only identities represented by a nonempty legacy file and the highest revision.
    let mut baseline = journal(store)?.readJournalTask(move |j| j.read_snapshot(move |tx| {
        let mut baseline = baseline;
        for path in paths {
            tx.visitRows("SELECT id,business_time,origin,sequence FROM applied_originals WHERE target=?1 AND domain='preferences'",
                vec![super::text(&path)], &mut |row| {
                    if !baseline.data.values.is_empty() { baseline.covered.insert(row.valueAt(0)?.asString()?); }
                    let revision = super::preference_state::revision(&row, 1)?;
                    if baseline.data.revision.as_ref().is_none_or(|last| last < &revision) { baseline.data.revision = Some(revision); }
                    Ok(())
                })?;
        }
        Ok(baseline)
    })).await?;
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
        owner = journal(store)?.writeJournal(move |j| {
            j.transaction(|tx| Journal::save_owner(tx, &owner))?;
            Ok(owner)
        }).await?;
        values.setReplayContext(&owner.current.data);
    } else {
        // The import commit already persists the owner and its coverage together.
        save(store, values, owner.current.clone(), originals, vec![], false).await?;
    }
    if !additions {
        owner.current.data.additions.clear();
        owner.current.covered.clear();
    }
    Ok(owner)
}

/// Publishes a portable format contract as migrated state, preserving business order and coverage.
pub(crate) async fn declare_format(store: &PreferencesDataStore, key: &str, mut value: serde_json::Value) -> Result<(), Error> {
    let owner = store.clone();
    let key = key.to_owned();
    store.runTransaction("preferences.declareFormat", async move {
        let store = owner;
        store.loadUnlocked().await?;
        let mut values = store.loadedPreferences().expect("loaded file");
        if let Some(existing) = values.get(&stringPreferencesKey(&key)) {
            value = serde_json::to_value(crate::PluginPreferenceSchema::combine(&serde_json::from_value(existing.clone())?,&serde_json::from_value(value.clone())?)?)?;
        }
        let migrated = store.migratePreferencesToCurrentSchema(&mut values)?;
        let mut current = initialize(&store,&mut values, true).await?.current;
        if !migrated && values.get(&stringPreferencesKey(&key)) == Some(&value) { return Ok(()); }
        values.set(&stringPreferencesKey(&key),value);
        current.data = data(&store,&values)?;
        current.generation += 1;
        save(&store,&mut values,current,vec![],vec![],true).await?;
        store.queueChanged();
        Ok(())
    }).await
}

/// A layout move commits the migrated snapshot and exact coverage together.
/// It never reimports moved values as a newer business assignment.
pub(crate) async fn move_to(
    source: &PreferencesDataStore,
    destination: &PreferencesDataStore,
) -> Result<(), Error> {
    let mut current = snapshot(source).await?;
    let owner = destination.clone();
    destination.runTransaction("preferences.move", async move {
        let destination = &owner;
        let existing = if destination.storageHost.exists(&destination.storagePath)? {
            destination.loadUnlocked().await?;
            let mut values = destination.loadedPreferences().expect("loaded destination");
            destination.migratePreferencesToCurrentSchema(&mut values)?;
            let mut current = initialize(destination, &mut values, true).await?.current;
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
            existing.data = merge_checkpoints(destination, existing.data, current.data).await?;
            existing.covered.extend(current.covered);
            current = existing;
            values = preferences(current.data.clone());
        }
        current.generation = current
            .generation
            .checked_add(1)
            .ok_or_else(|| Error::Message("Snapshot generation overflow".into()))?;
        journal(destination)?
            .registerPreferenceOutbox(&destination.storagePath, destination.encryption.is_some()).await?;
        save(destination, &mut values, current, vec![], vec![], true).await?;
        destination.queueChanged();
        Ok(())
    }).await
}

/// Checks schema readiness without opening rows that hold business or replay data.
pub async fn is_prepared(store: &PreferencesDataStore) -> Result<bool, Error> {
    let format = store.syncSchemaVersion().await?;
    let path = store.storagePath.clone();
    Ok(journal(store)?.readJournalTask(move |reader| reader.prepared_owner_format(&path)).await? == Some(i64::from(format)))
}
/// Prepares a synchronized owner for subsequent replay.
pub async fn prepare(store: &PreferencesDataStore) -> Result<(), Error> {
    if store.syncDescriptor.is_none() {
        return Ok(());
    }
    let owner = store.clone();
    store.runTransaction("preferences.prepare", async move {
        snapshot_unlocked(&owner).await?;
        Ok(())
    }).await
}

/// Read and correct the same materialized view under the dataset lock. Missing
/// projection files recover from SQL; an existing file remains visible to CAS.
async fn snapshot_unlocked(store: &PreferencesDataStore) -> Result<Snapshot, Error> {
    let exists = store.storageHost.exists(&store.storagePath)?;
    let mut values = match store.readSnapshot().await {
        Ok(values) => values,
        Err(error @ (Error::Json(_) | Error::Encryption(_) | Error::Message(_))) => {
            operit_util::AppLogger::AppLogger::w("TransactionSync", &format!("sync_consistency.damaged owner={} error={error}", store.storagePath));
            let mut capture = Snapshot { damage: None, node: journal(store)?.localDeviceId().await?,
                data: Data::empty(file::preferenceOwner(&store.storagePath, store.schema.as_ref().map_or(0, |schema|schema.currentVersion))),
                covered: BTreeSet::new(), generation: 0 };
            if let Some(owner) = state(store).await? { capture = owner.current; }
            capture.damage = Some(super::digest(&store.storageHost.readBytes(&store.storagePath)?).map_err(Error::Message)?);
            return Ok(capture);
        },
        Err(error) => return Err(error),
    };
    let mut restored = false;
    if !exists {
        if let Some(owner) = state(store).await? {
            values = preferences(owner.current.data);
            restored = true;
        }
    }
    if values.commit.is_some() {
        recover(store, &mut values).await?;
    }
    let migrated = store.migratePreferencesToCurrentSchema(&mut values)?;
    let mut current = initialize(store, &mut values, true).await?.current;
    current.data.values = business_values(&values);
    // An absent, empty owner needs no placeholder. A real business deletion
    // lives in the SQL checkpoint and must not resurrect the previous record.
    let wrote_projection = (restored || migrated) && (exists || !current.data.values.is_empty());
    if wrote_projection { store.writeStoredPreferencesUnlocked(&values).await?; }
    store.publishCommitted(&values);
    if wrote_projection { store.queueChanged(); }
    Ok(current)
}

/// Load only counters that an absolute edit can overwrite, after routing and alias resolution.
/// Increment-only roots use the committed total and append without reading old contributions.
pub(crate) async fn load_assigned(store: &PreferencesDataStore, data: &mut Data, transactions: &[super::Transaction])
    -> Result<BTreeSet<String>, Error> {
    let mut roots = BTreeSet::new();
    let mut prefixes = BTreeSet::new();
    for edit in transactions.iter().flat_map(|tx| &tx.edits) {
        match edit {
            super::Edit::Increment { .. } => continue,
            super::Edit::ReplaceRecords { prefix, .. } => { prefixes.insert(prefix.clone()); }
            _ => { roots.insert(edit.key().to_owned()); }
        }
    }
    if roots.is_empty() && prefixes.is_empty() { return Ok(BTreeSet::new()); }
    let log = journal(store)?;
    let mut counters = Data::empty(data.owner.clone());
    counters.additions = std::mem::take(&mut data.additions);
    let (additions, scopes) = log.writeJournal(move |j| {
        let roots = roots.iter().map(String::as_str).collect();
        let prefixes = prefixes.iter().map(String::as_str).collect();
        let scopes = j.transaction(|tx| super::preference_state::load_assigned(tx, &mut counters, &roots, &prefixes))?;
        Ok((counters.additions, scopes))
    }).await?;
    data.additions = additions;
    Ok(scopes)
}

/// Commit one local mutation using the already locked owner as the SQL comparison base.
pub(crate) async fn commit_local(
    store: &PreferencesDataStore,
    previous: &Preferences,
    values: &mut Preferences,
) -> Result<(), Error> {
    journal(store)?.registerPreferenceOutbox(&store.storagePath, store.encryption.is_some()).await?;
    let mut previous = previous.clone();
    let format = PreferencesDataStore::readSchemaVersion(values)?;
    let incremental = PreferencesDataStore::readSchemaVersion(&previous)? == format;
    let mut owner = initialize(store, &mut previous, !incremental).await?;
    if owner.current.data.owner.format != format {
        owner.current.data.owner.format = format;
        owner.format_progress = format;
        owner = journal(store)?.writeJournal(move |j| {
            j.transaction(|tx| Journal::save_owner(tx, &owner))?;
            Ok(owner)
        }).await?;
    }
    let Some(mutation) = file::local_mutation(store, &previous, values)? else {
        return store.writeStoredPreferencesUnlocked(values).await;
    };
    let origin = format!("{}:preferences", journal(store)?.localDeviceId().await?);
    let original = journal(store)?.writeJournal(move |j| j.reserve(&origin, mutation)).await?;
    let entry = PreferencesSyncedEntry::fromOperation(&original)?;
    let transaction = entry.transaction()?;
    let mut current = owner.current.clone();
    let edits = std::slice::from_ref(&transaction);
    let delta = if incremental {
        Some(load_assigned(store, &mut current.data, edits).await?)
    } else {
        None
    };
    let data = current.data;
    current.data = storageOperation(store.storageHost.as_ref(), "replay local preference edit", move || {
        data.into_applied_batch(std::slice::from_ref(&transaction)).map_err(Error::Message)
    }).await??;
    current.data.values = business_values(values);
    current.covered.insert(original.opId.clone());
    current.generation += 1;
    save_file(store, values, current, vec![original], vec![], false, None, BTreeSet::new(), delta, Some(owner), true).await
}

/// Reads the file and its committed checkpoint under the owner lock.
pub async fn snapshot(store: &PreferencesDataStore) -> Result<Snapshot, Error> {
    let owner = store.clone();
    store.runTransaction("preferences.snapshot", async move { snapshot_unlocked(&owner).await }).await
}

/// Completes an interrupted file intent before querying the committed identity index.
pub(crate) async fn coverage(store: &PreferencesDataStore) -> Result<BTreeSet<String>, Error> {
    let owner = store.clone();
    store.runTransaction("preferences.coverage", async move {
        let store = &owner;
        if let Some(mut values) = store.loadedPreferences() {
            if values.commit.is_some() { recover(store, &mut values).await?; }
        }
        let mut reader = journal(store)?.journalReader().await?;
        let path = store.storagePath.clone();
        let host = store.storageHost.clone();
        Ok(storageFuture(store.storageHost.as_ref(), "preferences.coverage.read", async move {
            reader.owner_coverage(&path, host.as_ref()).await
        }).await??)
    }).await
}

/// Include historical paths redirected to this owner without decoding their payloads.
pub(crate) async fn has_history(store: &PreferencesDataStore) -> Result<bool, Error> {
    let paths = owner_paths(store)?;
    Ok(journal(store)?.readJournalTask(move |reader| {
        Ok(!reader.0.query("SELECT 1 FROM applied_originals WHERE domain='preferences'
            AND target IN (SELECT value FROM json_each(?1)) LIMIT 1",
            vec![super::text(&serde_json::to_string(&paths)?)])?.is_empty())
    }).await?)
}

/// Locations are valid only within the read transaction that produced them.
#[derive(Clone, Copy)]
enum Original<'a> { Archived(i64, Option<&'a SyncOperation>), Incoming(&'a SyncOperation) }

struct HistoryRow<'a> {
    source: Original<'a>,
    time: i64,
    initialization: bool,
    metadata: bool,
    format: i64,
}

/// Order immutable locations with the same per-author queues as the transaction engine.
fn history_rows<'a>(tx: &mut dyn operit_host_api::RuntimeSqliteTransaction, paths: &[String],
    incoming: &'a [SyncOperation], covered: Option<&BTreeSet<String>>,
) -> Result<Vec<HistoryRow<'a>>, Error> {
    let mut pending = super::unique(incoming, |op| &op.opId).map_err(Error::Message)?;
    let mut origins = super::OriginQueues::new();
    let mut complete = true;
    for path in paths {
        tx.visitRows("SELECT o.rowid,o.id,o.business_time,o.origin,o.sequence,json_extract(o.header,'$.operation'),
                o.format_version,coalesce(json_extract(o.header,'$.route.merge_metadata'),0)
            FROM originals o WHERE o.target=?1 AND o.domain='preferences'
            AND NOT EXISTS (SELECT 1 FROM journal_work w WHERE w.id=o.id) ORDER BY o.origin,o.sequence",
            vec![super::text(path)], &mut |row| {
                let id = row.valueAt(1)?.asString()?;
                let location = row.valueAt(0)?.asI64()?;
                complete &= covered.is_none_or(|ids| ids.contains(&id));
                let time = row.valueAt(2)?.asI64()?;
                let origin = row.valueAt(3)?.asString()?;
                let operation = row.valueAt(5)?.asString()?;
                let item = HistoryRow { source: Original::Archived(location, pending.remove(&id)), time,
                    initialization: operation == "initialize",
                    metadata: origin.starts_with("~import:") || operation == "alias" || row.valueAt(7)?.asI64()? != 0,
                    format: row.valueAt(6)?.asI64()? };
                let revision = Revision { createdAt: time, originDeviceId: origin, sequence: row.valueAt(4)?.asI64()? };
                super::enqueue(&mut origins, revision, item).map_err(operit_host_api::HostError::new)
            })?;
    }
    if !complete { return Ok(Vec::new()); }
    for op in pending.into_values() {
        let revision = Revision::fromOperation(op);
        let item = HistoryRow { source: Original::Incoming(op), time: revision.createdAt, initialization: op.operation == "initialize",
            metadata: op.originDeviceId.starts_with("~import:") || crate::PreferenceMerge::isMergeMetadata(op),
            format: op.payload["schemaVersion"].as_i64().unwrap_or(0) };
        super::enqueue(&mut origins, revision, item).map_err(Error::Message)?;
    }
    Ok(super::by_revision(origins).collect())
}

/// A catalog needs all alias decisions before editing. Independent owners can index effects as they replay.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum ReplayMode { Direct, Compact, Catalog }

/// Only entries requiring whole-owner rules need to survive the decoding pass.
#[derive(Default)]
pub(crate) struct ReplayBatch {
    pub(crate) entries: Vec<PreferencesSyncedEntry>,
    pub(crate) effects: super::compaction::Footprints,
    pub(crate) complete: bool,
    local: Vec<String>,
}

impl ReplayBatch {
    /// Keep local identities for indexing after the file commit, never their JSON payloads.
    fn push(&mut self, op: &SyncOperation, local: &str) -> Result<(), Error> {
        self.entries.push(PreferencesSyncedEntry::fromOperation(op)?);
        if local_compaction_candidate(op, local) { self.local.push(op.opId.clone()); }
        Ok(())
    }
}

/// Resolve checkpoints before applying any edits. A prefix is safe only if the live suffix
/// reconstructs the committed state exactly, including counter contributions and tombstones.
async fn replay_history(store: &PreferencesDataStore, paths: Vec<String>, current: Snapshot, incoming: Vec<SyncOperation>,
    mut checkpoints: BTreeMap<String, Initialization>, mode: ReplayMode, cutoff: Option<i64>,
) -> Result<Option<(Snapshot, ReplayBatch)>, Error> {
    let mut reader = journal(store)?.journalReader().await?;
    let owner = store.clone();
    storageFuture(store.storageHost.as_ref(), "preferences.history", async move {
        let store = &owner;
        let log = journal(store)?;
        let mut tx = reader.0.beginReadTransaction()?;
        let result = async {
            let rows = history_rows(tx.as_mut(), &paths, &incoming, cutoff.map(|_| &current.covered))?;
            let edits = rows.iter().filter(|row| !row.initialization);
            let format = current.data.owner.format;
            let native = edits.clone().all(|row| !row.metadata && row.format == i64::from(format));
            let count = edits.clone().take_while(|row| cutoff.is_none_or(|time| row.time <= time)).count();
            if cutoff.is_some() {
                if count == 0 { return Ok(None); }
                if count == edits.clone().count() { return Ok(Some((current, ReplayBatch::default()))); }
                if !native { return Ok(None); }
            }
            let mut encryption = None;
            let mut read = |source| -> Result<Cow<'_, SyncOperation>, Error> {
                Ok(match source {
                    Original::Archived(row, duplicate) => {
                        let op = log.decodeOperationPayloadWithEncryption(Journal::read_original_at(tx.as_mut(), row)?, &mut encryption)?;
                        if let Some(copy) = duplicate { super::verify_original(&copy.opId, &op, copy).map_err(Error::Message)?; }
                        Cow::Owned(op)
                    }
                    Original::Incoming(op) => Cow::Borrowed(op),
                })
            };
            let mut inputs = ReplayInputs::default();
            let mut imports = BTreeSet::new();
            for row in rows.iter().filter(|row| row.initialization || row.metadata) {
                let op = read(row.source)?;
                inputs.observe(&op, checkpoints.remove(&op.opId))?;
                if op.originDeviceId.starts_with("~import:") {
                    if let Some(ids) = op.payload.get("importCoverage") {
                        imports.extend(<Vec<String> as serde::Deserialize>::deserialize(ids)?);
                    }
                }
            }
            let mut start = replay_start(store, format, current.data.values.get(crate::PluginPreferenceSchema::KEY), inputs).await?;
            start.covered.append(&mut imports);
            let local = format!("{}:preferences", start.node);
            let stream = native && mode != ReplayMode::Catalog
                && (cutoff.is_some() || !start.data.values.contains_key(crate::PreferenceMerge::PLUGIN_MERGE_DECLARATION_KEY));
            let mut batch = ReplayBatch { complete: true, ..Default::default() };
            let mut transactions = Vec::new();
            let mut sealed = None;
            for (index, row) in edits.enumerate() {
                let op = read(row.source)?;
                if cutoff.is_none() && start.covered.contains(&op.opId) {
                    PreferencesSyncedEntry::fromOperation(&op)?;
                    batch.complete = false;
                    continue;
                }
                if index < count { start.covered.insert(op.opId.clone()); }
                if stream {
                    if cutoff.is_some() && op.payload["schemaVersion"].as_u64() != Some(u64::from(format)) { return Ok(None); }
                    let mut entry = PreferencesSyncedEntry::fromOperation(&op)?;
                    entry.routeTo(&store.storagePath);
                    let transaction = entry.transaction()?;
                    if mode == ReplayMode::Compact {
                        batch.effects.preference(&transaction).map_err(Error::Message)?;
                        if local_compaction_candidate(&op, &local) { batch.local.push(op.opId.clone()); }
                    }
                    transactions.push(transaction);
                } else {
                    batch.push(&op, &local)?;
                }
                if index + 1 == count || (index + 1) % 64 == 0 {
                    start.data = start.data.into_applied_batch(&transactions).map_err(Error::Message)?;
                    transactions.clear();
                    if cutoff.is_some() && index + 1 == count { sealed = Some(start.data.clone()); }
                    store.storageHost.yieldStorageTurn().await?;
                }
            }
            start.data = start.data.into_applied_batch(&transactions).map_err(Error::Message)?;
            if let Some(prefix) = sealed {
                if start.data != current.data { return Ok(None); }
                start.data = prefix;
            }
            Ok(Some((start, batch)))
        }.await;
        tx.rollback()?;
        result
    }).await?
}

/// Checkpoint only the expired prefix. A live suffix must reproduce the full committed state.
#[cfg(feature = "sqlite-journal")]
pub(crate) async fn seal_expired(store: &PreferencesDataStore, cutoff: i64) -> Result<bool, Error> {
    crate::SyncOperationStore::CommitNotices::new().scope(async {
        let owner = store.clone();
        let Some((base, paths)) = store.runTransaction("preferences.sealBase", async move {
            let store = &owner;
            store.loadUnlocked().await?;
            let mut values = store.loadedPreferences().expect("loaded preference file");
            if values.commit.is_some() { recover(store, &mut values).await?; }
            if !store.schemaIsCurrent(&values)? || !is_prepared(store).await? {
                if snapshot_unlocked(store).await?.damage.is_some() { return Ok(None); }
            }
            let base = store.loadedPreferences().expect("prepared preference file");
            let paths = owner_paths(store)?;
            Ok::<_, Error>(Some((base, paths)))
        }).await? else { return Ok(false); };
        let Some(owner) = read_replay_owner(store).await? else { return Ok(false); };
        let mut current = owner.current;
        current.data.values = business_values(&base);
        let generation = current.generation;
        if has_unapplied_history(store).await? { return Ok(false); }
        let Some((baseline, _)) = replay_history(store, paths.clone(), current, Vec::new(), BTreeMap::new(), ReplayMode::Direct, Some(cutoff)).await?
            else { return Ok(false); };
        let encrypted = store.encryption.is_some();
        let (operation, covered) = storageOperation(store.storageHost.as_ref(), "encode preference retention checkpoint", move || {
            let covered = baseline.covered.clone();
            let operation = Initialization::from_snapshot(baseline)
                .inline_operation("preferences", encrypted).map_err(Error::Message)?;
            Ok::<_, Error>((operation, covered))
        }).await??;
        let owner = store.clone();
        store.runTransaction("preferences.seal", async move {
            if !still_current(&owner, &base, generation, &paths).await? || has_unapplied_history(&owner).await? { return Ok(false); }
            journal(&owner)?.seal_preference_history(operation, paths, covered).await?;
            Ok(true)
        }).await
    }).await
}

/// Export a complete file and its checkpoint under the same dataset lock.
pub async fn file_snapshot(store: &PreferencesDataStore, expected: &str) -> Result<String, Error> {
    let owner = store.clone();
    let expected = expected.to_owned();
    store.runTransaction("preferences.export", async move {
        let store = &owner;
        let current = snapshot_unlocked(store).await?;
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
    }).await
}

/// Replaces a matching checkpoint with the supplied replay state.
pub async fn repair(store: &PreferencesDataStore, expected: &str, source: &Snapshot) -> Result<bool, Error> {
    repair_file(store, expected, source, None).await
}

/// Repairs a matching projection and checkpoint from the supplied source.
pub async fn repair_file(store: &PreferencesDataStore, expected: &str, source: &Snapshot, file: Option<&str>) -> Result<bool, Error> {
    let owner = store.clone();
    let expected = expected.to_owned();
    let source = source.clone();
    let file = file.map(str::to_owned);
    store.runTransaction("preferences.repair", async move {
        let store = &owner;
        let absent = expected.is_empty() && state(store).await?.is_none() && !store.storageHost.exists(&store.storagePath)?;
        if expected.is_empty() && !absent { return Ok(false); }
        let mut current = if absent {
            // A new generic file adopts the source format; it has no old format to migrate.
            if source.data.owner != file::preferenceOwner(&store.storagePath, source.data.owner.format)
                || store.schema.as_ref().is_some_and(|schema| schema.currentVersion != source.data.owner.format) {
                return Err(Error::Message("Source file format/layout is not supported".into()));
            }
            Snapshot { damage: None, node: journal(store)?.localDeviceId().await?, data: Data::empty(source.data.owner.clone()),
                covered: BTreeSet::new(), generation: 0 }
        } else { snapshot_unlocked(store).await? };
        let expected = if absent { current.token().map_err(Error::Message)? } else { expected.to_owned() };
        let unchanged = !absent && current.damage.is_none() && current.data == source.data && match file.as_deref() {
            Some(file) => store.storageHost.exists(&store.storagePath)? && store.readPlaintextFile()? == file,
            None => true,
        };
        if !current.replace(&expected, &source).map_err(Error::Message)? { return Ok(false); }
        let mut values = match file.as_deref() {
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
        journal(store)?.registerPreferenceOutbox(&store.storagePath, store.encryption.is_some()).await?;
        if unchanged {
            // Only SQL changes when the correct file already exists. No file/SQL handoff is needed.
            values.setReplayContext(&current.data);
            let original = initialization(store,&current)?;
            journal(store)?.appendOperations(std::slice::from_ref(&original)).await?;
            let sealed = current.covered.clone();
            current.covered.insert(original.opId);
            let owner = OwnerState { legacy_baseline: None, format_progress: current.data.owner.format,
                layout_progress: current.data.owner.layout, current };
            let paths = owner_paths(store)?;
            journal(store)?.writeJournal(move |j| j.transaction(|tx| {
                Journal::retire_covered(tx,&paths,&sealed)?;
                Journal::save_owner(tx,&owner)
            })).await?;
            store.publishCommitted(&values);
        } else {
            save_file(store, &mut values, current, vec![], vec![], true, file, BTreeSet::new(), None, None, true).await?;
        }
        if !unchanged { store.queueChanged(); }
        Ok(true)
    }).await
}

/// Returns the immutable identities of initialization operations.
fn history_initialization_ids(originals: &[SyncOperation]) -> impl Iterator<Item=String> + '_ {
    originals.iter().filter(|op|op.operation == "initialize").map(|op|op.opId.clone())
}

/// The published file and the normalized SQL generation must still describe the same owner.
async fn still_current(store: &PreferencesDataStore, base: &Preferences, generation: u64, paths: &[String]) -> Result<bool, Error> {
    let path = store.storagePath.clone();
    Ok(store.loadedPreferences().is_some_and(|cached| cached.sharesSnapshot(base) && cached.commit.is_none())
        && owner_paths(store)? == paths
        && journal(store)?.readJournalTask(move |reader| reader.owner_generation(&path)).await? == Some(generation))
}

/// Replays and commits one owner, releasing its writer while applying the merge rule.
pub(crate) async fn apply<F>(
    store: &PreferencesDataStore,
    originals: &[SyncOperation],
    reindex: bool, mode: ReplayMode,
    mut checkpoints: BTreeMap<String, Initialization>,
    rule: F,
) -> Result<BTreeMap<String, String>, Error>
where
    F: AsyncFn(&mut Preferences, &mut ReplayBatch, Option<&mut BTreeSet<String>>)
        -> Result<(BTreeMap<String, String>, BTreeSet<String>), Error>,
{
    for _ in 0..2 {
        if let Some(aliases) = plan_replay(store, originals, reindex, mode, std::mem::take(&mut checkpoints), &rule).await? {
            return Ok(aliases);
        }
    }
    Err(owner_changed(store))
}

/// Repeated conflicting edits leave the durable original pending for the next delivery.
fn owner_changed(store: &PreferencesDataStore) -> Error {
    crate::SyncOperationStore::SyncOperationStoreError::Message(
        format!("Preference owner changed during replay: {}", store.storagePath)).into()
}

/// Capture a bounded owner, compute without its writer, and revalidate before any publication.
async fn plan_replay<F>(
    store: &PreferencesDataStore,
    originals: &[SyncOperation],
    reindex: bool, mode: ReplayMode,
    checkpoints: BTreeMap<String, Initialization>,
    rule: &F,
) -> Result<Option<BTreeMap<String, String>>, Error>
where
    F: AsyncFn(&mut Preferences, &mut ReplayBatch, Option<&mut BTreeSet<String>>)
        -> Result<(BTreeMap<String, String>, BTreeSet<String>), Error>,
{
    crate::SyncOperationStore::CommitNotices::new().scope(async {
        let store_owner = store.clone();
        let (mut values, projection, legacy_projection, version, mut owner, base, paths) =
            store.runTransaction("preferences.replayBase", async move {
                let store = &store_owner;
                store.loadUnlocked().await?;
                let mut values = store.loadedPreferences().expect("loaded file");
                let projection = values.values.clone();
                let legacy_projection = values.legacy.is_some();
                store.migratePreferencesToCurrentSchema(&mut values)?;
                let version = PreferencesDataStore::readSchemaVersion(&values)?;
                let owner = initialize(store, &mut values, false).await?;
                let base = store.loadedPreferences().expect("initialized owner");
                let paths = owner_paths(store)?;
                Ok::<_, Error>((values, projection, legacy_projection, version, owner, base, paths))
            }).await?;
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
        let generation = owner.current.generation;
        let replay = reindex || originals.iter().any(|op| op.operation == "initialize"
            || crate::PreferenceMerge::isMergeMetadata(op)
            || !increments && owner.current.data.revision.as_ref().is_some_and(|latest| !super::newer(&Revision::fromOperation(op), latest))
            || op.payload.get("schemaVersion").and_then(serde_json::Value::as_u64).unwrap_or(0) < u64::from(owner.current.data.owner.format))
            || has_unapplied_history(store).await?;
        let (start, mut batch) = if replay {
            let mut base = owner.current;
            base.data.values.clear();
            if let Some(schema) = values.get(&stringPreferencesKey(crate::PluginPreferenceSchema::KEY)) {
                base.data.values.insert(crate::PluginPreferenceSchema::KEY.into(), schema.clone());
            }
            let result = replay_history(store, paths.clone(), base, originals.to_vec(), checkpoints, mode, None).await?;
            let Some(full) = read_replay_owner(store).await? else { return Ok(None); };
            if full.current.generation != generation { return Ok(None); }
            owner = full;
            result.expect("full replay always produces a snapshot")
        } else {
            if !incremental {
                let Some(full) = read_replay_owner(store).await? else { return Ok(None); };
                if full.current.generation != generation { return Ok(None); }
                owner = full;
            }
            let mut start = owner.current.clone();
            let local = format!("{}:preferences", start.node);
            let mut batch = ReplayBatch::default();
            let ordered = super::ordered(originals, |op| &op.opId, |op| Revision::fromOperation(op)).map_err(Error::Message)?;
            for op in &ordered {
                if op.originDeviceId.starts_with("~import:") {
                    if let Some(ids) = op.payload.get("importCoverage") {
                        start.covered.extend(<Vec<String> as serde::Deserialize>::deserialize(ids)?);
                    }
                }
            }
            for op in ordered {
                if start.covered.insert(op.opId.clone()) { batch.push(op, &local)?; }
            }
            (start, batch)
        };
        values = preferences(start.data);
        let mut delta = (incremental && !replay).then(BTreeSet::new);
        let (aliases, mut retired) = rule(&mut values, &mut batch, delta.as_mut()).await?;
        let mut data = values.view.take().expect("replayed view");
        data.owner = file::preferenceOwner(&store.storagePath, PreferencesDataStore::readSchemaVersion(&values)?);
        data.values = business_values(&values);
        let current = Snapshot { data, node: owner.current.node.clone(), generation: generation + 1, ..start };
        let changed = current.data != owner.current.data || current.covered != owner.current.covered;
        let prepared = if changed {
            // Only initializations need their original payload in the durable recovery intent.
            let commit = file_intent(&current, originals.iter().filter(|op| op.operation == "initialize").cloned().collect(),
                originals.iter().map(|op| op.opId.clone()).collect(), None, std::mem::take(&mut retired), delta);
            let write_projection = values.values != projection || legacy_projection;
            let bytes = prepare_projection(store, &mut values, &commit, write_projection).await?;
            Some((commit, bytes))
        } else { None };
        let completion = prepared.is_none().then(|| originals.to_vec());
        let store_owner = store.clone();
        let committed = store.runTransaction("preferences.replayCommit", async move {
            let store = &store_owner;
            if !still_current(store, &base, generation, &paths).await? { return Ok(false); }
            let node = current.node.clone();
            let format = current.data.owner.format;
            if let Some((commit, bytes)) = prepared {
                publish_file(store, &mut values, current, &commit, Some(owner), bytes).await?;
                store.queueChanged();
            }
            let log = journal(store)?;
            if !retired.is_empty() || !batch.local.is_empty() {
                let path = store.storagePath.clone();
                let decoder = log.clone();
                log.writeJournal(move |j| j.transaction(|tx| {
                    Journal::retire_ids(tx, retired)?;
                    let mut encryption = None;
                    for id in batch.local {
                        // A normal local commit already indexed its effects. Only seed missing survivors.
                        for row in tx.query("SELECT rowid FROM originals WHERE id=?1 AND NOT EXISTS
                            (SELECT 1 FROM _operit_compacted WHERE id=?1)", vec![super::text(&id)])? {
                            let op = decoder.decodeOperationPayloadWithEncryption(
                                Journal::read_original_at(tx, row.valueAt(0)?.asI64()?)?, &mut encryption)?;
                            compact_local(tx, &path, format, &node, [&op])?;
                        }
                    }
                    Ok(())
                })).await?;
            }
            if let Some(ops) = completion.filter(|ops| !ops.is_empty()) { log.completeOwnedOperations(ops).await?; }
            Ok(true)
        }).await?;
        Ok(committed.then_some(aliases))
    }).await
}

#[path = "PreferenceMigration.rs"]
mod format;
pub(crate) use format::migrate_entries;
