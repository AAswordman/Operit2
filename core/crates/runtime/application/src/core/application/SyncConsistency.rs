use super::OperitApplication::{OperitApplication, synchronizationDataset};
use crate::data::preferences::PreferenceSpaceMerge;
use operit_store::sync::SqlChatSyncStore::{SqlChatSyncStore, CHAT_SYNC_DOMAIN};
use operit_store::CoreNodeBindingStore::BINDING_SYNC_DOMAIN;
use operit_store::NetworkControlStore::NETWORK_CONTROL_SYNC_DOMAIN;
use operit_store::PluginStorage::PLUGIN_STORAGE_SYNC_DOMAIN;
use operit_store::SyncOperationStore::{SyncOperation, SyncReceipt};
use std::collections::BTreeMap;
use operit_store::PreferenceMerge::{self, PreferenceMergeSchema};
use operit_store::Transaction::{Owner, Snapshot, kernel::{ApplyError, CorrectionFile, Registry, Participant, Source}};
use operit_store::RuntimeFileSyncStore::{FileCorrectionReference, FileCoverage, RuntimeFileSyncReference, SnapshotSource};
use operit_store::PluginStorage;
use operit_store::repository::UsageStatisticsStore::{isUsageRequest, applySyncedUsageRequests};
use serde_json::{json, Value};
use tokio::sync::OnceCell;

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
            receipt: Box::new(async move || receipt.as_ref().map_err(Clone::clone)?.receipt().await.map(|r|(r,vec![])).map_err(|e|e.to_string())),
            export: Box::new(async move |receipt: &SyncReceipt, domains: &[String], limit| export.as_ref().map_err(Clone::clone)?.planOperationsSince(receipt,domains,limit).await.map(|ops|(ops,vec![])).map_err(|e|e.to_string())),
            inventory: Box::new(async move |receipt: &SyncReceipt, domains: &[String]| inventory.as_ref().map_err(Clone::clone)?.operationIdsSince(receipt,domains).await.map(|ids|(ids,vec![])).map_err(|e|e.to_string())),
        });
        let plugin = self.pluginSqliteHost();
        let (receipt,export,inventory) = (plugin.clone(),plugin.clone(),plugin);
        registry.sources.push(Source {
            receipt: Box::new(async move || PluginStorage::receipt(receipt.clone()?).await.map_err(|e|e.to_string())),
            export: Box::new(async move |receipt: &SyncReceipt, domains: &[String], limit| PluginStorage::planOperationsSince(export.clone()?,receipt,domains,limit).await.map_err(|e|e.to_string())),
            inventory: Box::new(async move |receipt: &SyncReceipt, domains: &[String]| {
                if !domains.is_empty() && !domains.iter().any(|domain|domain==PLUGIN_STORAGE_SYNC_DOMAIN) { return Ok((Default::default(),vec![])); }
                PluginStorage::operationIdsSince(inventory.clone()?,receipt).await.map_err(|e|e.to_string())
            }),
        });
    }

    /// All synchronization entry points use this same owner/source inventory.
    pub(super) async fn transactionRegistry<'a>(&'a self, schema: &'a PreferenceMergeSchema, operations: &[SyncOperation]) -> Result<Registry<'a>,String> {
        self.transactionRegistryForPath(schema, operations, None, None).await
    }

    /// Registers only the requested owner for individual snapshot reads and repairs.
    pub(super) async fn transactionRegistryForPath<'a>(&'a self, schema: &'a PreferenceMergeSchema, operations: &[SyncOperation], target: Option<&str>, inventory: Option<&'a std::cell::RefCell<Option<operit_store::WorkspaceFileSyncStore::WorkspaceInventory>>>) -> Result<Registry<'a>,String> {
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
        let skipped = self.runtimeSyncOperationStore()?.skippedOperations().await.map_err(|e|e.to_string())?;
        // Keep the same per-entity outcomes as unbatched replay. Building a registry for a read never writes.
        let parked = skipped.iter().filter(|op| isUsageRequest(op)).map(|op| op.entityId.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        let requests = std::rc::Rc::new(operations.iter().filter(|op| isUsageRequest(op) && !parked.contains(op.entityId.as_str()))
            .cloned().collect::<Vec<_>>());
        let usage = std::rc::Rc::new(OnceCell::new());
        let pending = operations;
        let operations = pending.iter().chain(&skipped).collect::<Vec<_>>();
        let mut registry = PreferenceMerge::registryForPath(storage.clone(), schema, operations.iter().copied(), |_,_|true, target).await?;
        self.registerTransactionSources(&mut registry);
        let chat = self.runtimeChatSyncStore();
        let (prepare,apply,snapshot,manifest,coverage,repair) = (chat.clone(),chat.clone(),chat.clone(),chat.clone(),chat.clone(),chat);
        registry.register(Participant { validate: None,
            content_summary: SqlChatSyncStore::snapshotContentSummary,
            path: operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH.into(),
            prepare: Box::new(async move || prepare.as_ref().map(|_|()).map_err(|e|ApplyError::Retry(e.clone()))),
            apply: Box::new(async move |operations: &[SyncOperation], _: &BTreeMap<String,String>| {
                let store = apply.as_ref().map_err(|e|ApplyError::Retry(e.clone()))?;
                store.applyOperations(operations).await.map_err(|error| match error {
                    operit_store::sync::SqlChatSyncStore::SqlChatSyncStoreError::Store(error) => ApplyError::from(error),
                    operit_store::sync::SqlChatSyncStore::SqlChatSyncStoreError::Json(_) | operit_store::sync::SqlChatSyncStore::SqlChatSyncStoreError::Message(_) => ApplyError::Capability(error.to_string()),
                    _ => ApplyError::Retry(error.to_string()),
                })?;
                Ok(BTreeMap::new())
            }), project: None,
            snapshot: Some(Box::new(async move || snapshot.as_ref().map_err(Clone::clone)?.syncSnapshot().await.map_err(|e|e.to_string()))),
            manifest: Some(Box::new(async move || manifest.as_ref().map_err(Clone::clone)?.syncManifest().await)),
            definition: None,
            coverage: Box::new(async move || coverage.as_ref().map_err(Clone::clone)?.syncCoverage().await),
            repair: Some(Box::new(async move |expected: &str, source: &Snapshot, _: Option<&str>, _: Option<&Value>| repair.as_ref().map_err(Clone::clone)?.repairSyncedSnapshot(expected,source).await.map_err(|e|e.to_string()))),
        })?;
        let plugin = self.pluginSqliteHost();
        let installed = PluginStorage::syncDatasetPaths(plugin.clone()?).await.map_err(|e|e.to_string())?.into_iter().collect::<std::collections::BTreeSet<_>>();
        let mut paths = installed.clone();
        for operation in operations.iter().filter(|op|op.domain==PLUGIN_STORAGE_SYNC_DOMAIN) { paths.insert(PluginStorage::syncDatasetPath(operation).map_err(|e|e.to_string())?); }
        let node = registry.journal.localDeviceId().await.map_err(|e|e.to_string())?;
        for path in paths {
            if target.is_some_and(|target| path != target) { continue; }
            let (apply,snapshot,manifest,coverage,repair,project,definition) = (plugin.clone(),plugin.clone(),plugin.clone(),plugin.clone(),plugin.clone(),plugin.clone(),plugin.clone());
            let (snapshot_path,manifest_path,coverage_path,project_path,definition_path,node_snapshot,node_manifest,node_repair,storage) = (path.clone(),path.clone(),path.clone(),path.clone(),path.clone(),node.clone(),node.clone(),node.clone(),storage.clone());
            registry.register(Participant { validate: None, path,
                content_summary: PluginStorage::snapshotContentSummary,
                prepare: Box::new(async move ||Ok(())),
                apply: Box::new(async move |operations: &[SyncOperation], aliases: &BTreeMap<String,String>| {
                    PluginStorage::applyOperations(apply.clone().map_err(ApplyError::Retry)?,storage.clone(),operations.to_vec(),aliases).await?;
                    Ok(BTreeMap::new())
                }),
                project: Some(Box::new(async move |aliases: &BTreeMap<String, String>|PluginStorage::reconcilePreferenceReferences(project.clone()?,&project_path,aliases).await.map_err(|e|e.to_string()))),
                snapshot: if installed.contains(&snapshot_path) { Some(Box::new(async move ||PluginStorage::syncSnapshot(snapshot.clone()?,&snapshot_path,&node_snapshot).await)) } else { None },
                manifest: if installed.contains(&manifest_path) { Some(Box::new(async move ||PluginStorage::syncManifest(manifest.clone()?,&manifest_path,&node_manifest).await)) } else { None },
                definition: Some(Box::new(async move ||PluginStorage::snapshotDefinition(definition.clone()?,&definition_path).await.map_err(|e|e.to_string()))),
                coverage: if installed.contains(&coverage_path) { Box::new(async move || PluginStorage::syncCoverage(coverage.clone()?,&coverage_path).await) } else { Box::new(async move ||Ok(Default::default())) },
                repair: Some(Box::new(async move |expected: &str, source: &Snapshot, _: Option<&str>, definition: Option<&Value>|PluginStorage::repairSyncedSnapshot(repair.clone()?,expected,source,&node_repair,definition.ok_or("Missing database definition")?).await)),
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
        let binding_groups = std::rc::Rc::new(binding_groups);
        let bindings = std::rc::Rc::new(OnceCell::new());
        for operation in operations.iter().filter(|op|!matches!(op.domain.as_str(),"preferences"|CHAT_SYNC_DOMAIN|PLUGIN_STORAGE_SYNC_DOMAIN)) {
            if operation.domain == operit_store::RuntimeFileSyncStore::RUNTIME_FILE_SYNC_DOMAIN
                && (operit_util::RuntimeStorageLayout::runtimeStorageOwnership(&operation.entityId) != Ok(operit_util::RuntimeStorageLayout::RuntimeStorageOwnership::Space)
                    || !operit_util::FileUtils::FileUtils::isPortableFilePath(&operation.entityId)) {
                registry.journal.ignoreFileOperations(&operation.domain, &operation.entityId).await.map_err(|e|e.to_string())?;
                continue;
            }
            let path = registry.target(operation)?;
            if registry.owners.contains_key(&path) { continue; }
            let file_batch = file_batch.clone();
            let ordinary_batch = ordinary_batch.clone();
            let usage = usage.clone();
            let requests = requests.clone();
            let bindings = bindings.clone();
            let binding_groups = binding_groups.clone();
            let binding_path = path.clone();
            registry.register(Participant { validate: None, path, prepare: Box::new(async move ||Ok(())), project: None, snapshot: None, manifest: None, definition: None, coverage: Box::new(async move ||Ok(Default::default())), content_summary: operit_store::Transaction::Snapshot::content_summary, repair: None,
                apply: Box::new(async move |operations: &[SyncOperation], _: &BTreeMap<String,String>| async {
                    if isUsageRequest(&operations[0]) {
                        let results = usage.get_or_init(async || {
                            applySyncedUsageRequests(self.runtimeDatabase().await?.as_ref(),
                                &self.runtimeSyncOperationStore()?, requests.as_ref().clone()).await
                        }).await.as_ref().map_err(Clone::clone)?;
                        results.get(&operations[0].entityId).ok_or("Usage batch lost its request")?.clone()?;
                        return Ok(BTreeMap::new());
                    }
                    if operations.iter().all(|op| op.domain == NETWORK_CONTROL_SYNC_DOMAIN) {
                        self.runtimeNetworkControlStore().await?.applySyncedOperations(operations).await?;
                        return Ok(BTreeMap::new());
                    }
                    // Every operation in a file owner replaces the whole file; materialize only the winner.
                    let winner = operations.iter().max_by_key(|op| operit_store::Transaction::Revision::fromOperation(op));
                    let complete = operations.iter().all(operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore::isCompleteState);
                    for operation in operations.iter().filter(|op| !complete || Some(*op) == winner) {
                        match operation.domain.as_str() {
                            BINDING_SYNC_DOMAIN => {
                                let outcomes = bindings.get_or_init(async || {
                                    self.runtimeBindingStore().await?.applyReceivedOperations(binding_groups.as_ref().clone()).await
                                }).await.as_ref().map_err(Clone::clone)?;
                                outcomes.get(&binding_path).ok_or("Binding batch lost its owner")?.clone()?;
                                return Ok(BTreeMap::new());
                            }
                            _ => {
                                if complete && operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore::owns(operation) {
                                    let files = file_batch.borrow_mut().0.take();
                                    if let Some(files) = files {
                                        let inventory = inventory.ok_or("Missing workspace inventory")?.borrow();
                                        let inventory = inventory.as_ref().ok_or("Workspace delivery requires inventory ownership")?;
                                        let outcomes = inventory.materializeOutcomes(&files.iter().collect::<Vec<_>>(), false).await;
                                        file_batch.borrow_mut().1 = match outcomes {
                                            Ok(outcomes) => files.iter().zip(outcomes).map(|(file, outcome)| (file.opId.clone(), outcome)).collect(),
                                            Err(error) => files.iter().map(|file| (file.opId.clone(), Err(error.clone()))).collect(),
                                        };
                                    }
                                    file_batch.borrow().1.get(&operation.opId).ok_or("Workspace file batch lost its operation")?.clone()?;
                                    continue;
                                }
                                if complete && !operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore::owns(operation) {
                                    let files = ordinary_batch.borrow_mut().0.take();
                                    if let Some(files) = files {
                                        let outcomes = self.runtimeFileSyncStore()?.materializeFiles(&files).await;
                                        ordinary_batch.borrow_mut().1 = match outcomes {
                                            Ok(outcomes) => outcomes,
                                            Err(error) => files.iter().map(|file| (file.opId.clone(), Err(error.clone()))).collect(),
                                        };
                                    }
                                    ordinary_batch.borrow().1.get(&operation.opId).ok_or("Ordinary file batch lost its operation")?.clone()?;
                                    continue;
                                }
                                let journal = self.runtimeSyncOperationStore()?;
                                if journal.shouldApplyOperation(operation).await.map_err(|e|e.to_string())? {
                                    if operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore::owns(operation) {
                                        inventory.ok_or("Missing workspace inventory")?.borrow().as_ref().ok_or("Workspace delivery requires inventory ownership")?.materializeOperation(operation,false).await?;
                                    } else { self.applyNonPreferenceSyncOperation(operation).await?; }
                                    journal.recordAppliedOperation(operation).await.map_err(|e|e.to_string())?;
                                }
                                // Registry reception already persisted this immutable original.
                                // The kernel acknowledges successful owners together after application.
                            }
                        }
                    }
                    Ok(BTreeMap::new())
                }.await.map_err(ApplyError::Retry)),
            })?;
        }
        Ok(registry)
    }

    /// Seal before advertising a receipt, never while a transfer page is being applied.
    pub(super) async fn sealExpiredTransactions(&self, now: i64) -> Result<(), String> {
        let control = self.runtimeNetworkControlStore().await?;
        let Some((cutoff, sql_writer)) = control.transaction_retention(now)? else { return Ok(()); };
        let journal = self.runtimeSyncOperationStore()?;
        let _retention = journal.lockRetention().await;
        let chat = if sql_writer { Some(self.runtimeChatSyncStore()?) } else { None };
        let prepared = match &chat {
            Some(chat) => chat.prepareRetention(cutoff).await?,
            None => None,
        };

        // Delivery may have changed the policy or parked work during the capture.
        let _application = journal.lockApplication().await;
        if control.transaction_retention(now)? != Some((cutoff, sql_writer)) { return Ok(()); }
        let sources = self.transactionSourceRegistry()?;
        let mut blocked = std::collections::BTreeSet::new();
        for operation in journal.pendingOperations().await.map_err(|e| e.to_string())?.into_iter()
            .chain(journal.skippedOperations().await.map_err(|e| e.to_string())?) {
            // Unroutable work must remain recoverable, not be acknowledged by an unrelated capture.
            let Ok(path) = sources.target(&operation) else { return Ok(()); };
            blocked.insert(path);
        }
        let storage = self.hostManager.runtimeStorageHost.clone().ok_or("Runtime storage is unavailable")?;
        PreferenceMerge::seal_expired_transactions(storage, &PreferenceSpaceMerge::schema(), cutoff, &blocked).await?;
        if sql_writer {
            if !blocked.contains(operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH) {
                if let Some(seal) = prepared { seal.commit().await?; }
            }
            let host = self.pluginSqliteHost()?;
            let node = journal.localDeviceId().await.map_err(|e| e.to_string())?;
            for path in PluginStorage::syncDatasetPaths(host.clone()).await.map_err(|e| e.to_string())? {
                if !blocked.contains(&path) {
                    PluginStorage::sealExpiredTransactions(host.clone(), &path, &node, cutoff).await?;
                }
            }
        }
        Ok(())
    }

    /// Include all current SQL owners, including single-blob V1 initializers and disabled plugins.
    pub(super) async fn collectSyncBlobs(&self, journal: &operit_store::SyncOperationStore::SyncOperationStore) {
        let datasets = match self.pluginSqliteHost() {
            Ok(host) => PluginStorage::blobDatasetPaths(host).await.map_err(|e|e.to_string()),
            Err(error) => Err(error),
        };
        match datasets {
            Ok(mut sql) => {
                sql.push(operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH.into());
                journal.collectBlobs(Some(&sql)).await;
            },
            Err(error) => { operit_util::AppLogger::AppLogger::w("TransactionSync", &format!("sync_blobs.inventory: {error}")); },
        }
    }

    /// Compares current owner manifests at the captured receipt boundary.
    pub(super) async fn consistencyManifest(&self) -> Result<Value,String> {
        let journal = self.runtimeSyncOperationStore()?;
        let pending = journal.pendingOperations().await.map_err(|e|e.to_string())?;
        let schema = PreferenceSpaceMerge::schema();
        let registry = self.transactionRegistry(&schema,&pending).await?;
        let (manifests,pending,mut errors) = registry.manifests().await?;
        // Captured after the snapshots: a new commit since the empty export invalidates this comparison.
        let (receipt, failures) = registry.receipt().await?;
        errors.extend(failures);
        let mut skipped = BTreeMap::<String, std::collections::BTreeSet<String>>::new();
        for operation in journal.skippedOperations().await.map_err(|e|e.to_string())?.into_iter()
            .chain(journal.pendingOperations().await.map_err(|e|e.to_string())?) {
            if let Ok(path) = registry.target(&operation) { skipped.entry(path).or_default().insert(operation.opId); }
        }
        if errors.is_empty() {
            self.collectSyncBlobs(&journal).await;
        }
        let result = json!({"manifests":manifests,"pendingOwners":pending,"skipped":skipped,"errors":errors,"boundary":operit_store::Transaction::digest(&receipt)?});
        Ok(result)
    }
    /// Read either a live CAS-bound snapshot or a sealed initializer through one partition exchange.
    pub(super) async fn exportConsistencySnapshot(&self, source: SnapshotSource, coverage_only: bool,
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
                        Some(coverage) => files.exportInitialization(&operation, &coverage).await?,
                        None => operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore::requiredBlob(&operation)?
                            .ok_or("Missing initialization blob")?,
                    };
                    return serde_json::to_value(reference).map_err(|e|e.to_string());
                }
                let schema = PreferenceSpaceMerge::schema();
                let registry = self.transactionRegistryForPath(&schema, &[], Some(&path),None).await?;
                let Some(capture) = registry.owners.get(&path).and_then(|owner| owner.snapshot.as_ref()) else {
                    return Ok(Value::Null);
                };
                return serde_json::to_value(files.snapshotCoverage(capture.run().await?, true).await?).map_err(|e|e.to_string());
            }
        };
        let pending = self.runtimeSyncOperationStore()?.pendingOperations().await.map_err(|e|e.to_string())?;
        let schema = PreferenceSpaceMerge::schema();
        let registry = self.transactionRegistryForPath(&schema,&pending,Some(&owner.path),None).await?;
        let pending_ids = pending.iter().filter(|op| registry.target(op).as_ref() == Ok(&owner.path))
            .map(|op| op.opId.clone());
        if owner.path == operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH {
            let chat = self.runtimeChatSyncStore()?;
            if coverage_only {
                let (mut current, partitions, _) = chat.chatPartitions(&token, None).await?;
                if current.data.owner != owner { return Err("Chat coverage owner differs".into()); }
                current.covered.extend(pending_ids);
                let coverage = FileCoverage { owner, covered: current.covered, frozen: None,
                    partitions: current.damage.is_none().then_some(partitions) };
                return serde_json::to_value(files.storeJsonBlob(coverage).await?).map_err(|e| e.to_string());
            }
            if let Some(reference) = &superseded {
                let base: FileCoverage = files.readJsonBlob(reference).await?;
                if base.owner != owner || base.frozen.is_some() { return Err("Chat coverage owner differs".into()); }
                if let Some(parts) = &base.partitions {
                    let (mut snapshot, _, reuse) = chat.chatPartitions(&token, Some(parts)).await?;
                    if snapshot.data.owner != owner { return Err("Chat snapshot owner differs".into()); }
                    snapshot.covered.extend(pending_ids);
                    snapshot.covered.retain(|id| !base.covered.contains(id));
                    let file = CorrectionFile { snapshot, reuse, base: Some(reference.contentHash.clone()),
                        content: None, definition: None, initialization_encrypted: None };
                    return serde_json::to_value(files.storeJsonBlob(file).await?).map_err(|e| e.to_string());
                }
            }
        }
        let mut snapshot = registry.snapshot(&owner).await?;
        if snapshot.token()? != token { return Err("Snapshot changed; synchronize again".into()); }
        snapshot.covered.extend(pending_ids);
        if coverage_only {
            return serde_json::to_value(files.snapshotCoverage(snapshot, false).await?).map_err(|e|e.to_string());
        }
        let content = if owner.backend == operit_store::Transaction::Backend::DataStore {
            let storage = self.hostManager.runtimeStorageHost.clone().ok_or("Runtime storage is unavailable")?;
            let declaration = schema.owner(&owner.path)?.ok_or("Unknown preference file")?;
            Some(operit_store::Transaction::preference::file_snapshot(&(declaration.open)(storage,&owner.path), &token).await.map_err(|e|e.to_string())?)
        } else { None };
        let definition = registry.snapshot_definition(&owner).await?;
        let correction = CorrectionFile { snapshot, content, definition, base: None, reuse: None, initialization_encrypted: None };
        serde_json::to_value(files.exportSnapshot(correction, superseded.as_ref()).await?).map_err(|e|e.to_string())
    }
    /// Applies a correction against the advertised owner version under the application lock.
    pub(super) async fn repairConsistencySnapshot(&self, owner: Owner, expected: &str, reference: FileCorrectionReference) -> Result<bool,String> {
        let journal = self.runtimeSyncOperationStore()?;
        let _application = journal.lockApplication().await;
        let files = self.runtimeFileSyncStore()?;
        let mut source = files.readSnapshot(&reference.source, owner.backend == operit_store::Transaction::Backend::Sql,
            reference.superseded.as_ref()).await?;
        if source.initialization_encrypted.is_some() || source.snapshot.data.owner != owner { return Err("Correction file owner differs".into()); }
        source.snapshot.covered.extend(reference.skipped);
        if let Some(reference) = reference.superseded {
            let superseded: FileCoverage = files.readJsonBlob(&reference).await?;
            if superseded.owner != owner || superseded.frozen.is_some() { return Err("Superseded file owner differs".into()); }
            source.snapshot.covered.extend(superseded.covered);
        }
        let pending = journal.pendingOperations().await.map_err(|e|e.to_string())?;
        let mut schema = PreferenceSpaceMerge::schema();
        let registry = self.transactionRegistryForPath(&schema,&pending,Some(&owner.path),None).await?;
        let missing = registry.owners.get(&owner.path).is_none_or(|owner|owner.snapshot.is_none());
        if expected.is_empty() != missing { return Ok(false); }
        if !missing {
            if owner.path == operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH && source.reuse.is_some() {
                return registry.repair_chat(&owner, expected, source, &self.runtimeChatSyncStore()?).await;
            }
            return registry.repair_correction(&owner, expected, source).await;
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
                    source.definition.clone().ok_or("Missing database definition")?).await.map_err(|e|e.to_string())?;
            },
        }
        let registry = self.transactionRegistryForPath(&schema,&pending,Some(&owner.path),None).await?;
        registry.repair_correction(&owner, expected, source).await
    }
}
