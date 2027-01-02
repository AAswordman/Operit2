//! Executes the shared preference merge declarations for Rust owners and plugins.
use tokio::sync::OnceCell;
use std::rc::Rc;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use operit_host_api::RuntimeStorageHost;
use operit_host_api::PluginStorage::{
    StoragePreferencesMergeCatalog, StoragePreferencesMergeDescriptor,
    StoragePreferencesMergeKey, StoragePreferencesMergePathSegment,
};
pub use operit_host_api::PluginStorage::PLUGIN_MERGE_DECLARATION_KEY;
use serde_json::Value;
use crate::MergeRules::uniqueNames;

use crate::PreferencesDataStore::{
    stringPreferencesKey, Preferences, PreferencesDataStore, PreferencesDataStoreError,
    PreferencesSyncedEntry,
};
use crate::SyncOperationStore::SyncOperation;
use crate::Transaction::preference::{ReplayBatch, ReplayMode};

/// Selects immutable merge declarations and explicit identity decisions without decoding business values.
pub(crate) fn isMergeMetadata(operation: &SyncOperation) -> bool {
    operation.domain == "preferences" && (operation.operation == "alias"
        || [PLUGIN_MERGE_DECLARATION_KEY,crate::PluginPreferenceSchema::KEY].contains(&operation.payload["key"].as_str().unwrap_or_default())
        || operation.payload["entries"].as_array().is_some_and(|entries| {
            entries.iter().any(|entry| [PLUGIN_MERGE_DECLARATION_KEY,crate::PluginPreferenceSchema::KEY].contains(&entry["key"].as_str().unwrap_or_default()))
        }))
}

/// Binds the shared data declaration to its owning preference store.
#[derive(Clone, Debug)]
pub struct PreferenceMergeStore {
    pub path: String,
    pub encrypted: bool,
    pub open: fn(Arc<dyn RuntimeStorageHost>, &str) -> PreferencesDataStore,
    pub merge: StoragePreferencesMergeDescriptor,
}

impl PreferenceMergeStore {
    /// Declares an owner of ordinary typed values without catalog or reference side effects.
    pub fn values(
        path: impl Into<String>,
        encrypted: bool,
        open: fn(Arc<dyn RuntimeStorageHost>, &str) -> PreferencesDataStore,
    ) -> Self {
        Self {
            path: path.into(),
            encrypted,
            open,
            merge: StoragePreferencesMergeDescriptor {
                version: 1,
                catalog: None,
                references: Vec::new(),
                projection: None,
            },
        }
    }
}

/// Collects store ownership without introducing another merge declaration model.
#[derive(Clone, Debug, Default)]
pub struct PreferenceMergeSchema {
    pub stores: Vec<PreferenceMergeStore>,
}

impl PreferenceMergeSchema {
    /// Resolves native declarations, dynamic Space records and Space-owned plugin preferences.
    /// An unrelated file is not an implicit preference owner.
    pub fn owner(&self, path: &str) -> Result<Option<PreferenceMergeStore>, String> {
        if let Some(owner) = self.stores.iter().find(|store| store.path == path) {
            return Ok(Some(owner.clone()));
        }
        if let Some(owner) = crate::CoreSpaceStore::CoreSpaceStore::preferenceSyncStore(path) {
            return Ok(Some(owner));
        }
        use operit_util::RuntimeStorageLayout::{PLUGIN_DATA_SPACE_DIR_PATH, PLUGIN_DATA_DEVICE_DIR_PATH};
        if ![PLUGIN_DATA_SPACE_DIR_PATH, PLUGIN_DATA_DEVICE_DIR_PATH].iter()
            .any(|root| path.starts_with(&format!("{root}/"))) {
            return Ok(None);
        }
        let canonical = operit_util::PluginStoragePaths::resolveStoragePath(path)?;
        if canonical != path || !path.ends_with(".preferences.json") {
            return Err("Invalid synchronized plugin preference path".into());
        }
        use operit_util::RuntimeStorageLayout::{runtimeStorageOwnership, RuntimeStorageOwnership};
        if runtimeStorageOwnership(path)? != RuntimeStorageOwnership::Space {
            return Ok(None);
        }
        Ok(Some(PreferenceMergeStore::values(path, false, |storage, path| PreferencesDataStore::newWithStorage(storage, path))))
    }

    /// Uses the same validated declaration for local snapshots and historical transactions.
    fn declarePlugin(&mut self, path: &str, merge: StoragePreferencesMergeDescriptor) -> Result<(), String> {
        validatePluginDeclaration(path, &merge)?;
        if let Some(owner) = self.stores.iter_mut().find(|owner| owner.path == path) {
            if owner.encrypted { return Err("Plugin preference declarations require an unencrypted plugin store".into()); }
            owner.merge = combineDeclarations(&owner.merge, &merge)?;
        } else {
            let mut owner = PreferenceMergeStore::values(path, false, |storage, path| PreferencesDataStore::newWithStorage(storage, path));
            owner.merge = merge;
            self.stores.push(owner);
        }
        Ok(())
    }

    /// Iterates the catalogs together with their explicit storage ownership.
    fn catalogs(&self) -> impl Iterator<Item = (&PreferenceMergeStore, &StoragePreferencesMergeCatalog)> {
        self.stores.iter().filter_map(|store| store.merge.catalog.as_ref().map(|catalog| (store, catalog)))
    }
}

/// Identifies owners whose archived edits can be compacted independently.
fn independentHistory<'a>(store: &PreferencesDataStore, owners: impl IntoIterator<Item = &'a PreferenceMergeStore>) -> bool {
    store.schema.as_ref().is_none_or(|schema| schema.currentVersion == 0 || schema.migrate.independent)
        && owners.into_iter().all(|owner| owner.merge.catalog.is_none()
            && owner.merge.references.is_empty() && owner.merge.projection.is_none())
}

