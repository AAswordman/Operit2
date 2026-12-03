use super::OperitApplication::{OperitApplication, synchronizationDataset};
use crate::data::preferences::ModelConfigManager::ModelConfigManager;
use crate::data::preferences::PreferenceSpaceMerge;
use operit_store::sync::SqlChatSyncStore::{SqlChatSyncStore, CHAT_SYNC_DOMAIN};
use operit_store::CoreNodeBindingStore::BINDING_SYNC_DOMAIN;
use operit_store::NetworkControlStore::NETWORK_CONTROL_SYNC_DOMAIN;
use operit_store::PluginStorage::PLUGIN_STORAGE_SYNC_DOMAIN;
use operit_store::SyncOperationStore::SyncOperation;
use std::collections::BTreeMap;
use operit_store::PreferenceMerge::{self, PreferenceMergeSchema};
use operit_store::Transaction::{Owner, Snapshot, kernel::{ApplyError, Registry, Participant, Source}};
use operit_store::RuntimeFileSyncStore::{FileCorrectionReference, FileCoverage};
use operit_store::PluginStorage;
use serde_json::{json, Value};

/// File contents and their durable replay boundary travel together.
#[derive(serde::Serialize, serde::Deserialize)]
struct CorrectionFile {
    snapshot: Snapshot,
    content: Option<String>,
    definition: Option<Value>,
}

