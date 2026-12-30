use super::OperitApplication::{OperitApplication, synchronizationDataset};
use crate::data::preferences::PreferenceSpaceMerge;
use operit_store::sync::SqlChatSyncStore::{SqlChatSyncStore, CHAT_SYNC_DOMAIN};
use operit_store::CoreNodeBindingStore::BINDING_SYNC_DOMAIN;
use operit_store::NetworkControlStore::NETWORK_CONTROL_SYNC_DOMAIN;
use operit_store::PluginStorage::PLUGIN_STORAGE_SYNC_DOMAIN;
use operit_store::SyncOperationStore::SyncOperation;
use std::collections::BTreeMap;
use operit_store::PreferenceMerge::{self, PreferenceMergeSchema};
use operit_store::Transaction::{Owner, Snapshot, kernel::{ApplyError, CorrectionFile, Registry, Participant, Source}};
use operit_store::RuntimeFileSyncStore::{FileCorrectionReference, FileCoverage, RuntimeFileSyncReference, SnapshotSource};
use operit_store::PluginStorage;
use operit_store::repository::UsageStatisticsStore::{isUsageRequest, applySyncedUsageRequests};
use serde_json::{json, Value};

impl OperitApplication {
    /// Opens export sources after preference preparation, independently of owner materialization.
    pub(super) fn transactionSourceRegistry(&self) -> Result<Registry<'_>, String> {
        let storage = self.hostManager.runtimeStorageHost.clone().ok_or("Runtime storage is unavailable")?;
        let mut registry = PreferenceMerge::sourceRegistry(storage)?;
        self.registerTransactionSources(&mut registry);
        Ok(registry)
    }

    /// Shares receipt, page export and routing across read and application registries.
    fn registerTransactionSources<'a>(&'a self, registry: &mut Registry<'a>) {
        registry.domains.extend(operit_store::sync::SPACE_SYNC_DOMAINS.iter().copied().map(str::to_owned));
        registry.locate = Box::new(|op| match op.domain.as_str() {
            "preferences" => operit_store::PreferencesDataStore::PreferencesSyncedEntry::operationPath(op).map_err(|e|e.to_string()),
            CHAT_SYNC_DOMAIN => Ok(operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH.into()),
            PLUGIN_STORAGE_SYNC_DOMAIN => PluginStorage::syncDatasetPath(op).map_err(|e|e.to_string()),
            _ => Ok(format!("{}:{}",op.domain,synchronizationDataset(op)?)),
        });
        let chat = self.runtimeChatSyncStore();
        let (receipt,export,inventory) = (chat.clone(),chat.clone(),chat);
        registry.sources.push(Source {
            receipt: Box::new(move || receipt.as_ref().map_err(Clone::clone)?.receipt().map(|r|(r,vec![])).map_err(|e|e.to_string())),
            export: Box::new(move |receipt,domains,limit| export.as_ref().map_err(Clone::clone)?.planOperationsSince(receipt,domains,limit).map(|ops|(ops,vec![])).map_err(|e|e.to_string())),
            inventory: Box::new(move |receipt,domains| inventory.as_ref().map_err(Clone::clone)?.operationIdsSince(receipt,domains).map(|ids|(ids,vec![])).map_err(|e|e.to_string())),
        });
        let plugin = self.pluginSqliteHost();
        let (receipt,export,inventory) = (plugin.clone(),plugin.clone(),plugin);
        registry.sources.push(Source {
            receipt: Box::new(move || PluginStorage::receipt(receipt.clone()?).map_err(|e|e.to_string())),
            export: Box::new(move |receipt,domains,limit| PluginStorage::planOperationsSince(export.clone()?,receipt,domains,limit).map_err(|e|e.to_string())),
            inventory: Box::new(move |receipt,domains| {
                if !domains.is_empty() && !domains.iter().any(|domain|domain==PLUGIN_STORAGE_SYNC_DOMAIN) { return Ok((Default::default(),vec![])); }
                PluginStorage::operationIdsSince(inventory.clone()?,receipt).map_err(|e|e.to_string())
            }),
        });
    }

    /// All synchronization entry points use this same owner/source inventory.
    pub(super) fn transactionRegistry<'a>(&'a self, schema: &'a PreferenceMergeSchema, operations: &[SyncOperation]) -> Result<Registry<'a>,String> {
        self.transactionRegistryForPath(schema, operations, None, None)
    }

    /// Registers only the requested owner for individual snapshot reads and repairs.
    pub(super) fn transactionRegistryForPath<'a>(&'a self, schema: &'a PreferenceMergeSchema, operations: &[SyncOperation], target: Option<&str>, inventory: Option<&'a operit_store::WorkspaceFileSyncStore::WorkspaceInventory>) -> Result<Registry<'a>,String> {
        let storage = self.hostManager.runtimeStorageHost.clone().ok_or("Runtime storage is unavailable")?;
        // One materialization page supplies each managed-file owner's durable result.
        let mut file_groups = BTreeMap::<String, Vec<&SyncOperation>>::new();
        for operation in operations.iter().filter(|op| operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore::owns(op)) {
            file_groups.entry(operation.entityId.clone()).or_default().push(operation);
        }
        let file_batch = std::rc::Rc::new(std::cell::RefCell::new((Some(file_groups.into_values()
            .filter(|group| group.iter().all(|op| operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore::isCompleteState(op)))
            .filter_map(|group| group.into_iter().max_by_key(|op| operit_store::Transaction::Revision::fromOperation(op)).cloned())
            .collect::<Vec<_>>()), BTreeMap::new())));
        let ordinary_files = operations.iter().filter(|operation|
            operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore::isCompleteState(operation)
                && !operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore::owns(operation))
            .fold(BTreeMap::<String, SyncOperation>::new(), |mut files, operation| {
                let current = files.entry(operation.entityId.clone()).or_insert_with(|| (*operation).clone());
                if operit_store::Transaction::Revision::fromOperation(operation) > operit_store::Transaction::Revision::fromOperation(current) {
                    *current = (*operation).clone();
                }
                files
            }).into_values().collect::<Vec<_>>();
        let ordinary_batch = std::rc::Rc::new(std::cell::RefCell::new((Some(ordinary_files), BTreeMap::new())));
        let skipped = self.runtimeSyncOperationStore()?.skippedOperations().map_err(|e|e.to_string())?;
        // Keep the same per-entity outcomes as unbatched replay. Building a registry for a read never writes.
        let parked = skipped.iter().filter(|op| isUsageRequest(op)).map(|op| op.entityId.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        let requests = operations.iter().filter(|op| isUsageRequest(op) && !parked.contains(op.entityId.as_str()))
            .cloned().collect::<Vec<_>>();
        let usage = std::rc::Rc::new(std::cell::LazyCell::new(move || {
            applySyncedUsageRequests(self.runtimeDatabase()?.as_ref(), &self.runtimeSyncOperationStore()?, requests)
        }));
        let pending = operations;
        let operations = pending.iter().chain(&skipped).collect::<Vec<_>>();
        let mut registry = PreferenceMerge::registryForPath(storage.clone(), schema, operations.iter().copied(), |_,_|true, target)?;
        self.registerTransactionSources(&mut registry);
        let chat = self.runtimeChatSyncStore();
        let (prepare,apply,snapshot,manifest,coverage,repair) = (chat.clone(),chat.clone(),chat.clone(),chat.clone(),chat.clone(),chat);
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
            manifest: Some(Box::new(move || manifest.as_ref().map_err(Clone::clone)?.syncManifest())),
            definition: None,
            coverage: Box::new(move || coverage.as_ref().map_err(Clone::clone)?.syncCoverage()),
            repair: Some(Box::new(move |expected,source,_,_| repair.as_ref().map_err(Clone::clone)?.repairSyncedSnapshot(expected,source).map_err(|e|e.to_string()))),
        })?;
        let plugin = self.pluginSqliteHost();
        let installed = PluginStorage::syncDatasetPaths(plugin.clone()?).map_err(|e|e.to_string())?.into_iter().collect::<std::collections::BTreeSet<_>>();
        let mut paths = installed.clone();
        for operation in operations.iter().filter(|op|op.domain==PLUGIN_STORAGE_SYNC_DOMAIN) { paths.insert(PluginStorage::syncDatasetPath(operation).map_err(|e|e.to_string())?); }
        let node = registry.journal.localDeviceId().map_err(|e|e.to_string())?;
        for path in paths {
            if target.is_some_and(|target| path != target) { continue; }
            let (apply,snapshot,manifest,coverage,repair,project,definition) = (plugin.clone(),plugin.clone(),plugin.clone(),plugin.clone(),plugin.clone(),plugin.clone(),plugin.clone());
            let (snapshot_path,manifest_path,coverage_path,project_path,definition_path,node_snapshot,node_manifest,node_repair,storage) = (path.clone(),path.clone(),path.clone(),path.clone(),path.clone(),node.clone(),node.clone(),node.clone(),storage.clone());
            registry.register(Participant { validate: None, path,
                content_summary: PluginStorage::snapshotContentSummary,
                prepare: Box::new(||Ok(())),
                apply: Box::new(move |operations,aliases| {
                    PluginStorage::applyOperations(apply.clone().map_err(ApplyError::Retry)?,storage.clone(),operations,aliases)?;
                    Ok(BTreeMap::new())
                }),
                project: Some(Box::new(move |aliases|PluginStorage::reconcilePreferenceReferences(project.clone()?,&project_path,aliases).map_err(|e|e.to_string()))),
                snapshot: if installed.contains(&snapshot_path) { Some(Box::new(move ||PluginStorage::syncSnapshot(snapshot.clone()?,&snapshot_path,&node_snapshot))) } else { None },
                manifest: if installed.contains(&manifest_path) { Some(Box::new(move ||PluginStorage::syncManifest(manifest.clone()?,&manifest_path,&node_manifest))) } else { None },
                definition: Some(Box::new(move ||PluginStorage::snapshotDefinition(definition.clone()?,&definition_path).map_err(|e|e.to_string()))),
                coverage: if installed.contains(&coverage_path) { Box::new(move || PluginStorage::syncCoverage(coverage.clone()?,&coverage_path)) } else { Box::new(||Ok(Default::default())) },
                repair: Some(Box::new(move |expected,source,_,definition|PluginStorage::repairSyncedSnapshot(repair.clone()?,expected,source,&node_repair,definition.ok_or("Missing database definition")?))),
            })?;
        }
        if target.is_some() { return Ok(registry); }
        let mut binding_groups = BTreeMap::<String, Vec<SyncOperation>>::new();
        if pending.iter().any(|op| op.domain == BINDING_SYNC_DOMAIN) {
            let parked = skipped.iter().filter(|op| op.domain == BINDING_SYNC_DOMAIN)
                .map(|op| registry.target(op)).collect::<Result<std::collections::BTreeSet<_>, _>>()?;
            // Match the kernel's delivery order before taking each Binding owner's valid prefix.
            let ordered = operit_store::Transaction::ordered(
                pending.iter().filter(|op| registry.domains.contains(&op.domain)),
                |op| op.opId.as_str(),
                |op| operit_store::Transaction::Revision::fromOperation(op),
            )?;
            for operation in ordered.into_iter().filter(|op| op.domain == BINDING_SYNC_DOMAIN) {
                let path = registry.target(operation)?;
                if !registry.is_retired(&path) && !parked.contains(&path) && !registry.owners.contains_key(&path) {
                    binding_groups.entry(path).or_default().push(operation.clone());
                }
            }
        }
        let bindings = std::rc::Rc::new(std::cell::LazyCell::new(move || {
            self.runtimeBindingStore()?.applyReceivedOperations(binding_groups)
        }));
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
            let ordinary_batch = ordinary_batch.clone();
            let usage = usage.clone();
            let bindings = bindings.clone();
            let binding_path = path.clone();
            registry.register(Participant { validate: None, path, prepare: Box::new(||Ok(())), project: None, snapshot: None, manifest: None, definition: None, coverage: Box::new(||Ok(Default::default())), content_summary: operit_store::Transaction::Snapshot::content_summary, repair: None,
                apply: Box::new(move |operations,_| (|| {
                    if isUsageRequest(&operations[0]) {
                        let results = std::cell::LazyCell::force(&usage).as_ref().map_err(Clone::clone)?;
                        results.get(&operations[0].entityId).ok_or("Usage batch lost its request")?.clone()?;
                        return Ok(BTreeMap::new());
                    }
                    if operations.iter().all(|op| op.domain == NETWORK_CONTROL_SYNC_DOMAIN) {
                        self.runtimeNetworkControlStore()?.applySyncedOperations(operations)?;
                        return Ok(BTreeMap::new());
                    }
                    // Every operation in a file owner replaces the whole file; materialize only the winner.
                    let winner = operations.iter().max_by_key(|op| operit_store::Transaction::Revision::fromOperation(op));
                    let complete = operations.iter().all(operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore::isCompleteState);
                    for operation in operations.iter().filter(|op| !complete || Some(*op) == winner) {
                        match operation.domain.as_str() {
                            BINDING_SYNC_DOMAIN => {
                                let outcomes = std::cell::LazyCell::force(&bindings).as_ref().map_err(Clone::clone)?;
                                outcomes.get(&binding_path).ok_or("Binding batch lost its owner")?.clone()?;
                                return Ok(BTreeMap::new());
                            }
                            _ => {
                                if complete && operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore::owns(operation) {
                                    let mut batch = file_batch.borrow_mut();
                                    if let Some(files) = batch.0.take() {
                                        batch.1 = match inventory.ok_or("Workspace delivery requires inventory ownership")?.materializeOutcomes(&files.iter().collect::<Vec<_>>(), false) {
                                            Ok(outcomes) => files.iter().zip(outcomes).map(|(file, outcome)| (file.opId.clone(), outcome)).collect(),
                                            Err(error) => files.iter().map(|file| (file.opId.clone(), Err(error.clone()))).collect(),
                                        };
                                    }
                                    batch.1.get(&operation.opId).ok_or("Workspace file batch lost its operation")?.clone()?;
                                    continue;
                                }
                                if complete && !operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore::owns(operation) {
                                    let mut batch = ordinary_batch.borrow_mut();
                                    if let Some(files) = batch.0.take() {
                                        batch.1 = match self.runtimeFileSyncStore()?.materializeFiles(&files) {
                                            Ok(outcomes) => outcomes,
                                            Err(error) => files.iter().map(|file| (file.opId.clone(), Err(error.clone()))).collect(),
                                        };
                                    }
                                    batch.1.get(&operation.opId).ok_or("Ordinary file batch lost its operation")?.clone()?;
                                    continue;
                                }
                                let journal = self.runtimeSyncOperationStore()?;
                                if journal.shouldApplyOperation(operation).map_err(|e|e.to_string())? {
                                    if operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore::owns(operation) {
                                        inventory.ok_or("Workspace delivery requires inventory ownership")?.materializeOperation(operation,false)?;
                                    } else { self.applyNonPreferenceSyncOperation(operation)?; }
                                    journal.recordAppliedOperation(operation).map_err(|e|e.to_string())?;
                                }
                                // Registry reception already persisted this immutable original.
                                // The kernel acknowledges successful owners together after application.
                            }
                        }
                    }
                    Ok(BTreeMap::new())
                })().map_err(ApplyError::Retry)),
            })?;
        }
        Ok(registry)
    }

    /// Seal before advertising a receipt, never while a transfer page is being applied.
    pub(super) async fn sealExpiredTransactions(&self, now: i64) -> Result<(), String> {
        let control = self.runtimeNetworkControlStore()?;
        let Some((cutoff, sql_writer)) = control.transaction_retention(now)? else { return Ok(()); };
        let journal = self.runtimeSyncOperationStore()?;
        let Some(_retention) = journal.tryRetention() else { return Ok(()); };
        let chat = sql_writer.then(|| self.runtimeChatSyncStore()).transpose()?;
        let prepared = match &chat {
            Some(chat) => chat.prepareRetention(cutoff)?,
            None => None,
        };

        // Delivery may have changed the policy or parked work during the capture.
        let _application = journal.lockApplication().await;
        if control.transaction_retention(now)? != Some((cutoff, sql_writer)) { return Ok(()); }
        let sources = self.transactionSourceRegistry()?;
        let mut blocked = std::collections::BTreeSet::new();
        for operation in journal.pendingOperations().map_err(|e| e.to_string())?.into_iter()
            .chain(journal.skippedOperations().map_err(|e| e.to_string())?) {
            // Unroutable work must remain recoverable, not be acknowledged by an unrelated capture.
            let Ok(path) = sources.target(&operation) else { return Ok(()); };
            blocked.insert(path);
        }
        let storage = self.hostManager.runtimeStorageHost.clone().ok_or("Runtime storage is unavailable")?;
        PreferenceMerge::seal_expired_transactions(storage, &PreferenceSpaceMerge::schema(), cutoff, &blocked)?;
        if sql_writer {
            if !blocked.contains(operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH) {
                if let Some(seal) = prepared { seal.commit()?; }
            }
            let host = self.pluginSqliteHost()?;
            let node = journal.localDeviceId().map_err(|e| e.to_string())?;
            for path in PluginStorage::syncDatasetPaths(host.clone()).map_err(|e| e.to_string())? {
                if !blocked.contains(&path) {
                    PluginStorage::sealExpiredTransactions(host.clone(), &path, &node, cutoff)?;
                }
            }
        }
        Ok(())
    }

    pub(super) fn consistencyManifest(&self) -> Result<Value,String> {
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
        let result = json!({"manifests":manifests,"pendingOwners":pending,"skipped":skipped,"errors":errors,"boundary":operit_store::Transaction::digest(&receipt)?});
        Ok(result)
    }
    /// Read either a live CAS-bound snapshot or a sealed initializer through one partition exchange.
    pub(super) fn exportConsistencySnapshot(&self, source: SnapshotSource, coverage_only: bool,
        superseded: Option<RuntimeFileSyncReference>) -> Result<Value,String> {
        let files = self.runtimeFileSyncStore()?;
        let (owner, token) = match source {
            SnapshotSource::Current { owner, token } => (owner, token),
            SnapshotSource::Initialization { operation } => {
                if !operation.isSqlInitialization() { return Err("Expected SQL initialization".into()); }
                let path = self.transactionSourceRegistry()?.target(&operation)?;
                if path != operation.entityId { return Err("Initialization owner differs".into()); }
                if !coverage_only {
                    let reference = match superseded {
                        Some(coverage) => files.exportInitialization(&operation, &coverage)?,
                        None => operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore::requiredBlob(&operation)?
                            .ok_or("Missing initialization blob")?,
                    };
                    return serde_json::to_value(reference).map_err(|e|e.to_string());
                }
                let schema = PreferenceSpaceMerge::schema();
                let registry = self.transactionRegistryForPath(&schema, &[], Some(&path),None)?;
                let Some(capture) = registry.owners.get(&path).and_then(|owner| owner.snapshot.as_ref()) else {
                    return Ok(Value::Null);
                };
                return serde_json::to_value(files.snapshotCoverage(capture()?, true)?).map_err(|e|e.to_string());
            }
        };
        let pending = self.runtimeSyncOperationStore()?.pendingOperations().map_err(|e|e.to_string())?;
        let schema = PreferenceSpaceMerge::schema();
        let registry = self.transactionRegistryForPath(&schema,&pending,Some(&owner.path),None)?;
        let pending_ids = pending.iter().filter(|op| registry.target(op).as_ref() == Ok(&owner.path))
            .map(|op| op.opId.clone());
        if owner.path == operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH {
            let chat = self.runtimeChatSyncStore()?;
            if coverage_only {
                let (mut current, partitions, _) = chat.chatPartitions(&token, None)?;
                if current.data.owner != owner { return Err("Chat coverage owner differs".into()); }
                current.covered.extend(pending_ids);
                let coverage = FileCoverage { owner, covered: current.covered, frozen: None,
                    partitions: current.damage.is_none().then_some(partitions) };
                return serde_json::to_value(files.storeJsonBlob(&coverage)?).map_err(|e| e.to_string());
            }
            if let Some(reference) = &superseded {
                let base: FileCoverage = files.readJsonBlob(reference)?;
                if base.owner != owner || base.frozen.is_some() { return Err("Chat coverage owner differs".into()); }
                if let Some(parts) = &base.partitions {
                    let (mut snapshot, _, reuse) = chat.chatPartitions(&token, Some(parts))?;
                    if snapshot.data.owner != owner { return Err("Chat snapshot owner differs".into()); }
                    snapshot.covered.extend(pending_ids);
                    snapshot.covered.retain(|id| !base.covered.contains(id));
                    let file = CorrectionFile { snapshot, reuse, base: Some(reference.contentHash.clone()),
                        content: None, definition: None, initialization_encrypted: None };
                    return serde_json::to_value(files.storeJsonBlob(&file)?).map_err(|e| e.to_string());
                }
            }
        }
        let mut snapshot = registry.snapshot(&owner)?;
        if snapshot.token()? != token { return Err("Snapshot changed; synchronize again".into()); }
        snapshot.covered.extend(pending_ids);
        if coverage_only {
            return serde_json::to_value(files.snapshotCoverage(snapshot, false)?).map_err(|e|e.to_string());
        }
        let content = if owner.backend == operit_store::Transaction::Backend::DataStore {
            let storage = self.hostManager.runtimeStorageHost.clone().ok_or("Runtime storage is unavailable")?;
            let declaration = schema.owner(&owner.path)?.ok_or("Unknown preference file")?;
            Some(operit_store::Transaction::preference::file_snapshot(&(declaration.open)(storage,&owner.path), &token).map_err(|e|e.to_string())?)
        } else { None };
        let definition = registry.snapshot_definition(&owner)?;
        let correction = CorrectionFile { snapshot, content, definition, base: None, reuse: None, initialization_encrypted: None };
        serde_json::to_value(files.exportSnapshot(correction, superseded.as_ref())?).map_err(|e|e.to_string())
    }
    /// Applies a correction against the advertised owner version under the application lock.
    pub(super) async fn repairConsistencySnapshot(&self, owner: Owner, expected: &str, reference: FileCorrectionReference) -> Result<bool,String> {
        let journal = self.runtimeSyncOperationStore()?;
        let _application = journal.lockApplication().await;
        let files = self.runtimeFileSyncStore()?;
        let mut source = files.readSnapshot(&reference.source, owner.backend == operit_store::Transaction::Backend::Sql,
            reference.superseded.as_ref())?;
        if source.initialization_encrypted.is_some() || source.snapshot.data.owner != owner { return Err("Correction file owner differs".into()); }
        source.snapshot.covered.extend(reference.skipped);
        if let Some(reference) = reference.superseded {
            let superseded: FileCoverage = files.readJsonBlob(&reference)?;
            if superseded.owner != owner || superseded.frozen.is_some() { return Err("Superseded file owner differs".into()); }
            source.snapshot.covered.extend(superseded.covered);
        }
        let pending = journal.pendingOperations().map_err(|e|e.to_string())?;
        let mut schema = PreferenceSpaceMerge::schema();
        let registry = self.transactionRegistryForPath(&schema,&pending,Some(&owner.path),None)?;
        let missing = registry.owners.get(&owner.path).is_none_or(|owner|owner.snapshot.is_none());
        if expected.is_empty() != missing { return Ok(false); }
        if !missing {
            if owner.path == operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH && source.reuse.is_some() {
                return registry.repair_chat(&owner, expected, source, &self.runtimeChatSyncStore()?);
            }
            return registry.repair_correction(&owner, expected, source);
        }
        drop(registry);
        // A missing inventory entry is provisioned by the complete file, then committed as a baseline.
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
        let registry = self.transactionRegistryForPath(&schema,&pending,Some(&owner.path),None)?;
        registry.repair_correction(&owner, expected, source)
    }
}