/// Validates the shared declaration contract before owner-specific namespace checks.
fn validateDeclaration(descriptor: &StoragePreferencesMergeDescriptor) -> Result<(), String> {
    if descriptor.version != 1 || descriptor.references.len() > 256 {
        return Err("Invalid preference merge declaration".into());
    }
    if let Some(catalog) = &descriptor.catalog {
        if catalog.key_prefix.is_empty() || catalog.identity_field.is_empty()
            || catalog.name_field.is_empty() || catalog.identity_field == catalog.name_field
            || catalog.ignored_fields.iter().any(|field| field == &catalog.name_field)
            || catalog.ignored_fields.len() > 64 || catalog.retired_keys.len() > 64 {
            return Err("Invalid preference merge catalog declaration".into());
        }
    }
    for reference in &descriptor.references {
        if reference.target.is_empty() || reference.target.len() > 512
            || !reference.target.ends_with(".preferences.json")
            || !reference.target.starts_with("runtime/")
            || reference.target.split('/').any(|part| part.is_empty() || part == "." || part == "..")
            || reference.target.chars().any(|character| character.is_control() || character == '\\')
            || reference.path.len() > 32 {
            return Err("Invalid preference merge reference declaration".into());
        }
        match &reference.key {
            StoragePreferencesMergeKey::Exact { key } if key.is_empty() || key == PLUGIN_MERGE_DECLARATION_KEY =>
                return Err("Invalid preference reference key".into()),
            StoragePreferencesMergeKey::Records { prefix, .. } if prefix.is_empty() =>
                return Err("Invalid preference record selector".into()),
            _ => {}
        }
        for (index, segment) in reference.path.iter().enumerate() {
            match segment {
                StoragePreferencesMergePathSegment::Field { name }
                | StoragePreferencesMergePathSegment::Variant { name } if name.is_empty() =>
                    return Err("Invalid preference reference path".into()),
                StoragePreferencesMergePathSegment::Identity { .. } if index + 1 != reference.path.len() =>
                    return Err("Preference identity selector must be terminal".into()),
                _ => {}
            }
        }
    }
    if let Some(projection) = &descriptor.projection {
        if descriptor.catalog.is_none() || projection.selection_key.is_empty()
            || projection.source_field.is_empty() || projection.fields.len() > 256
            || projection.retired_keys.len() > 64 {
            return Err("Invalid preference projection declaration".into());
        }
    }
    Ok(())
}

/// Validates aggregate limits and relationships after every owner's shared contract is checked.
fn validateSchema(schema: &PreferenceMergeSchema) -> Result<(), String> {
    let mut paths = BTreeSet::new();
    let mut catalogs = BTreeMap::new();
    let mut referenceCount = 0;
    let mut projectionCount = 0;
    for store in &schema.stores {
        validateDeclaration(&store.merge)?;
        if store.path.is_empty()
            || store.path.len() > 512
            || store.path.chars().any(char::is_control)
            || !paths.insert(store.path.as_str())
        {
            return Err("Invalid or duplicate preference merge store declaration".into());
        }
        if let Some(catalog) = &store.merge.catalog {
            catalogs.insert(store.path.as_str(), catalog);
        }
        referenceCount += store.merge.references.len();
        projectionCount += usize::from(store.merge.projection.is_some());
    }
    if catalogs.len() > 64 || referenceCount > 256 || projectionCount > 64 {
        return Err("Preference merge declaration exceeds resource limits".into());
    }
    for store in &schema.stores {
        let mut references = BTreeSet::new();
        for reference in &store.merge.references {
            if !references.insert((&reference.key, &reference.path)) {
                return Err("Invalid preference merge reference declaration".into());
            }
        }
        if let Some(projection) = &store.merge.projection {
            if !store.merge.references.iter().any(|reference| {
                reference.key
                    == StoragePreferencesMergeKey::Exact {
                        key: projection.selection_key.clone(),
                    }
                    && reference.path.is_empty()
                    && reference.target == store.path
            }) {
                return Err("Invalid preference projection declaration".into());
            }
            let catalog = catalogs
                .get(store.path.as_str())
                .ok_or("Projection requires a declared entity catalog")?;
            let mut projectedKeys = BTreeSet::new();
            for key in projection.fields.values() {
                if key.is_empty()
                    || key == &projection.selection_key
                    || keyMatches(key, catalog)
                    || !projectedKeys.insert(key)
                {
                    return Err("Invalid or overlapping preference projection field".into());
                }
            }
        }
    }
    Ok(())
}

#[derive(Clone)]
struct ConfigRecord {
    id: String,
    key: String,
    value: Value,
}

/// Checks plugin storage ownership before applying the shared declaration validator.
pub(crate) fn validatePluginDeclaration(path: &str, descriptor: &StoragePreferencesMergeDescriptor) -> Result<(), String> {
    let canonical = operit_util::PluginStoragePaths::resolveStoragePath(path)?;
    if canonical != path || !path.ends_with(".preferences.json") {
        return Err("Invalid plugin preference merge declaration".into());
    }
    validateDeclaration(descriptor)
}

/// Retains the fuller contract only when existing rules are unchanged and new keys are appended.
pub(crate) fn combineDeclarations(a: &StoragePreferencesMergeDescriptor, b: &StoragePreferencesMergeDescriptor) -> Result<StoragePreferencesMergeDescriptor, String> {
    validateDeclaration(a)?;
    validateDeclaration(b)?;
    let (short, long) = if a.references.len() <= b.references.len() { (a, b) } else { (b, a) };
    if short.version != long.version || short.catalog != long.catalog || short.projection != long.projection
        || !long.references.starts_with(&short.references)
        || long.references[short.references.len()..].iter().any(|reference| match &reference.key {
            StoragePreferencesMergeKey::Exact { key } => short.references.iter().any(|existing| existing.key.matches(key)),
            StoragePreferencesMergeKey::Records { .. } => true,
        }) {
        return Err("Conflicting preference merge declarations".into());
    }
    Ok(long.clone())
}

/// Reports a dataset commit or terminal skip without sharing failure boundaries with other datasets.
pub struct PreferenceMergeOutcome {
    pub paths: BTreeSet<String>,
    pub operations: Vec<SyncOperation>,
    /// Layout explicitly retired this target; originals remain in the journal.
    pub skipped: bool,
    pub result: Result<BTreeMap<String, String>, String>,
}