impl OperitApplication {
    /// All synchronization entry points use this same owner/source inventory.
    pub(super) fn transactionRegistry<'a>(&'a self, schema: &'a PreferenceMergeSchema, operations: &[SyncOperation]) -> Result<Registry<'a>,String> {
        let storage = self.hostManager.runtimeStorageHost.clone().ok_or("Runtime storage is unavailable")?;
        self.runtimeSyncOperationStore()?.ignoreNonPortableFileOperations().map_err(|e|e.to_string())?;
        // Reuse the managed-file batch API so one incoming page scans the tree once.
        // Failed files fall back to the ordinary owner path and retain their own error.
        let mut file_groups = BTreeMap::<String, Vec<&SyncOperation>>::new();
        for operation in operations.iter().filter(|op| operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore::owns(op)) {
            file_groups.entry(operation.entityId.clone()).or_default().push(operation);
        }
        let file_batch = std::rc::Rc::new(std::cell::RefCell::new(Some(file_groups.into_values()
            .filter(|group| group.iter().all(|op| operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore::isCompleteState(op)))
            .filter_map(|group| group.into_iter().max_by_key(|op| operit_store::Transaction::Revision::fromOperation(op)).cloned())
            .collect::<Vec<_>>())));
        let skipped = self.runtimeSyncOperationStore()?.skippedOperations().map_err(|e|e.to_string())?;
        let operations = operations.iter().chain(&skipped).collect::<Vec<_>>();
        let mut registry = PreferenceMerge::registry(storage.clone(), schema, operations.iter().copied(), |_,_|true)?;
        registry.domains.extend([CHAT_SYNC_DOMAIN, PLUGIN_STORAGE_SYNC_DOMAIN, operit_store::RuntimeFileSyncStore::RUNTIME_FILE_SYNC_DOMAIN, BINDING_SYNC_DOMAIN, NETWORK_CONTROL_SYNC_DOMAIN, operit_store::repository::UsageStatisticsStore::USAGE_SYNC_DOMAIN].map(str::to_owned));
        registry.locate = Box::new(|op| match op.domain.as_str() {
            "preferences" => operit_store::PreferencesDataStore::PreferencesSyncedEntry::operationPath(op).map_err(|e|e.to_string()),
            CHAT_SYNC_DOMAIN => Ok(operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH.into()),
            PLUGIN_STORAGE_SYNC_DOMAIN => PluginStorage::syncDatasetPath(op).map_err(|e|e.to_string()),
            _ => Ok(format!("{}:{}",op.domain,synchronizationDataset(op)?)),
        });
        let chat = self.runtimeChatSyncStore();
        let (prepare,apply,snapshot,coverage,repair,receipt,export,inventory) = (chat.clone(),chat.clone(),chat.clone(),chat.clone(),chat.clone(),chat.clone(),chat.clone(),chat);
        registry.register(Participant { validate: None,
            content_summary: SqlChatSyncStore::snapshotContentSummary,
            path: operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH.into(),
            prepare: Box::new(move || prepare.as_ref().map(|_|()).map_err(|e|ApplyError::Retry(e.clone()))),
            apply: Box::new(move |operations,_| {
                let store = apply.as_ref().map_err(|e|ApplyError::Retry(e.clone()))?;
                store.applyOperations(operations).map_err(|error| match error {
                    operit_store::sync::SqlChatSyncStore::SqlChatSyncStoreError::Store(error) => ApplyError::from(error),
                    operit_store::sync::SqlChatSyncStore::SqlChatSyncStoreError::Json(_) | operit_store::sync::SqlChatSyncStore::SqlChatSyncStoreError::Message(_) => ApplyError::Capability(error.to_string()),
                    _ => ApplyError::Retry(error.to_string()),
                })?;
                Ok(BTreeMap::new())
            }), project: None,
            snapshot: Some(Box::new(move || snapshot.as_ref().map_err(Clone::clone)?.syncSnapshot().map_err(|e|e.to_string()))),
            definition: None,
            coverage: Box::new(move || coverage.as_ref().map_err(Clone::clone)?.syncCoverage()),
            repair: Some(Box::new(move |expected,source,_,_| repair.as_ref().map_err(Clone::clone)?.repairSyncedSnapshot(expected,source).map_err(|e|e.to_string()))),
        })?;
        registry.sources.push(Source {
            receipt: Box::new(move || receipt.as_ref().map_err(Clone::clone)?.receipt().map(|r|(r,vec![])).map_err(|e|e.to_string())),
            export: Box::new(move |receipt,domains,limit,bytes| export.as_ref().map_err(Clone::clone)?.operationsSinceWithBudget(receipt,domains,limit,bytes).map(|ops|(ops,vec![])).map_err(|e|e.to_string())),
            inventory: Box::new(move |receipt,domains| inventory.as_ref().map_err(Clone::clone)?.operationIdsSince(receipt,domains).map(|ids|(ids,vec![])).map_err(|e|e.to_string())),
        });
        let plugin = self.pluginSqliteHost();
        let (receipt,export,inventory) = (plugin.clone(),plugin.clone(),plugin.clone());
        registry.sources.push(Source {
            receipt: Box::new(move || PluginStorage::receipt(receipt.clone()?).map_err(|e|e.to_string())),
            export: Box::new(move |receipt,domains,limit,bytes| PluginStorage::exportWithBudget(export.clone()?,receipt,domains,limit,bytes).map_err(|e|e.to_string())),
            inventory: Box::new(move |receipt,domains| {
                if !domains.is_empty() && !domains.iter().any(|domain|domain==PLUGIN_STORAGE_SYNC_DOMAIN) { return Ok((Default::default(),vec![])); }
                PluginStorage::operationIdsSince(inventory.clone()?,receipt).map_err(|e|e.to_string())
            }),
        });
        let installed = PluginStorage::syncDatasetPaths(plugin.clone()?).map_err(|e|e.to_string())?.into_iter().collect::<std::collections::BTreeSet<_>>();
        let mut paths = installed.clone();
        for operation in operations.iter().filter(|op|op.domain==PLUGIN_STORAGE_SYNC_DOMAIN) { paths.insert(PluginStorage::syncDatasetPath(operation).map_err(|e|e.to_string())?); }
        let node = registry.journal.localDeviceId().map_err(|e|e.to_string())?;
        for path in paths {
            let (apply,snapshot,coverage,repair,project,definition) = (plugin.clone(),plugin.clone(),plugin.clone(),plugin.clone(),plugin.clone(),plugin.clone());
            let (snapshot_path,coverage_path,project_path,definition_path,node_snapshot,node_repair,storage) = (path.clone(),path.clone(),path.clone(),path.clone(),node.clone(),node.clone(),storage.clone());
            registry.register(Participant { validate: None, path,
                content_summary: PluginStorage::snapshotContentSummary,
                prepare: Box::new(||Ok(())),
                apply: Box::new(move |operations,aliases| {
                    PluginStorage::applyOperations(apply.clone().map_err(ApplyError::Retry)?,storage.clone(),operations,aliases)?;
                    Ok(BTreeMap::new())
                }),
                project: Some(Box::new(move |aliases|PluginStorage::reconcilePreferenceReferences(project.clone()?,&project_path,aliases).map_err(|e|e.to_string()))),
                snapshot: if installed.contains(&snapshot_path) { Some(Box::new(move ||PluginStorage::syncSnapshot(snapshot.clone()?,&snapshot_path,&node_snapshot))) } else { None },
                definition: Some(Box::new(move ||PluginStorage::snapshotDefinition(definition.clone()?,&definition_path).map_err(|e|e.to_string()))),
                coverage: if installed.contains(&coverage_path) { Box::new(move || PluginStorage::syncCoverage(coverage.clone()?,&coverage_path)) } else { Box::new(||Ok(Default::default())) },
                repair: Some(Box::new(move |expected,source,_,definition|PluginStorage::repairSyncedSnapshot(repair.clone()?,expected,source,&node_repair,definition.ok_or("Missing database definition")?))),
            })?;
        }
        for operation in operations.iter().filter(|op|!matches!(op.domain.as_str(),"preferences"|CHAT_SYNC_DOMAIN|PLUGIN_STORAGE_SYNC_DOMAIN)) {
            if operation.domain == operit_store::RuntimeFileSyncStore::RUNTIME_FILE_SYNC_DOMAIN
                && (operit_util::RuntimeStorageLayout::runtimeStorageOwnership(&operation.entityId) != Ok(operit_util::RuntimeStorageLayout::RuntimeStorageOwnership::Space)
                    || !operit_util::FileUtils::FileUtils::isPortableFilePath(&operation.entityId)) {
                registry.journal.ignoreFileOperations(&operation.domain, &operation.entityId).map_err(|e|e.to_string())?;
                continue;
            }
            let path = registry.target(operation)?;
            if registry.owners.contains_key(&path) { continue; }
            let file_batch = file_batch.clone();
            registry.register(Participant { validate: None, path, prepare: Box::new(||Ok(())), project: None, snapshot: None, definition: None, coverage: Box::new(||Ok(Default::default())), content_summary: operit_store::Transaction::Snapshot::content_summary, repair: None,
                apply: Box::new(move |operations,_| (|| {
                    if operations.iter().all(|op| op.domain == NETWORK_CONTROL_SYNC_DOMAIN) {
                        self.runtimeNetworkControlStore()?.applySyncedOperations(operations)?;
                        return Ok(BTreeMap::new());
                    }
                    if operations.iter().any(operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore::owns) {
                        if let Some(batch) = file_batch.borrow_mut().take() {
                            let _ = self.runtimeWorkspaceFileSyncStore()?.materializeOperations(&batch.iter().collect::<Vec<_>>(), false);
                        }
                    }
                    // Every operation in a file owner replaces the whole file; materialize only the winner.
                    let winner = operations.iter().max_by_key(|op| operit_store::Transaction::Revision::fromOperation(op));
                    let complete = operations.iter().all(operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore::isCompleteState);
                    for operation in operations.iter().filter(|op| !complete || Some(*op) == winner) {
                        match operation.domain.as_str() {
                            BINDING_SYNC_DOMAIN => self.runtimeBindingStore()?.applySyncedOperation(operation)?,
                            _ => {
                                let journal = self.runtimeSyncOperationStore()?;
                                if journal.shouldApplyOperation(operation).map_err(|e|e.to_string())? {
                                    if operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore::owns(operation) {
                                        self.runtimeWorkspaceFileSyncStore()?.materializeOperation(operation,false)?;
                                    } else { self.applyNonPreferenceSyncOperation(operation)?; }
                                    journal.recordAppliedOperation(operation).map_err(|e|e.to_string())?;
                                }
                                journal.appendOperation(operation).map_err(|e|e.to_string())?;
                            }
                        }
                    }
                    Ok(BTreeMap::new())
                })().map_err(ApplyError::Retry)),
            })?;
        }
        Ok(registry)
    }