/// Applies each dataset independently; stable references do not join commit or failure boundaries.
pub async fn applyIndependentOperations<F>(
    storage: Arc<dyn RuntimeStorageHost>, schema: &PreferenceMergeSchema,
    history: &[SyncOperation], incoming: &[SyncOperation], retain: F,
) -> Vec<PreferenceMergeOutcome>
where F: Fn(&str, &str) -> bool + Copy {
    let result = async {
        let registry = registry(storage.clone(), schema, history.iter().chain(incoming), retain).await?;
        registry.journal.appendOperations(history).await.map_err(|e|e.to_string())?;
        let mut report = registry.receive(incoming).await?;
        if incoming.is_empty() {
            // Retry pending work and explicitly supplied history; prepare only requested files.
            let replay = history.iter().map(|op| registry.target(op)).collect::<Result<BTreeSet<_>, _>>()?;
            let skipped = registry.skipped().await?;
            let headers = registry.journal.readJournalTask(|reader| reader.preference_headers()).await.map_err(|e| e.to_string())?;
            let requested = registry.owners.keys().chain(replay.iter()).collect::<BTreeSet<_>>();
            for path in requested {
                if report.outcomes.contains_key(path) || skipped.contains_key(path) { continue; }
                let Some(owner) = registry.owners.get(path) else { continue; };
                let Some(declaration) = schema.owner(path)? else { continue; };
                let store = (declaration.open)(storage.clone(), path);
                // A current projection does not imply that the local compaction index was seeded.
                if independentHistory(&store, std::iter::once(&declaration)) && !path.starts_with("runtime/plugin_data/") {
                    if let Err(error) = owner.prepare.run().await {
                        report.outcomes.insert(path.clone(), Err(error.to_string()));
                        continue;
                    }
                }
                if !replay.contains(path) && !storage.exists(path).map_err(|e|e.to_string())? { continue; }
                if replay.contains(path) || headers.get(path).map(|h| h.0) != Some(i64::from(store.syncSchemaVersion().await.map_err(|e|e.to_string())?)) {
                    report.outcomes.insert(path.clone(), owner.apply.run(&[], &report.aliases).await.map_err(|e|e.to_string()));
                }
            }
        }
        Ok::<_,String>(report.outcomes.into_iter().map(|(path,result)| {
            let skipped = registry.is_retired(&path);
            PreferenceMergeOutcome {
                operations: incoming.iter().filter(|op| registry.target(op).as_ref() == Ok(&path)).cloned().collect(),
                paths: BTreeSet::from([path]), skipped, result,
            }
        }).collect::<Vec<_>>())
    }.await;
    result.unwrap_or_else(|error| vec![PreferenceMergeOutcome { paths: BTreeSet::new(),operations: incoming.to_vec(),skipped: false,result: Err(error) }])
}

/// Apply the Space retention boundary only to prepared owners with no outstanding work.
#[cfg(feature = "sqlite-journal")]
pub async fn seal_expired_transactions(storage: Arc<dyn RuntimeStorageHost>, schema: &PreferenceMergeSchema,
    cutoff: i64, pending: &BTreeSet<String>) -> Result<usize, String> {
    let registry = sourceRegistry(storage.clone())?;
    let candidates = registry.journal.readJournalTask(move |reader| reader.expired_preference_paths(cutoff)).await.map_err(|e| e.to_string())?;
    let mut sealed = 0;
    let mut seen = BTreeSet::new();
    for source in candidates {
        let path = crate::Transaction::Migrations::resolve_path(&registry.routes, &source)?;
        if pending.contains(&path) || registry.is_retired(&path) || !seen.insert(path.clone()) { continue; }
        let Some(owner) = schema.owner(&path)? else { continue; };
        let store = (owner.open)(storage.clone(), &path);
        if crate::Transaction::preference::seal_expired(&store, cutoff).await.map_err(|e| format!("{path}: {e}"))? {
            sealed += 1;
        }
    }
    Ok(sealed)
}

/// Shares a lazily initialized value and its error across one registry's callbacks.
struct Deferred<T, F> {
    value: OnceCell<T>,
    initialize: F,
}

impl<T, F: AsyncFn() -> T> Deferred<T, F> {
    /// Defers storage access until a callback needs the value.
    fn new(initialize: F) -> Self {
        Self { value: OnceCell::new(), initialize }
    }

    /// Waits for initialization, sharing its result with other callbacks.
    async fn get(&self) -> &T {
        self.value.get_or_init(|| (self.initialize)()).await
    }
}

/// The owner registry is shared by ordinary synchronization and final comparison/correction.
pub async fn registry<'a, 'op, F>(storage: Arc<dyn RuntimeStorageHost>, schema: &'a PreferenceMergeSchema,
    operations: impl IntoIterator<Item=&'op SyncOperation>, retain: F) -> Result<crate::Transaction::kernel::Registry<'a>,String>
where F: Fn(&str,&str)->bool + Copy + 'a {
    registryForPath(storage, schema, operations, retain, None).await
}

/// Opens the same participants while limiting a single-owner request to its target path.
pub async fn registryForPath<'a, 'op, F>(storage: Arc<dyn RuntimeStorageHost>, schema: &'a PreferenceMergeSchema,
    operations: impl IntoIterator<Item=&'op SyncOperation>, retain: F, target: Option<&str>) -> Result<crate::Transaction::kernel::Registry<'a>,String>
where F: Fn(&str,&str)->bool + Copy + 'a {
    use crate::Transaction::kernel::{ApplyError, Participant, Project};
    validateSchema(schema)?;
    let mut registry = sourceRegistry(storage.clone())?;
    let mut paths = schema.stores.iter().map(|owner|owner.path.clone()).collect::<BTreeSet<_>>();
    paths.extend(registry.journal.preferenceDatasets().await.map_err(|e|e.to_string())?.into_keys());
    for path in registry.journal.preferenceOwnerPaths().await.map_err(|e|e.to_string())? {
        paths.insert(crate::Transaction::Migrations::resolve_path(&registry.routes,&path)?);
    }
    let pluginPath = |path: &str| path.starts_with("runtime/plugin_data/");
    let mut incomingMetadata = BTreeMap::<String, Vec<SyncOperation>>::new();
    for operation in operations {
        let Ok(path) = PreferencesSyncedEntry::operationPath(operation) else { continue; };
        let path = crate::Transaction::Migrations::resolve_path(&registry.routes, &path)?;
        if pluginPath(&path) && target.is_none_or(|target| path == target)
            && (isMergeMetadata(operation) || operation.operation == "initialize") {
            incomingMetadata.entry(path.clone()).or_default().push(operation.clone());
        }
        paths.insert(path);
    }
    let journal = registry.journal.clone();
    let routes = registry.routes.clone();
    let log = registry.journal.clone();
    let headers = Rc::new(Deferred::new(async move || log.readJournalTask(|reader| reader.preference_headers()).await.map_err(|e|e.to_string())));
    let history = Rc::new(Deferred::new(async move || {
        let mut grouped = BTreeMap::<String, Vec<SyncOperation>>::new();
        for operation in journal.preferenceMergeHistory().await.map_err(|error| error.to_string())? {
            let Ok(path) = PreferencesSyncedEntry::operationPath(&operation) else { continue; };
            let Ok(path) = crate::Transaction::Migrations::resolve_path(&routes, &path) else { continue; };
            if pluginPath(&path) { grouped.entry(path).or_default().push(operation); }
        }
        Ok::<_, String>(grouped)
    }));
    for path in paths {
        if target.is_some_and(|target| path != target) || registry.is_retired(&path) { continue; }
        let Some(owner) = schema.owner(&path)? else {
            registry.journal.ignoreFileOperations("preferences", &path).await.map_err(|e|e.to_string())?;
            continue;
        };
        let store = (owner.open)(storage.clone(), &path);
        let coverage = store.clone();
        let plugin = pluginPath(&path);
        let catalog = owner.merge.catalog.is_some();
        let projects = catalog || !owner.merge.references.is_empty();
        let incoming = incomingMetadata.remove(&path).unwrap_or_default();
        let projectsFromIncoming = incoming.iter().any(isMergeMetadata);
        let journal = registry.journal.clone();
        let ownerHistory = history.clone();
        let prepared = Rc::new(Deferred::new(async move || {
            let mut store = store.clone();
            let ready = async {
                if plugin {
                    let history = ownerHistory.get().await.as_ref().map_err(|e| ApplyError::Retry(e.clone()))?;
                    let incoming = crate::PluginPreferenceSchema::contract(history.get(&owner.path).into_iter().flatten().chain(&incoming))?;
                    let local = crate::PluginPreferenceSchema::read(&store).await?;
                    let contract = match (local, incoming) {
                        (Some(a), Some(b)) => Some(crate::PluginPreferenceSchema::combine(&a, &b)?),
                        (local, incoming) => local.or(incoming),
                    };
                    if let Some(contract) = contract { store = crate::PluginPreferenceSchema::configure(store.clone(), contract)?; }
                }
                let version = store.syncSchemaVersion().await?;
                let safe = independentHistory(&store, std::iter::once(&owner));
                let ownerPath = owner.path.clone();
                let changed = journal.writeJournal(move |j| j.set_compaction(&ownerPath, version, safe)).await
                    .map_err(|e| ApplyError::Retry(e.to_string()))?;
                if changed && safe && (store.storageHost.exists(&owner.path).map_err(|e| ApplyError::Retry(e.to_string()))?
                    || crate::Transaction::preference::has_history(&store).await.map_err(|e| ApplyError::Retry(e.to_string()))?) {
                    // Upgrade/reindex existing data without creating a missing owner before file repair.
                    applyDeclaredOperations(&store, schema, &[], &BTreeMap::new(), retain, true, BTreeMap::new()).await?;
                }
                Ok::<_, ApplyError>(version)
            }.await;
            (store, ready)
        }));
        let (preparation, validation, application, projection, snapshot, manifest, repair) =
            (prepared.clone(), prepared.clone(), prepared.clone(), prepared.clone(), prepared.clone(), prepared.clone(), prepared);
        let projectionPath = path.clone();
        let ownerHeaders = headers.clone();
        // Validation and application of a prefix share one decoded checkpoint per identity.
        let validated = Rc::new(std::cell::RefCell::new(BTreeMap::new()));
        let checkpoints = validated.clone();
        registry.register(Participant { validate: Some(Box::new(move |operation| {
                let version = validation.value.get().expect("Owner is prepared before validation").1.clone()?;
                if let Some(initialization) = crate::Transaction::compaction::Initialization::decode(operation).map_err(ApplyError::Capability)? {
                    if initialization.data.owner.backend != crate::Transaction::Backend::DataStore {
                        return Err(ApplyError::Capability("Preference initialization requires DataStore data".into()));
                    }
                    if initialization.data.owner.format > version { return Err(ApplyError::Retry("Future preference initialization format".into())); }
                    validated.borrow_mut().insert(operation.opId.clone(), initialization);
                    return Ok(());
                }
                let entry = PreferencesSyncedEntry::fromOperation(operation).map_err(ApplyError::from)?;
                // Encryption describes the source's storage format; the local owner chooses how to write.
                entry.requireSchemaVersion(version).map_err(ApplyError::from)?;
                if catalog { declaredAliases(schema, std::slice::from_ref(&entry)).map(|_| ()).map_err(ApplyError::Capability) }
                else { Ok(()) }
            })), path,
            prepare: Box::new(async move || preparation.get().await.1.clone().map(drop)),
            apply: Box::new(async move |operations: &[SyncOperation], aliases: &BTreeMap<String, String>| {
                let (store, ready) = application.get().await;
                ready.clone()?;
                let checkpoints = checkpoints.take();
                applyDeclaredOperations(store, schema, operations, aliases, retain, false, checkpoints).await.map_err(Into::into)
            }),
            project: (projects || plugin).then(|| {
                let history = history.clone();
                Box::new(async move |aliases: &BTreeMap<String, String>| {
                    if !projects && !projectsFromIncoming && !history.get().await.as_ref().map_err(Clone::clone)?.contains_key(&projectionPath) {
                        return Ok(());
                    }
                    let (store, ready) = projection.get().await;
                    ready.as_ref().map_err(|e| e.to_string())?;
                    applyDeclaredOperations(store, schema, &[], aliases, retain, false, BTreeMap::new()).await.map(drop).map_err(|e| e.to_string())
                }) as Box<dyn Project + 'a>
            }),
            snapshot: Some(Box::new(async move || snapshot.get().await.0.syncSnapshot().await.map_err(|e|e.to_string()))),
            manifest: Some(Box::new(async move || {
                let (store, ready) = manifest.get().await;
                let version = ready.as_ref().map_err(|e|e.to_string())?;
                let headers = ownerHeaders.get().await.as_ref().map_err(Clone::clone)?;
                let path = &store.storagePath;
                // A file can be replaced outside the owner, including with the same timestamp.
                let Some(&header) = headers.get(path).filter(|h| h.0 == i64::from(*version)) else {
                    return store.syncSnapshot().await.map_err(|e|e.to_string())?.manifest();
                };
                let host = store.storageHost.clone();
                let file = path.clone();
                let bytes = crate::RuntimeStorageHost::storageOperation(store.storageHost.as_ref(), "preferences.fingerprint", move || {
                    use sha2::{Digest, Sha256};
                    Ok::<Option<[u8; 32]>, operit_host_api::HostError>(if host.exists(&file)? {
                        Some(Sha256::digest(host.readBytes(&file)?).into())
                    } else { None })
                }).await.map_err(|e|e.to_string())?.map_err(|e|e.to_string())?;
                let cache = &store.syncOperationStore.as_ref().ok_or("Missing preference journal")?.sharedState.preferenceManifests;
                if let Some((_, _, saved)) = cache.load().get(path).filter(|entry| entry.0 == header && entry.1 == bytes) {
                    return Ok(saved.clone());
                }
                let snapshot = store.syncSnapshot().await.map_err(|e|e.to_string())?;
                let value = snapshot.manifest()?;
                if !value.damaged && snapshot.generation == header.1 as u64 {
                    cache.rcu(|old| {
                        let mut next = (**old).clone();
                        next.insert(path.clone(), (header, bytes, value.clone()));
                        next
                    });
                }
                Ok(value)
            })),
            definition: None,
            coverage: Box::new(async move || crate::Transaction::preference::coverage(&coverage).await.map_err(|e|e.to_string())),
            content_summary: crate::Transaction::Snapshot::content_summary,
            repair: Some(Box::new(async move |expected: &str, source: &crate::Transaction::Snapshot, file: Option<&str>, _: Option<&Value>| {
                crate::Transaction::preference::repair_file(&repair.get().await.0, expected, source, file).await.map_err(|e|e.to_string())
            })),
        })?;
    }
    Ok(registry)
}