    pub(super) fn consistencyManifest(&self) -> Result<Value,String> {
        self.cleanLegacyProviderSync()?;
        let journal = self.runtimeSyncOperationStore()?;
        let pending = journal.pendingOperations().map_err(|e|e.to_string())?;
        let schema = PreferenceSpaceMerge::schema();
        let registry = self.transactionRegistry(&schema,&pending)?;
        let (manifests,pending,mut errors) = registry.manifests()?;
        // Captured after the snapshots: a new commit since the empty export invalidates this comparison.
        let (receipt, failures) = registry.receipt()?;
        errors.extend(failures);
        let mut skipped = BTreeMap::<String, std::collections::BTreeSet<String>>::new();
        for operation in journal.skippedOperations().map_err(|e|e.to_string())?.into_iter()
            .chain(journal.pendingOperations().map_err(|e|e.to_string())?) {
            if let Ok(path) = registry.target(&operation) { skipped.entry(path).or_default().insert(operation.opId); }
        }
        if errors.is_empty() {
            match self.pluginSqliteHost().and_then(|host|PluginStorage::blobDatasetPaths(host).map_err(|e|e.to_string())) {
                Ok(mut sql) => {
                    sql.push(operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH.into());
                    journal.collectBlobs(Some(&sql));
                },
                Err(error) => { operit_util::AppLogger::AppLogger::w("TransactionSync", &format!("sync_blobs.inventory: {error}")); },
            }
        }
        Ok(json!({"manifests":manifests,"pendingOwners":pending,"skipped":skipped,"errors":errors,"boundary":operit_store::Transaction::digest(&receipt)?}))
    }
    /// Captures one CAS-bound file or its coverage through the same owner path.
    pub(super) fn exportConsistencySnapshot(&self, owner: Owner, token: &str, coverage_only: bool) -> Result<Value,String> {
        if owner.path == operit_util::RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH {
            self.cleanLegacyProviderSync()?;
        }
        let pending = self.runtimeSyncOperationStore()?.pendingOperations().map_err(|e|e.to_string())?;
        let schema = PreferenceSpaceMerge::schema();
        let registry = self.transactionRegistry(&schema,&pending)?;
        let mut snapshot = registry.snapshot(&owner)?;
        if snapshot.token()? != token { return Err("Snapshot changed; synchronize again".into()); }
        snapshot.covered.extend(pending.iter().filter(|op|registry.target(op).as_ref()==Ok(&owner.path)).map(|op|op.opId.clone()));
        if coverage_only {
            return serde_json::to_value(self.runtimeFileSyncStore()?.storeJsonBlob(&FileCoverage { owner, covered: snapshot.covered })?).map_err(|e|e.to_string());
        }
        let content = if owner.backend == operit_store::Transaction::Backend::DataStore {
            let storage = self.hostManager.runtimeStorageHost.clone().ok_or("Runtime storage is unavailable")?;
            let declaration = schema.owner(&owner.path)?.ok_or("Unknown preference file")?;
            Some(operit_store::Transaction::preference::file_snapshot(&(declaration.open)(storage,&owner.path),token).map_err(|e|e.to_string())?)
        } else { None };
        let definition = registry.snapshot_definition(&owner)?;
        serde_json::to_value(self.runtimeFileSyncStore()?.storeJsonBlob(&CorrectionFile { snapshot, content, definition })?).map_err(|e|e.to_string())
    }
    pub(super) fn repairConsistencySnapshot(&self, owner: Owner, expected: &str, reference: FileCorrectionReference) -> Result<bool,String> {
        let journal = self.runtimeSyncOperationStore()?;
        let _application = journal.lockApplication().map_err(|e|e.to_string())?;
        let files = self.runtimeFileSyncStore()?;
        let mut source: CorrectionFile = if owner.backend==operit_store::Transaction::Backend::Sql {
            let (mut source,sql)=files.readStagedJson::<CorrectionFile>(&reference.source)?;
            source.snapshot.data.sql=Some(sql);
            source
        } else { files.readJsonBlob(&reference.source)? };
        if source.snapshot.data.owner != owner { return Err("Correction file owner differs".into()); }
        source.snapshot.covered.extend(reference.skipped);
        if let Some(reference) = reference.superseded {
            let superseded: FileCoverage = files.readJsonBlob(&reference)?;
            if superseded.owner != owner { return Err("Superseded file owner differs".into()); }
            source.snapshot.covered.extend(superseded.covered);
        }
        let pending = journal.pendingOperations().map_err(|e|e.to_string())?;
        let mut schema = PreferenceSpaceMerge::schema();
        let registry = self.transactionRegistry(&schema,&pending)?;
        let missing = registry.owners.get(&owner.path).is_none_or(|owner|owner.snapshot.is_none());
        if expected.is_empty() != missing { return Ok(false); }
        drop(registry);
        // A missing inventory entry is provisioned by the complete file, then committed as a baseline.
        if missing {
            match owner.backend {
                operit_store::Transaction::Backend::DataStore => {
                    let declaration = schema.owner(&owner.path)?.ok_or("Unknown shared preference file")?;
                    schema.stores.push(declaration);
                },
                operit_store::Transaction::Backend::Sql => {
                    let storage = self.hostManager.runtimeStorageHost.clone().ok_or("Runtime storage is unavailable")?;
                    PluginStorage::provisionSnapshotDatabase(self.pluginSqliteHost()?,storage,&owner.path,
                        source.definition.clone().ok_or("Missing database definition")?).map_err(|e|e.to_string())?;
                },
            }
        }
        let registry = self.transactionRegistry(&schema,&pending)?;
        let repaired = registry.repair_file(&owner,expected,&source.snapshot,source.content.as_deref(),source.definition.as_ref())?;
        if repaired && owner.path == operit_util::RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH {
            self.cleanLegacyProviderSync()?;
        }
        Ok(repaired)
    }

    fn cleanLegacyProviderSync(&self) -> Result<(), String> {
        let storage = self.hostManager.runtimeStorageHost.clone().ok_or("Runtime storage is unavailable")?;
        ModelConfigManager::withStorage(storage)
            .migrateLegacyToolPkgProfiles().map_err(|error| error.to_string())
    }
}