/// Creates journal routing for receipt/export without opening business owners.
pub fn sourceRegistry<'a>(storage: Arc<dyn RuntimeStorageHost>) -> Result<crate::Transaction::kernel::Registry<'a>, String> {
    Ok(crate::Transaction::kernel::Registry {
        journal: crate::SyncOperationStore::SyncOperationStore::new(storage.clone(),operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH),
        domains: BTreeSet::from(["preferences".into()]), owners: BTreeMap::new(), sources: vec![],
        routes: crate::PreferenceLayout::routes(storage.clone())?,
        retired: crate::PreferenceLayout::retirements(storage)?,
        locate: Box::new(|op| PreferencesSyncedEntry::operationPath(op).map_err(|e|e.to_string())),
    })
}

/// Applies all requested datasets while preserving a separate durable commit for each owner.
pub async fn applyOperations<F>(
    storage: Arc<dyn RuntimeStorageHost>,
    schema: &PreferenceMergeSchema,
    history: &[SyncOperation],
    incoming: &[SyncOperation],
    retain: F,
) -> Result<BTreeMap<String, String>, String>
where
    F: Fn(&str, &str) -> bool + Copy,
{
    let mut references = BTreeMap::new();
    let mut errors = Vec::new();
    for outcome in applyIndependentOperations(storage, schema, history, incoming, retain).await {
        match outcome.result {
            Ok(map) => references.extend(map),
            Err(error) => errors.push(format!(
                "{}: {error}",
                outcome.paths.into_iter().collect::<Vec<_>>().join(",")
            )),
        }
    }
    if errors.is_empty() {
        Ok(references)
    } else {
        Err(errors.join("; "))
    }
}

/// Resolves only explicitly recorded alias decisions, never inferring identity from content.
fn declaredAliases(
    schema: &PreferenceMergeSchema,
    entries: &[PreferencesSyncedEntry],
) -> Result<BTreeMap<String, String>, String> {
    let mut aliases = BTreeMap::new();
    for entry in entries {
        let Some((source, target)) = entry.identityAlias() else {
            continue;
        };
        let (store, catalog) = schema
            .catalogs()
            .find(|(store, _)| store.path == entry.storagePath())
            .ok_or("Identity alias requires a declared catalog")?;
        let source = catalogIdentity(source, catalog)?;
        let target = catalogIdentity(target, catalog)?;
        let canonical = resolveIdentity(&store.path, target, &aliases)?;
        if source != canonical {
            aliases.insert(referenceKey(&store.path, source), canonical);
        }
    }
    for key in aliases.keys() {
        let (path, id) = key
            .split_once('\u{001f}')
            .ok_or("Invalid alias namespace")?;
        resolveIdentity(path, id, &aliases)?;
    }
    Ok(aliases)
}

/// Replays one dataset and commits its business state, original identities and archive intent together.
pub(crate) async fn applyDeclaredOperations<F>(
    store: &PreferencesDataStore, schema: &PreferenceMergeSchema,
    incoming: &[SyncOperation], externalAliases: &BTreeMap<String,String>, retain: F, reindex: bool,
    checkpoints: BTreeMap<String, crate::Transaction::compaction::Initialization>,
) -> Result<BTreeMap<String,String>,PreferencesDataStoreError>
where F: Fn(&str,&str)->bool {
    let path = store.path().to_str().ok_or_else(||PreferencesDataStoreError::Message("Invalid preference path".into()))?;
    let ownsAlias = |key: &String| key.split_once('\u{1f}').is_some_and(|(owner, _)| owner == path);
    let mut externalAliases = externalAliases.clone();
    externalAliases.retain(|key, _| !ownsAlias(key));
    // Covered opaque history has no compaction work. Reuse committed state when
    // identity decisions leave its declared records and references unchanged,
    // without requiring old migration context to replay already applied originals.
    if incoming.is_empty() && !reindex
        && store.schema.as_ref().is_some_and(|schema| !schema.migrate.independent)
    {
        let declared = schema.stores.iter().find(|owner| owner.path == path);
        if let Some(declared) = declared {
            if let Some(mut aliases) = crate::Transaction::preference::covered_aliases(store, |values|
                aliasesAbsorbed(declared, values, &externalAliases)).await? {
                aliases.retain(|key, _| ownsAlias(key));
                return Ok(aliases);
            }
        }
    }
    let mut owners = schema.stores.iter().filter(|owner| owner.path == path);
    let mode = if independentHistory(store, owners.clone()) { ReplayMode::Compact }
        else if owners.any(|owner| owner.merge.catalog.is_some()) { ReplayMode::Catalog }
        else { ReplayMode::Direct };
    let rule = declaredRule(store, schema, externalAliases, retain).await?;
    Box::pin(crate::Transaction::preference::apply(store, incoming, reindex, mode, checkpoints, rule)).await
}

/// Compile the same business rule for ordinary delivery, schema reindexing and reference projection.
async fn declaredRule<'a, F>(store: &'a PreferencesDataStore, schema: &'a PreferenceMergeSchema,
    externalAliases: BTreeMap<String, String>, retain: F) -> Result<impl AsyncFn(
        &mut Preferences, &mut ReplayBatch, Option<&mut BTreeSet<String>>,
    ) -> Result<(BTreeMap<String, String>, BTreeSet<String>), PreferencesDataStoreError> + 'a, PreferencesDataStoreError>
where F: Fn(&str, &str) -> bool + 'a {
    let path = store.path().to_str().ok_or_else(||PreferencesDataStoreError::Message("Invalid preference path".into()))?;
    let encrypted = schema.owner(path).map_err(PreferencesDataStoreError::Message)?.ok_or_else(||PreferencesDataStoreError::Message("Preference owner is not registered".into()))?.encrypted;
    let version = store.syncSchemaVersion().await?;
    Ok(async move |preferences: &mut Preferences, batch: &mut ReplayBatch, replaced: Option<&mut BTreeSet<String>>| {
        let mut entries = std::mem::take(&mut batch.entries);
        let ownsAlias = |key: &String| key.split_once('\u{1f}').is_some_and(|(owner, _)| owner == path);
        let mut owner = PreferenceMergeSchema { stores: schema.stores.iter().filter(|store| store.path == path).cloned().collect() };
        if let Some(value) = preferences.get(&stringPreferencesKey(PLUGIN_MERGE_DECLARATION_KEY)) {
            owner.declarePlugin(path, serde_json::from_value(value.clone())?).map_err(PreferencesDataStoreError::Message)?;
        }
        for entry in &mut entries {
            entry.routeTo(path);
            if !entry.keys().contains(&PLUGIN_MERGE_DECLARATION_KEY) { continue; }
            if entry.encrypted() { return Err(PreferencesDataStoreError::Message("Plugin preference declarations require an unencrypted plugin store".into())); }
            let mut extracted = false;
            entry.clone().rewriteRootEntries(|key, value| {
                if key == PLUGIN_MERGE_DECLARATION_KEY {
                    let value = value.ok_or_else(||PreferencesDataStoreError::Message("Preference merge declarations cannot be removed".into()))?;
                    owner.declarePlugin(path, serde_json::from_value(value.clone())?).map_err(PreferencesDataStoreError::Message)?;
                    extracted = true;
                }
                Ok(())
            })?;
            if !extracted && entry.identityAlias().is_none() { return Err(PreferencesDataStoreError::Message("Preference merge declarations must be complete immutable records".into())); }
        }
        validateSchema(&owner).map_err(PreferencesDataStoreError::Message)?;
        let contract = preferences.get(&stringPreferencesKey(crate::PluginPreferenceSchema::KEY)).cloned();
        for entry in &mut entries {
            entry.rewriteRootEntries(|key, value| {
                let canonical = if key == PLUGIN_MERGE_DECLARATION_KEY {
                    owner.stores.iter().find(|owner| owner.path == path).map(|owner| serde_json::to_value(&owner.merge)).transpose()?
                } else if key == crate::PluginPreferenceSchema::KEY {
                    contract.clone()
                } else { None };
                if let Some(canonical) = canonical {
                    *value.ok_or_else(||PreferencesDataStoreError::Message("Preference contracts cannot be deleted".into()))? = canonical;
                }
                Ok(())
            })?;
        }
        crate::Transaction::preference::migrate_entries(store, version, preferences, &mut entries).await?;
        let schema = &owner;
        if entries.iter().any(|entry| entry.storagePath() != path)
            || schema.stores.iter().any(|store| store.path != path || store.encrypted != encrypted) {
            return Err(PreferencesDataStoreError::Message("Conflicting preference dataset or encryption policy".into()));
        }
        let mut aliases = preferences.mergeAliases().clone();
        aliases.extend(externalAliases.clone());
        aliases.extend(declaredAliases(schema, &entries).map_err(PreferencesDataStoreError::Message)?);
        entries.retain(|entry| entry.identityAlias().is_none());
        for entry in &mut entries {
            if let Some((store, catalog)) = schema.catalogs().next() {
                entry.rewriteRootEntries(|key, value| {
                    if !keyMatches(key, catalog) { return Ok(()); }
                    let id = catalogIdentity(key, catalog).map_err(PreferencesDataStoreError::Message)?;
                    let canonical = resolveIdentity(&store.path, id, &aliases).map_err(PreferencesDataStoreError::Message)?;
                    if let Some(value) = value {
                        if value.get(&catalog.identity_field).and_then(Value::as_str) != Some(id) {
                            return Err(PreferencesDataStoreError::Message(format!(
                                "Entity identity differs from its key: path={} key={key} identityField={} expectedId={id}", store.path, catalog.identity_field)));
                        }
                        value[&catalog.identity_field] = Value::String(canonical.clone());
                    }
                    *key = format!("{}{}{}", catalog.key_prefix, canonical, catalog.key_suffix);
                    Ok(())
                })?;
            }
        }
        let compact = independentHistory(store, &schema.stores);
        PreferencesSyncedEntry::replay(entries, preferences, compact.then_some(&mut batch.effects), store, replaced).await?;
        let mut retired = batch.effects.superseded().map_err(PreferencesDataStoreError::Message)?;
        if compact && !batch.complete {
            let journal = store.syncOperationStore.as_ref().expect("synchronized preference owner");
            let mut archived = journal.foldArchivedPreferenceOriginals(path, false, Default::default(),
                |history: &mut crate::Transaction::compaction::Footprints, op| {
                    use crate::SyncOperationStore::SyncOperationStoreError as Error;
                    let tx = PreferencesSyncedEntry::fromOperation(&op).and_then(|entry| entry.transaction())
                        .map_err(|error| Error::Message(error.to_string()))?;
                    history.preference(&tx).map_err(Error::Message)
                }).await?;
            archived.extend(std::mem::take(&mut batch.effects));
            retired.extend(archived.superseded().map_err(PreferencesDataStoreError::Message)?);
        }
        // Contract resolution is independent of business LWW order, including
        // schema-only checkpoints whose originals are already covered.
        if let Some(contract) = contract {
            preferences.set(&stringPreferencesKey(crate::PluginPreferenceSchema::KEY), contract);
        }
        // Content identity is declared by the owner catalog; ignored fields are not business identity.
        for (store, catalog) in schema.catalogs() {
            let mut contents = BTreeMap::<String, String>::new();
            let mut records = currentRecords(preferences, catalog).map_err(PreferencesDataStoreError::Message)?;
            records.sort_by(|left, right| left.id.cmp(&right.id));
            for record in records {
                let mut content = record.value;
                let object = content.as_object_mut().expect("validated catalog object");
                object.remove(&catalog.identity_field);
                for field in &catalog.ignored_fields { object.remove(field); }
                let fingerprint = serde_json::to_string(&content)?;
                if let Some(canonical) = contents.get(&fingerprint) {
                    aliases.insert(referenceKey(&store.path, &record.id), canonical.clone());
                } else {
                    contents.insert(fingerprint, record.id);
                }
            }
        }
        preferences.setMergeAliases(aliases.clone());
        for (store, catalog) in schema.catalogs() {
            let namespace = format!("{}\u{001f}", store.path);
            for source in aliases.keys().filter_map(|key| key.strip_prefix(&namespace)) {
                preferences.remove(&stringPreferencesKey(&format!(
                    "{}{}{}", catalog.key_prefix, source, catalog.key_suffix
                )));
            }
        }
        let retiredKeys = preferences.iterEntries().filter_map(|(key, _)| {
            (!retain(path, key) || schema.catalogs().any(|(_, catalog)| catalog.retired_keys.iter().any(|retired| retired == key)))
                .then(|| key.to_owned())
        }).collect::<Vec<_>>();
        for key in retiredKeys { preferences.remove(&stringPreferencesKey(&key)); }
        rewriteReferences(preferences, schema, &aliases)?;
        for (_, catalog) in schema.catalogs() {
            let records = currentRecords(preferences, catalog).map_err(PreferencesDataStoreError::Message)?;
            nameRecords(preferences, records, catalog).map_err(PreferencesDataStoreError::Message)?;
        }
        for store in &schema.stores {
            let Some(projection) = &store.merge.projection else { continue; };
            let catalog = store.merge.catalog.as_ref().expect("validated projection catalog");
            match preferences.get(&stringPreferencesKey(&projection.selection_key)).cloned() {
                None | Some(Value::Null) => continue,
                Some(Value::String(id)) => {
                    let key = format!("{}{}{}", catalog.key_prefix, id, catalog.key_suffix);
                    let source = preferences.get(&stringPreferencesKey(&key))
                        .and_then(|record| record.get(&projection.source_field)).and_then(Value::as_object).cloned()
                        .ok_or_else(|| PreferencesDataStoreError::Message("Selected entity projection source is missing".into()))?;
                    for (field, key) in &projection.fields {
                        match source.get(field) {
                            None | Some(Value::Null) => { preferences.remove(&stringPreferencesKey(key)); }
                            Some(value) if value.is_boolean() || value.is_number() || value.is_string() => {
                                preferences.set(&stringPreferencesKey(key), value.clone());
                            }
                            _ => return Err(PreferencesDataStoreError::Message("Projection requires scalar fields".into())),
                        }
                    }
                    for key in &projection.retired_keys { preferences.remove(&stringPreferencesKey(key)); }
                }
                _ => return Err(PreferencesDataStoreError::Message("Projection selection must be an identity or null".into())),
            }
        }
        // Foreign decisions remain durable reference inputs, never this owner's published identities.
        aliases.retain(|key, _| ownsAlias(key));
        Ok((aliases, retired))
    })
}

/// Checks external identity decisions through the same reference selectors as replay.
fn aliasesAbsorbed(
    store: &PreferenceMergeStore,
    preferences: &Preferences,
    aliases: &BTreeMap<String, String>,
) -> Result<bool, PreferencesDataStoreError> {
    if aliases.is_empty() { return Ok(true); }
    for reference in &store.merge.references {
        if !aliases.keys().any(|key| key.split_once('\u{1f}').is_some_and(|(path, _)| path == reference.target)) {
            continue;
        }
        for (_, value) in preferences.iterEntries().filter(|(key, _)|
            *key != crate::PreferencesDataStore::PREFERENCES_SCHEMA_VERSION_KEY_NAME && reference.key.matches(key)) {
            let mut rewritten = value.clone();
            rewriteReferenceValue(&mut rewritten, &reference.path, &reference.target, aliases)
                .map_err(PreferencesDataStoreError::Message)?;
            if rewritten != *value { return Ok(false); }
        }
    }
    Ok(true)
}

/// Rewrites declared references using the executor's canonical identity map.
fn rewriteReferences(
    preferences: &mut Preferences,
    schema: &PreferenceMergeSchema,
    referenceMap: &BTreeMap<String, String>,
) -> Result<(), PreferencesDataStoreError> {
    for store in &schema.stores {
        for reference in &store.merge.references {
            let keys = preferences.iterEntries().filter(|(key, _)| reference.key.matches(key))
                .map(|(key, _)| stringPreferencesKey(key)).collect::<Vec<_>>();
            for key in keys {
                let mut value = preferences.get(&key).cloned().expect("selected preference exists");
                rewriteReferenceValue(&mut value, &reference.path, &reference.target, referenceMap)
                    .map_err(PreferencesDataStoreError::Message)?;
                preferences.set(&key, value);
            }
        }
    }
    Ok(())
}

/// Reads all currently materialized records belonging to one declared configuration catalog.
fn currentRecords(
    preferences: &Preferences,
    descriptor: &StoragePreferencesMergeCatalog,
) -> Result<Vec<ConfigRecord>, String> {
    preferences
        .iterEntries()
        .filter_map(|(key, value)| {
            if !keyMatches(key, descriptor) {
                return None;
            }
            Some((key.to_string(), value.clone()))
        })
        .map(|(key, value)| {
            let id = value
                .get(&descriptor.identity_field)
                .and_then(Value::as_str)
                .ok_or_else(|| format!("configuration {key} has no string id"))?;
            let expectedId = key
                .strip_prefix(descriptor.key_prefix.as_str())
                .and_then(|id| id.strip_suffix(descriptor.key_suffix.as_str()))
                .ok_or_else(|| {
                    format!("configuration key is outside its declared catalog: {key}")
                })?;
            if id != expectedId {
                return Err(format!("configuration identity does not match key: {key}"));
            }
            Ok(ConfigRecord {
                id: id.to_string(),
                key,
                value,
            })
        })
        .collect()
}

/// Projects only changed display names while preserving every stable entity identity.
fn nameRecords(
    preferences: &mut Preferences,
    records: Vec<ConfigRecord>,
    descriptor: &StoragePreferencesMergeCatalog,
) -> Result<(), String> {
    let names = records
        .iter()
        .map(|record| {
            let name = record
                .value
                .get(&descriptor.name_field)
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    format!("Configuration {} has no declared string name", record.id)
                })?;
            Ok((record.id.clone(), name.to_owned()))
        })
        .collect::<Result<BTreeMap<_, _>, String>>()?;
    let unique = uniqueNames(&names);
    for mut record in records {
        let name = &unique[&record.id];
        if name != &names[&record.id] {
            record.value[&descriptor.name_field] = Value::String(name.clone());
            preferences.set(&stringPreferencesKey(&record.key), record.value);
        }
    }
    Ok(())
}

/// Extracts an identity only from a validated catalog root key.
fn catalogIdentity<'a>(key: &'a str, catalog: &StoragePreferencesMergeCatalog) -> Result<&'a str, String> {
    if !keyMatches(key, catalog) {
        return Err("Identity alias does not target a declared entity".into());
    }
    key.strip_prefix(catalog.key_prefix.as_str())
        .and_then(|id| id.strip_suffix(catalog.key_suffix.as_str()))
        .ok_or_else(|| "Invalid catalog identity key".into())
}

/// Matches only the declared entity key pattern, excluding retired membership keys.
fn keyMatches(key: &str, descriptor: &StoragePreferencesMergeCatalog) -> bool {
    if descriptor.retired_keys.iter().any(|retired| retired == key) {
        return false;
    }
    key.strip_prefix(descriptor.key_prefix.as_str())
        .and_then(|rest| rest.strip_suffix(descriptor.key_suffix.as_str()))
        .is_some_and(|identity| !identity.is_empty())
}

/// Follows a bounded explicit selector instead of guessing business fields in arbitrary JSON.
fn rewriteReferenceValue(
    value: &mut Value,
    path: &[StoragePreferencesMergePathSegment],
    target: &str,
    referenceMap: &BTreeMap<String, String>,
) -> Result<(), String> {
    let Some((segment, remaining)) = path.split_first() else {
        match value {
            Value::Null => {}
            Value::String(id) => {
                if let Some(canonicalId) = referenceMap.get(&referenceKey(target, id)) {
                    *id = canonicalId.clone();
                }
            }
            _ => return Err("Declared preference reference must be a string or null".to_string()),
        }
        return Ok(());
    };
    match segment {
        StoragePreferencesMergePathSegment::Field { name: field } => {
            let object = value.as_object_mut().ok_or("Declared preference reference selector requires an object")?;
            let child = object.get_mut(field).ok_or_else(|| {
                format!("Declared preference reference field is missing: {field}")
            })?;
            rewriteReferenceValue(child, remaining, target, referenceMap)?;
        }
        StoragePreferencesMergePathSegment::ObjectValues => {
            let object = value.as_object_mut().ok_or("Declared preference reference selector requires an object")?;
            for child in object.values_mut() {
                rewriteReferenceValue(child, remaining, target, referenceMap)?;
            }
        }
        StoragePreferencesMergePathSegment::ArrayValues => {
            let array = value.as_array_mut().ok_or("Declared preference reference selector requires an array")?;
            for child in array { rewriteReferenceValue(child, remaining, target, referenceMap)?; }
        }
        StoragePreferencesMergePathSegment::Variant { name } => {
            if value.is_null() { return Ok(()); }
            let object = value.as_object_mut().ok_or("Declared preference variant selector requires an object")?;
            if object.len() != 1 { return Err("Declared preference variant requires one discriminant".into()); }
            if let Some(child) = object.get_mut(name) {
                rewriteReferenceValue(child, remaining, target, referenceMap)?;
            }
        }
        StoragePreferencesMergePathSegment::Identity { prefix, suffix } => {
            if !remaining.is_empty() { return Err("Preference identity selector must be terminal".into()); }
            if value.is_null() { return Ok(()); }
            let text = value.as_str().ok_or("Declared preference identity requires a string")?;
            if let Some(id) = text.strip_prefix(prefix.as_str()).and_then(|text| text.strip_suffix(suffix.as_str())) {
                if let Some(mapped) = referenceMap.get(&referenceKey(target, id)) {
                    *value = Value::String(format!("{prefix}{mapped}{suffix}"));
                }
            }
        }
    }
    Ok(())
}

/// Resolves historical aliases transitively and rejects malformed cycles.
fn resolveIdentity(
    path: &str,
    id: &str,
    aliases: &BTreeMap<String, String>,
) -> Result<String, String> {
    let mut current = id.to_owned();
    let mut seen = BTreeSet::new();
    while let Some(next) = aliases.get(&referenceKey(path, &current)) {
        if !seen.insert(current.clone()) {
            return Err("Cyclic preference identity mapping".into());
        }
        current = next.clone();
    }
    Ok(current)
}

/// Builds a namespace-scoped key for one canonical identity mapping.
fn referenceKey(path: &str, id: &str) -> String {
    format!("{path}\u{001f}{id}")
}
