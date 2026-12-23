//! Replicates managed workspace files using the existing file/blob protocol.
//! External mounts are never traversed. The durable inventory detects edits made
//! by terminals/editors and deletions made while the application was stopped.
#![allow(non_snake_case)]

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use operit_util::FileUtils::FileUtils;
use operit_host_api::{HostError, HostResult, RuntimeStorageHost};
use operit_util::RuntimeStorageLayout::{runtimeStorageOwnership, RuntimeStorageOwnership, MANAGED_FILE_ROOTS};
use crate::FileSyncPolicy::{FileSyncPolicy, FileReference, POLICY_PATH, REFERENCE_SUFFIX, MAX_POLICY_BYTES, readLimitedForScan, ignored, readIgnoreForScan, isControl};
use serde::{Deserialize, Serialize};

use crate::RuntimeFileSyncStore::{
    RuntimeFileSnapshot, RuntimeFileSyncStore, RUNTIME_FILE_SYNC_DOMAIN,
};
use crate::SyncOperationStore::{SyncOperation, SyncOperationStore};

type Inventory = BTreeMap<String, FileStamp>;

#[derive(Default)]
struct ScanSkips {
    paths: BTreeSet<String>,
    unresolved: BTreeSet<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
struct FileStamp {
    size: i64,
    #[serde(default)]
    modifiedAt: Option<i64>,
}
#[derive(Default)]
struct WorkspaceSyncLocks {
    scan: Mutex<()>,
    mutation: Mutex<()>,
    revision: AtomicU64,
    recovered: AtomicBool,
    materializedRevision: OnceLock<crate::PreferencesDataStore::StateFlow<i64>>,
}
type WorkspaceLocks = Vec<(Weak<dyn RuntimeStorageHost>, String, Arc<WorkspaceSyncLocks>)>;
static LOCKS: OnceLock<Mutex<WorkspaceLocks>> = OnceLock::new();

#[derive(Serialize, Deserialize, Default)]
struct ScanState {
    files: Inventory,
    #[serde(default)]
    references: Inventory,
    #[serde(default)]
    deferred: BTreeMap<String, Option<RuntimeFileSnapshot>>,
    // Persist the complete incoming write before touching the live file.
    pending: Option<(String, Option<RuntimeFileSnapshot>)>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pendingBatch: Vec<SyncOperation>,
}

pub struct WorkspaceFileSyncStore {
    host: Arc<dyn RuntimeStorageHost>,
    root: String,
    lock: Arc<WorkspaceSyncLocks>,
}

/// A local estimate from received file metadata; no file bodies are fetched.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WorkspaceDownloadSummary {
    pub requiresActivation: bool,
    pub downloadBytes: u64,
    pub fileCount: usize,
}

impl WorkspaceFileSyncStore {
    /// Runtime-local notification after received bytes are flushed and committed.
    /// The initial revision lets a late observer recheck a previously missing file.
    pub fn materializedFilesRevisionFlow(&self) -> crate::PreferencesDataStore::StateFlow<i64> {
        self.lock.materializedRevision.get_or_init(|| crate::PreferencesDataStore::StateFlow::new(0)).clone()
    }

    fn publishMaterialization(&self) {
        let revision = self.materializedFilesRevisionFlow();
        revision.set_value(revision.value().wrapping_add(1));
    }

    /// Serializes inventory owners separately from short filesystem mutations.
    pub fn new(host: Arc<dyn RuntimeStorageHost>, root: impl Into<String>) -> Self {
        let root = root.into();
        let mut locks = LOCKS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .expect("workspace lock registry poisoned");
        locks.retain(|(host, _, _)| host.strong_count() > 0);
        let lock = locks
            .iter()
            .find_map(|(other, otherRoot, lock)| {
                (otherRoot == &root
                    && other
                        .upgrade()
                        .is_some_and(|other| Arc::ptr_eq(&host, &other)))
                .then(|| lock.clone())
            })
            .unwrap_or_else(|| {
                let lock = Arc::new(WorkspaceSyncLocks::default());
                locks.push((Arc::downgrade(&host), root.clone(), lock.clone()));
                lock
            });
        Self { host, root, lock }
    }

    /// Identifies complete states owned by the managed workspace.
    pub fn owns(operation: &SyncOperation) -> bool {
        operation.domain == RUNTIME_FILE_SYNC_DOMAIN
            && Self::manages(&operation.entityId)
    }

    /// Shared roots use one scanner, policy evaluator and transport protocol.
    pub fn manages(path: &str) -> bool {
        MANAGED_FILE_ROOTS.iter().map(|(_, root)| root)
            .any(|root| path.starts_with(&format!("{root}/")))
    }

    /// Includes managed descendants and ancestors whose mutation can change managed files.
    pub fn affectedBy(path: &str) -> bool {
        Self::manages(path) || MANAGED_FILE_ROOTS.iter().map(|(_, root)| root)
            .any(|root| path == *root || root.starts_with(&format!("{path}/")))
    }

    /// Device-local subscriptions never travel with Space preferences or files.
    pub fn subscribedRoots(&self) -> Result<BTreeSet<String>, String> {
        let path = self.subscriptionsPath();
        if !self.host.exists(&path).map_err(|e| e.to_string())? { return Ok(BTreeSet::new()); }
        serde_json::from_slice(&self.host.readBytes(&path).map_err(|e| e.to_string())?)
            .map_err(|e| format!("Invalid workspace subscriptions: {e}"))
    }

    /// Enables subsequent automatic transfers for exactly these managed directories.
    pub fn subscribe(&self, roots: &[String]) -> Result<(), String> {
        for root in roots {
            validateFilePath(&format!("{root}/file"))?;
            if managedDirectory(&format!("{root}/file"))? != *root {
                return Err(format!("Invalid workspace subscription root: {root}"));
            }
        }
        let _mutation = self.lock.mutation.lock().map_err(|e| e.to_string())?;
        let mut enabled = self.subscribedRoots()?;
        let previous = enabled.len();
        enabled.extend(roots.iter().cloned());
        if enabled.len() != previous {
            self.host.writeBytesAtomically(&self.subscriptionsPath(),
                &serde_json::to_vec(&enabled).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            crate::SyncOperationStore::publishSyncMutation();
        }
        Ok(())
    }

    /// Metadata can arrive before the live file; callers need not inspect sync internals.
    pub fn downloadPending(&self, path: &str) -> Result<bool, String> {
        Ok(self.load()?.deferred.get(path).is_some_and(Option::is_some))
    }

    /// Estimates missing eligible blobs using the latest deferred states only.
    pub fn downloadSummary(&self, roots: &[String]) -> Result<WorkspaceDownloadSummary, String> {
        let enabled = self.subscribedRoots()?;
        let state = self.load()?;
        let mut result = WorkspaceDownloadSummary {
            requiresActivation: state.deferred.iter().any(|(path, snapshot)| snapshot.is_some()
                && managedDirectory(path).is_ok_and(|root| roots.contains(&root) && !enabled.contains(&root))),
            ..WorkspaceDownloadSummary::default()
        };
        let mut blobs = BTreeSet::new();
        for (_, snapshot) in self.plannedDownloads(Some(roots), false)? {
            result.fileCount += 1;
            if blobs.insert(snapshot.reference.contentHash.clone()) {
                result.downloadBytes = result.downloadBytes.saturating_add(snapshot.reference.size.max(0) as u64);
            }
        }
        Ok(result)
    }

    /// Opening a chat opts small downloads into the existing durable sync path.
    /// Larger downloads remain inactive until the caller confirms explicitly.
    pub fn prepareDownload(&self, roots: &[String]) -> Result<WorkspaceDownloadSummary, String> {
        let mut summary = self.downloadSummary(roots)?;
        if summary.requiresActivation
            && summary.downloadBytes < operit_util::RuntimeStorageLayout::CHAT_FILE_SYNC_AUTO_ACTIVATION_BYTES {
            self.subscribe(roots)?;
            summary.requiresActivation = false;
        }
        Ok(summary)
    }

    /// Counts deferred paths independently of the durable metadata receipt.
    pub fn pendingFileCount(&self, roots: &[String]) -> Result<usize, String> {
        let state = self.load()?;
        Ok(state.deferred.keys().filter(|path|
            managedDirectory(path).is_ok_and(|root| roots.contains(&root)))
            .count())
    }

    /// Captures only this chat's managed-file boundary. A global receipt also
    /// contains device-owned records that a target must never replicate.
    pub fn fileReceipt(&self, roots: &[String]) -> Result<crate::SyncOperationStore::SyncReceipt, String> {
        self.scan()?;
        let operations = self.operations().operationsSinceWithBudget(
            &crate::SyncOperationStore::SyncReceipt::default(), &[RUNTIME_FILE_SYNC_DOMAIN.into()],
            usize::MAX, usize::MAX, |operation| Self::owns(operation)
                && managedDirectory(&operation.entityId).is_ok_and(|root| roots.contains(&root)))
            .map_err(|e|e.to_string())?;
        let mut receipt = crate::SyncOperationStore::SyncReceipt::default();
        for operation in operations { receipt.observe(&operation.originDeviceId, operation.sequence); }
        Ok(receipt)
    }

    /// Scans only the managed root; mounted VFS directories are not consulted.
    pub fn scan(&self) -> Result<usize, String> {
        let _guard = self.lock.scan.lock().map_err(|e| e.to_string())?;
        self.scanUnlocked()
    }

    /// Publishes received bodies during receipt refresh without traversing local directories.
    pub fn materializeDeferred(&self) -> Result<(), String> {
        let _guard = self.lock.scan.lock().map_err(|e| e.to_string())?;
        let revision = self.lock.revision.load(Ordering::Acquire);
        let mut state = self.load()?;
        let dirty = {
            let _mutation = self.lock.mutation.lock().map_err(|e| e.to_string())?;
            if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(()); }
            self.recoverPending(&mut state)?;
            self.dirtyScopes()?
        };
        self.materializeDeferredUnlocked(&mut state, &dirty, revision, &mut ScanSkips::default())
    }

    /// Joining a Space makes old local operation logs unexportable. Retain local
    /// files, but inventory them again so files unique to this device are not stranded.
    pub fn prepareSpaceJoin(&self) -> Result<(), String> {
        let _guard = self.lock.scan.lock().map_err(|e| e.to_string())?;
        let _mutation = self.lock.mutation.lock().map_err(|e| e.to_string())?;
        let mut state = self.load()?;
        let pendingPath = state.pending.as_ref().map(|(path, _)| path.clone());
        self.recoverPending(&mut state)?;
        if let Some(path) = pendingPath.filter(|path| state.deferred.contains_key(path)) {
            return Err(format!("Cannot reset workspace inventory while a pending file is inaccessible: {path}"));
        }
        self.save(&ScanState::default())?;
        self.markDirty::<&str>(&[])
    }

    /// Durably requests discovery without putting a global scan on the write path.
    pub fn track<T>(&self, change: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        self.trackPaths::<T, &str>(&[], change)
    }

    /// Commits a rescan intent before writing; only unfinished remote writes require recovery.
    pub fn trackPaths<T, P: AsRef<str>>(&self, paths: &[P], change: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        for path in paths {
            let path = path.as_ref();
            if !Self::affectedBy(path) || path.split('/').any(|part| part.is_empty() || part == "." || part == ".." || part.contains(['\\', '\0'])) {
                return Err(format!("Not a managed mutation scope: {path}"));
            }
        }
        let _guard = self.lock.mutation.lock().map_err(|e| e.to_string())?;
        if !self.lock.recovered.load(Ordering::Acquire) {
            self.recoverPending(&mut self.load()?)?;
        }
        self.markDirty(paths)?;
        change()
    }

    /// Stores coalesced path scopes, not file contents or a second operation journal.
    fn markDirty<P: AsRef<str>>(&self, paths: &[P]) -> Result<(), String> {
        let mut dirty = self.dirtyScopes()?;
        let previous = dirty.clone();
        if paths.is_empty() { dirty.extend(MANAGED_FILE_ROOTS.iter().map(|(_, root)| root).map(|path| path.to_string())); }
        else { dirty.extend(paths.iter().map(|path| path.as_ref().to_string())); }
        let mut scopes = BTreeSet::new();
        for path in dirty {
            if !isSkipped(&path, &scopes) { scopes.insert(path); }
        }
        if scopes != previous {
            self.host.writeBytesAtomically(&self.dirtyPath(), &serde_json::to_vec(&scopes).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        }
        self.lock.revision.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }

    /// Retains pending local discovery across process restarts and failed mutations.
    fn dirtyScopes(&self) -> Result<BTreeSet<String>, String> {
        if !self.host.exists(&self.dirtyPath()).map_err(|e| e.to_string())? { return Ok(BTreeSet::new()); }
        serde_json::from_slice(&self.host.readBytes(&self.dirtyPath()).map_err(|e| e.to_string())?).map_err(|e| format!("Invalid workspace rescan intent: {e}"))
    }

    /// Keeps the small local rescan intent separate from the full observed inventory.
    fn dirtyPath(&self) -> String {
        format!("{}/workspace_dirty.json", self.root)
    }

    /// Returns the node-local inventory path.
    fn statePath(&self) -> String {
        format!("{}/workspace_inventory.json", self.root)
    }

    fn subscriptionsPath(&self) -> String {
        format!("{}/workspace_subscriptions.json", self.root)
    }
    /// Opens the shared file/blob carrier.
    fn files(&self) -> RuntimeFileSyncStore {
        RuntimeFileSyncStore::new(self.host.clone(), self.root.clone())
    }
    /// Opens the shared immutable operation journal.
    fn operations(&self) -> SyncOperationStore {
        SyncOperationStore::new(self.host.clone(), self.root.clone())
    }

    /// Reads the local inventory and any unfinished remote write.
    fn load(&self) -> Result<ScanState, String> {
        if !self.host.exists(&self.statePath()).map_err(|e| e.to_string())? { return Ok(ScanState::default()); }
        serde_json::from_slice(&self.host.readBytes(&self.statePath()).map_err(|e| e.to_string())?)
            .map_err(|e| format!("Invalid workspace inventory: {e}"))
    }

    /// Publishes an inventory or recovery intent atomically.
    fn save(&self, state: &ScanState) -> Result<(), String> {
        self.host.writeBytesAtomically(&self.statePath(), &serde_json::to_vec(state).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
    }

    /// Checkpoints single-file recovery while batching page-wide inventory writes.
    fn saveProgress(&self, state: &ScanState, checkpoint: bool) -> Result<(), String> {
        if checkpoint { self.save(state) } else { Ok(()) }
    }

    /// Traverses accessible files and retains prior inventory beneath permission failures.
    fn scanUnlocked(&self) -> Result<usize, String> {
        let revision = self.lock.revision.load(Ordering::Acquire);
        let mut state = self.load()?;
        let dirty = {
            let _mutation = self.lock.mutation.lock().map_err(|e| e.to_string())?;
            if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(0); }
            self.recoverPending(&mut state)?;
            self.dirtyScopes()?
        };
        let mut changes = 0;
        // Incompatible names are outside sync scope, including old recovery state.
        let previousCounts = (state.files.len(), state.references.len(), state.deferred.len());
        state.files.retain(|path, _| FileUtils::isPortableFilePath(path));
        state.references.retain(|path, _| FileUtils::isPortableFilePath(path));
        state.deferred.retain(|path, _| FileUtils::isPortableFilePath(path));
        if previousCounts != (state.files.len(), state.references.len(), state.deferred.len()) { self.save(&state)?; }
        let mut skipped = ScanSkips::default();
        self.materializeDeferredUnlocked(&mut state, &dirty, revision, &mut skipped)?;
        let mut current = Inventory::new();
        let mut large = Inventory::new();
        let mut subscriptions = self.subscribedRoots()?;
        for (_, root) in MANAGED_FILE_ROOTS {
            let Some(exists) = self.scanRead(self.host.exists(root), root, &mut skipped)? else { continue; };
            if !exists {
                if state.files.keys().any(|path| path.starts_with(&format!("{root}/"))) {
                    return Err(format!("Managed root {root} is unavailable; refusing mass deletions"));
                }
                continue;
            }
            let Some(entries) = self.scanRead(self.host.list(root), root, &mut skipped)? else { continue; };
            for entry in entries {
                if !entry.isDirectory || !FileUtils::isPortableFilePath(&entry.path) { continue; }
                let Some((policy, mut rules)) = self.scanPolicy(
                    FileSyncPolicy::loadForScan(self.host.as_ref(), &entry.path).and_then(|policy| {
                        let rules = policy.rulesForScan(self.host.as_ref(), &entry.path)?;
                        Ok((policy, rules))
                    }), &entry.path,
                ) else {
                    skipped.unresolved.insert(entry.path.clone());
                    skipped.paths.insert(entry.path);
                    continue;
                };
                let mut candidates = Inventory::new();
                self.collect(&entry.path, &entry.path, &policy, &mut rules, &mut candidates, &mut skipped)?;
                // Locally authored files and existing offline copies retain automatic
                // sync. Merely preparing .operit/sync.json while reading chat metadata
                // must never opt a remote workspace into downloading its contents.
                if !subscriptions.contains(&entry.path)
                    && !state.deferred.range(format!("{}/", entry.path)..).next()
                        .is_some_and(|(path, _)| path.starts_with(&format!("{}/", entry.path)))
                    && candidates.keys().any(|path| !isControl(&entry.path, path)) {
                    self.subscribe(&[entry.path.clone()])?;
                    subscriptions.insert(entry.path.clone());
                }
                let mut total = 0u64;
                for (path, stamp) in candidates {
                    let control = isControl(&entry.path, &path);
                    let reference = path.ends_with(REFERENCE_SUFFIX);
                    let size = u64::try_from(stamp.size).map_err(|_| format!("Invalid file size: {path}"))?;
                    if control || reference || (size <= policy.maxFileBytes && size <= policy.maxTotalBytes.saturating_sub(total)) {
                        if !control && !reference { total += size; }
                        current.insert(path, stamp);
                    } else { large.insert(path, stamp); }
                }
            }
        }
        // Sidecars are small synchronized files. The large original stays on its source node.
        for (path, stamp) in &large {
            let _mutation = self.lock.mutation.lock().map_err(|e| e.to_string())?;
            if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(changes); }
            if isSkipped(path, &skipped.paths) { continue; }
            let sidecar = format!("{path}{REFERENCE_SUFFIX}");
            if !FileUtils::isPortableFilePath(&sidecar) { skipped.paths.insert(path.clone()); continue; }
            // A formerly small file exceeding the limit is no longer uploaded,
            // but changing a limit must not erase the peer's existing copy.
            let Some(referenceStamp) = self.scanRead(self.captureReference(path, stamp, state.references.get(path), current.get(&sidecar)), path, &mut skipped)? else {
                skipped.paths.insert(sidecar);
                continue;
            };
            current.insert(sidecar, referenceStamp);
        }
        for path in state.references.keys().filter(|path| !large.contains_key(*path)) {
            let _mutation = self.lock.mutation.lock().map_err(|e| e.to_string())?;
            if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(changes); }
            if isSkipped(path, &skipped.paths) { continue; }
            let sidecar = format!("{path}{REFERENCE_SUFFIX}");
            let Some(removed) = self.scanRead(self.removeLocalReference(path), path, &mut skipped)? else {
                skipped.paths.insert(sidecar);
                continue;
            };
            if removed { current.remove(&sidecar); }
        }
        let files = self.files();
        for (path, stamp) in &current {
            let _mutation = self.lock.mutation.lock().map_err(|e| e.to_string())?;
            if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(changes); }
            if isSkipped(path, &skipped.paths) { continue; }
            // Opening an old chat may seed a default policy before its remote
            // policy body arrives. That placeholder must not replace the source
            // policy or become an authored sync operation.
            if isControl(&managedDirectory(path)?, path) && state.deferred.contains_key(path)
                && !state.files.contains_key(path) && !isSkipped(path, &dirty) { continue; }
            let localDeferred = state.deferred.contains_key(path) && isSkipped(path, &dirty);
            if state.files.get(path) != Some(stamp) || localDeferred {
                let root = managedDirectory(path)?;
                let Some(policy) = self.scanPolicy(FileSyncPolicy::loadForScan(self.host.as_ref(), &root), &root) else {
                    skipped.unresolved.insert(root.clone());
                    skipped.paths.insert(root);
                    continue;
                };
                let limit = if path.ends_with(REFERENCE_SUFFIX) || isControl(&root, path) { MAX_POLICY_BYTES } else { usize::try_from(policy.maxFileBytes).unwrap_or(usize::MAX) };
                let Some(bytes) = self.scanRead(readLimitedForScan(self.host.as_ref(), path, limit), path, &mut skipped)? else { continue; };
                let Some(modifiedAt) = self.scanRead(self.host.modifiedAt(path), path, &mut skipped)? else { continue; };
                if bytes.len() as i64 != stamp.size || Some(modifiedAt) != stamp.modifiedAt {
                    skipped.unresolved.insert(path.clone());
                    skipped.paths.insert(path.clone());
                    continue;
                }
                // A verified file can replace an old directory, or a new child can
                // replace an old file. Publish those tombstones before the upsert.
                let replaced: Vec<_> = state.files.keys().filter(|previous|
                    previous.starts_with(&format!("{path}/")) || path.starts_with(&format!("{previous}/"))
                ).cloned().collect();
                for previous in replaced {
                    files.recordDeletion(&previous)?;
                    state.files.remove(&previous);
                    changes += 1;
                }
                files.recordSnapshot(path, Some(&bytes), false)?;
                state.deferred.remove(path);
                changes += 1;
            }
        }
        preserveSkipped(&mut large, &state.references, &skipped.paths);
        skipped.paths.extend(large.keys().cloned());
        preserveSkipped(&mut current, &state.files, &skipped.paths);
        // Only a file previously materialized on this device can disappear
        // locally. A deferred remote manifest is never evidence of deletion.
        let deleted = state.files.keys()
            .filter(|path| !current.contains_key(*path)).cloned().collect::<BTreeSet<_>>();
        for path in deleted {
            let _mutation = self.lock.mutation.lock().map_err(|e| e.to_string())?;
            if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(changes); }
            if isSkipped(&path, &skipped.paths) { continue; }
            let Some(exists) = self.scanRead(self.host.exists(&path), &path, &mut skipped)? else {
                if let Some(stamp) = state.files.get(&path) { current.insert(path.clone(), stamp.clone()); }
                continue;
            };
            if exists {
                if let Some(stamp) = state.files.get(&path) { current.insert(path.clone(), stamp.clone()); }
                skipped.unresolved.insert(path);
                continue;
            }
            if state.deferred.contains_key(&path) && !self.accepts(&path, None)? { continue; }
            files.recordDeletion(&path)?;
            state.deferred.remove(&path);
            changes += 1;
        }
        let inventoryChanged = state.files != current || !dirty.is_empty();
        state.files = current;
        let referencesChanged = state.references != large;
        state.references = large;
        if inventoryChanged || referencesChanged { self.save(&state)?; }
        let _mutation = self.lock.mutation.lock().map_err(|e| e.to_string())?;
        if self.lock.revision.load(Ordering::Acquire) == revision && !dirty.is_empty() {
            // Errors retain only overlapping intent. Ignored and oversized files are settled.
            let mut remaining = BTreeSet::new();
            for path in &skipped.unresolved {
                if isSkipped(path, &dirty) { remaining.insert(path.clone()); }
                else { remaining.extend(dirty.range(format!("{path}/")..format!("{path}0")).cloned()); }
            }
            if remaining.is_empty() { self.host.delete(&self.dirtyPath(), false).map_err(|e| e.to_string())?; }
            else { self.host.writeBytesAtomically(&self.dirtyPath(), &serde_json::to_vec(&remaining).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?; }
        }
        Ok(changes)
    }

    /// Reuses received-file recovery and policy checks in scanning and receipt refresh.
    fn materializeDeferredUnlocked(&self, state: &mut ScanState, dirty: &BTreeSet<String>, revision: u64, skipped: &mut ScanSkips) -> Result<(), String> {
        let mut subscriptions = None;
        for (path, next) in state.deferred.clone() {
            if !FileUtils::isPortableFilePath(&path) || isSkipped(&path, dirty) { continue; }
            let _mutation = self.lock.mutation.lock().map_err(|e| e.to_string())?;
            if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(()); }
            // Keep consent local to this batch; later batches see concurrent subscriptions.
            if subscriptions.is_none() {
                subscriptions = self.scanRead(self.subscribedRoots().map_err(HostError::new), &path, skipped)?;
            }
            let Some(subscriptions) = &subscriptions else { continue; };
            if !subscriptions.contains(&managedDirectory(&path)?) { continue; }
            if self.scanRead(self.acceptsPolicyForScan(&path, next.as_ref(), Some(state)), &path, skipped)?.unwrap_or(false) {
                if let Some(snapshot) = &next {
                    if !self.files().hasBlob(&snapshot.reference)? { continue; }
                }
                let content = next.as_ref().map(|s| self.files().readBlob(&s.reference)).transpose()?;
                state.deferred.remove(&path);
                state.pending = Some((path.clone(), next));
                self.lock.recovered.store(false, Ordering::Release);
                self.save(state)?;
                self.finishPending(state, content.as_deref(), true)?;
                self.lock.recovered.store(true, Ordering::Release);
                if state.deferred.contains_key(&path) { skipped.paths.insert(path); }
            }
        }
        Ok(())
    }

    /// A bad policy is local to its tree. Never interpret uncertainty as deletion.
    fn scanPolicy<T>(&self, result: HostResult<T>, path: &str) -> Option<T> {
        match result {
            Ok(policy) => Some(policy),
            Err(error) => {
                operit_util::AppLogger::AppLogger::w("WorkspaceFileSyncStore",
                    &format!("Skipping workspace sync policy for {path}; retaining prior sync state: {error}"));
                None
            }
        }
    }

    /// Retains prior inventory when access is denied or a file disappears during scanning.
    fn scanRead<T>(&self, result: HostResult<T>, path: &str, skipped: &mut ScanSkips) -> Result<Option<T>, String> {
        operit_host_api::FileScan::read(result, |error| {
            skipped.unresolved.insert(path.to_string());
            skipped.paths.insert(path.to_string());
            operit_util::AppLogger::AppLogger::w("WorkspaceFileSyncStore",
                &format!("Skipping inaccessible workspace path {path}; retaining prior sync state: {error}"));
        }).map_err(|error| format!("Workspace path {path}: {error}"))
    }

    /// Updates a large-file locator while preserving typed access failures.
    fn captureReference(&self, path: &str, stamp: &FileStamp, previous: Option<&FileStamp>, observed: Option<&FileStamp>) -> HostResult<FileStamp> {
        let sidecar = format!("{path}{REFERENCE_SUFFIX}");
        let missing = !self.host.exists(&sidecar)?;
        if previous != Some(stamp) || missing || observed.is_none() {
            let reference = FileReference::new(self.host.clone(), managedVfsPath(path).map_err(HostError::new)?, path.rsplit('/').next().unwrap().into(), stamp.size, stamp.modifiedAt).map_err(HostError::new)?;
            let bytes = reference.bytes().map_err(HostError::new)?;
            if !missing {
                let old: FileReference = serde_json::from_slice(&readLimitedForScan(self.host.as_ref(), &sidecar, MAX_POLICY_BYTES)?).map_err(|_| HostError::new(format!("Reference path is occupied: {sidecar}")))?;
                if old.format != "operit_file_reference" || old.version != 1 || old.path != reference.path { return Err(HostError::new(format!("Reference path is occupied: {sidecar}"))); }
            }
            self.host.writeBytesAtomically(&sidecar, &bytes)?;
            return Ok(FileStamp { size: bytes.len() as i64, modifiedAt: Some(self.host.modifiedAt(&sidecar)?) });
        }
        Ok(observed.expect("existing locator was collected").clone())
    }

    /// Removes an obsolete local locator without losing access errors or replacing user files.
    fn removeLocalReference(&self, path: &str) -> HostResult<bool> {
        let sidecar = format!("{path}{REFERENCE_SUFFIX}");
        if !self.host.exists(&sidecar)? { return Ok(false); }
        let bytes = readLimitedForScan(self.host.as_ref(), &sidecar, MAX_POLICY_BYTES)?;
        if let Ok(reference) = serde_json::from_slice::<FileReference>(&bytes) {
            let local = crate::CoreNodeIdentityStore::CoreNodeIdentityStore::new(self.host.clone()).identity().map_err(HostError::new)?.nodeId;
            if reference.nodeId == local && reference.path == managedVfsPath(path).map_err(HostError::new)? {
                self.host.delete(&sidecar, false)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Traverses each accessible subtree with its own inherited ignore rules.
    fn collect(&self, root: &str, directory: &str, policy: &FileSyncPolicy, rules: &mut Vec<ignore::gitignore::Gitignore>, files: &mut Inventory, skipped: &mut ScanSkips) -> Result<(), String> {
        let Some(entries) = self.scanRead(self.host.list(directory), directory, skipped)? else { return Ok(()); };
        let previous = rules.len();
        if directory != root && policy.ignoreFiles.iter().any(|p| p == ".gitignore") {
            let Some(rule) = self.scanRead(readIgnoreForScan(self.host.as_ref(), &format!("{directory}/.gitignore")), directory, skipped)? else { return Ok(()); };
            if let Some(rule) = rule { rules.push(rule); }
        }
        for entry in entries {
            if !FileUtils::isPortableFilePath(&entry.path) { continue; }
            validatePath(&entry.path)?;
            entry.path.strip_prefix(&format!("{directory}/")).ok_or_else(|| format!("Managed entry escaped directory: {}", entry.path))?;
            if isSkipped(&entry.path, &skipped.paths) { continue; }
            if !isControl(root, &entry.path) && ignored(rules, &entry.path, entry.isDirectory) { skipped.paths.insert(entry.path); continue; }
            if entry.isDirectory { self.collect(root, &entry.path, policy, rules, files, skipped)?; }
            else {
                let Some(modifiedAt) = self.scanRead(self.host.modifiedAt(&entry.path), &entry.path, skipped)? else { continue; };
                files.insert(entry.path, FileStamp { size: entry.size, modifiedAt: Some(modifiedAt) });
            }
        }
        rules.truncate(previous);
        Ok(())
    }

    /// Serializes conflict decisions with scans and app writes. Incoming changes update
    /// the inventory so the scanner never republishes them as fresh local edits.
    pub fn applyOperation(&self, operation: &SyncOperation, bootstrap: bool) -> Result<bool, String> {
        let applied = self.materializeOperation(operation, bootstrap)?;
        self.operations().appendOperation(operation).map_err(|e| e.to_string())?;
        if !FileUtils::isPortableFilePath(&operation.entityId) {
            self.operations().ignoreFileOperations(&operation.domain, &operation.entityId).map_err(|e| e.to_string())?;
        }
        Ok(applied)
    }

    /// Materialize without advancing the vector clock ahead of the application's batch.
    pub fn materializeOperation(&self, operation: &SyncOperation, bootstrap: bool) -> Result<bool, String> {
        Ok(self.materializeOperations(&[operation], bootstrap)?[0])
    }

    /// Excludes non-portable paths before validation and records only materialized versions.
    pub fn materializeOperations(&self, batch: &[&SyncOperation], bootstrap: bool) -> Result<Vec<bool>, String> {
        self.materializeOutcomes(batch, bootstrap)?.into_iter().collect()
    }

    /// Scans and commits one page, retaining an independent result for every file.
    pub fn materializeOutcomes(&self, batch: &[&SyncOperation], bootstrap: bool) -> Result<Vec<Result<bool, String>>, String> {
        if batch.is_empty() { return Ok(Vec::new()); }
        for operation in batch {
            if !Self::owns(operation) || operation.entityType != "file" { return Err("Invalid workspace operation".into()); }
            if FileUtils::isPortableFilePath(&operation.entityId) { validateFilePath(&operation.entityId)?; }
        }
        // Repeated paths preserve their original ordered conflict and policy decisions.
        let mut paths = std::collections::BTreeSet::new();
        if batch.iter().any(|op| !paths.insert(&op.entityId)) {
            return Ok(batch.iter().map(|op| self.materializeOperation(op, bootstrap)).collect());
        }
        self.scan()?;
        let _guard = self.lock.scan.lock().map_err(|e| e.to_string())?;
        let _mutation = self.lock.mutation.lock().map_err(|e| e.to_string())?;
        self.requireDiscoveredWrites(batch.iter().map(|operation| operation.entityId.as_str()))?;
        let operations = self.operations();
        let mut state = self.load()?;
        let mut decisions = Vec::new();
        for operation in batch {
            let apply = FileUtils::isPortableFilePath(&operation.entityId)
                && (bootstrap || operations.shouldApplyOperation(operation).map_err(|e| e.to_string())?);
            if apply {
                // Validate payloads before publishing any multi-file recovery intent.
                if operation.operation == "upsert" {
                    serde_json::from_value::<RuntimeFileSnapshot>(operation.payload.clone()).map_err(|e|e.to_string())?;
                } else if operation.operation != "delete" { return Err("Unsupported managed file operation".into()); }
                state.pendingBatch.push((*operation).clone());
            }
            decisions.push(apply);
        }
        let mut outcomes = BTreeMap::new();
        if !state.pendingBatch.is_empty() {
            self.lock.recovered.store(false, Ordering::Release);
            self.save(&state)?;
            outcomes = self.finishBatch(&mut state, bootstrap)?;
            self.lock.recovered.store(true, Ordering::Release);
        }
        Ok(batch.iter().zip(decisions).map(|(operation, apply)| {
            if apply { outcomes.remove(&operation.opId).ok_or("Workspace batch lost its operation")?.map(|()| true) }
            else { Ok(false) }
        }).collect())
    }

    /// One durable intent covers the page; recovery replays it before any local scan.
    fn finishBatch(&self, state: &mut ScanState, bootstrap: bool) -> Result<BTreeMap<String, Result<(), String>>, String> {
        let mut outcomes = BTreeMap::new();
        let mut retry = Vec::new();
        let mut applied = Vec::new();
        for operation in state.pendingBatch.clone() {
            if !FileUtils::isPortableFilePath(&operation.entityId) { continue; }
            match self.applyToState(state, &operation.entityId, &operation.operation, operation.payload.clone(), false) {
                Ok(()) => { outcomes.insert(operation.opId.clone(), Ok(())); applied.push(operation); },
                Err(error) => {
                    // Missing blobs have not touched the destination and stay in the journal.
                    outcomes.insert(operation.opId.clone(), Err(error));
                    if state.pending.is_some() { retry.push(operation); }
                }
            }
            state.pending = None;
        }
        let indexed = applied.iter().filter(|op| !state.deferred.contains_key(&op.entityId))
            .map(|op| RuntimeFileSyncStore::requiredBlob(op).map(|reference| (op.entityId.as_str(), reference)))
            .collect::<Result<Vec<_>, _>>()?;
        // The durable batch intent remains on disk if any file or directory flush fails.
        self.host.flushFiles(&indexed.iter().filter(|(_, reference)| reference.is_some())
            .map(|(path, _)| *path).collect::<Vec<_>>()).map_err(|e| e.to_string())?;
        self.files().indexMaterializedFiles(&indexed.iter().map(|(path, reference)| (*path, reference.as_ref())).collect::<Vec<_>>())?;
        if bootstrap { self.operations().recordBootstrapAppliedOperations(&applied) }
        else { self.operations().recordAppliedOperations(&applied) }.map_err(|e|e.to_string())?;
        state.pendingBatch = retry;
        self.save(state)?;
        if indexed.iter().any(|(_, reference)| reference.is_some()) { self.publishMaterialization(); }
        Ok(outcomes)
    }

    /// Low-level file materialization used by RuntimeFileSyncStore callers.
    pub fn apply(
        &self,
        path: &str,
        operation: &str,
        payload: serde_json::Value,
    ) -> Result<(), String> {
        validateFilePath(path)?;
        self.scan()?;
        let _guard = self.lock.scan.lock().map_err(|e| e.to_string())?;
        let _mutation = self.lock.mutation.lock().map_err(|e| e.to_string())?;
        self.requireDiscoveredWrites(std::iter::once(path))?;
        self.applyUnlocked(path, operation, payload)
    }

    /// A concurrent local edit must be journaled before any remote conflict decision.
    fn requireDiscoveredWrites<'a>(&self, paths: impl Iterator<Item = &'a str>) -> Result<(), String> {
        let dirty = self.dirtyScopes()?;
        for path in paths {
            let root = managedDirectory(path)?;
            if isSkipped(&root, &dirty) || dirty.range(format!("{root}/")..format!("{root}0")).next().is_some() {
                return Err(format!("Workspace changed during synchronization; local discovery is pending: {root}"));
            }
        }
        Ok(())
    }

    /// Saves a complete recovery intent before materializing the incoming state.
    fn applyUnlocked(&self, path: &str, operation: &str, payload: serde_json::Value) -> Result<(), String> {
        self.lock.recovered.store(false, Ordering::Release);
        self.applyToState(&mut self.load()?, path, operation, payload, true)?;
        self.lock.recovered.store(true, Ordering::Release);
        Ok(())
    }

    /// Applies one incoming state using the current page's inventory and policy limits.
    fn applyToState(&self, state: &mut ScanState, path: &str, operation: &str, payload: serde_json::Value, checkpoint: bool) -> Result<(), String> {
        if !FileUtils::isPortableFilePath(path) { return Ok(()); }
        let next: Option<RuntimeFileSnapshot> = match operation {
            "upsert" => Some(serde_json::from_value(payload).map_err(|e| e.to_string())?),
            "delete" => None,
            other => return Err(format!("Unsupported managed file operation: {other}")),
        };
        if !self.scanRead(self.acceptsForScan(path, next.as_ref(), Some(state)), path, &mut ScanSkips::default())?.unwrap_or(false) {
            state.deferred.insert(path.to_string(), next);
            return self.saveProgress(state, checkpoint);
        }
        if self.scanRead(self.checkDestination(path), path, &mut ScanSkips::default())?.is_none() {
            state.deferred.insert(path.to_string(), next);
            return self.saveProgress(state, checkpoint);
        }
        state.deferred.remove(path);
        // Managed bodies are requested from syncClock after metadata is durable.
        // A missing blob is pending content, not a failed metadata transaction.
        if let Some(snapshot) = &next {
            if !self.files().hasBlob(&snapshot.reference)? {
                state.deferred.insert(path.to_string(), next);
                return self.saveProgress(state, checkpoint);
            }
        }
        let content = next.as_ref().map(|snapshot: &RuntimeFileSnapshot| self.files().readBlob(&snapshot.reference)).transpose()?;
        state.pending = Some((path.to_string(), next));
        self.saveProgress(state, checkpoint)?;
        self.finishPending(state, content.as_deref(), checkpoint)
    }

    /// Policy decisions precede content transfer as well as materialization.
    pub fn wantsBlob(&self, operation: &SyncOperation) -> Result<bool, String> {
        if !FileUtils::isPortableFilePath(&operation.entityId) { return Ok(false); }
        let snapshot = if operation.operation == "upsert" { Some(serde_json::from_value::<RuntimeFileSnapshot>(operation.payload.clone()).map_err(|e| e.to_string())?) } else { None };
        self.accepts(&operation.entityId, snapshot.as_ref())
    }

    /// Files deferred by a policy become eligible for transfer when it changes.
    pub fn deferredBlobs(&self) -> Result<Vec<crate::RuntimeFileSyncStore::RuntimeFileSyncReference>, String> {
        Ok(self.plannedDownloads(None, true)?.into_iter().map(|(_, snapshot)| snapshot.reference).collect())
    }

    /// Reserve each accepted file's size while planning a batch so thousands of
    /// individually small files cannot bypass the receiving root's total budget.
    fn plannedDownloads(&self, roots: Option<&[String]>, subscribedOnly: bool) -> Result<Vec<(String, RuntimeFileSnapshot)>, String> {
        let enabled = self.subscribedRoots()?;
        let mut state = self.load()?;
        let mut result = Vec::new();
        for (path, snapshot) in state.deferred.clone() {
            let Some(snapshot) = snapshot else { continue; };
            let root = managedDirectory(&path)?;
            if roots.is_some_and(|roots| !roots.contains(&root)) || subscribedOnly && !enabled.contains(&root) { continue; }
            // Apply the source's policy before requesting the rest of that root.
            let policyPath = format!("{root}/{POLICY_PATH}");
            if subscribedOnly && path != policyPath {
                if let Some(Some(policy)) = state.deferred.get(&policyPath) {
                    if !self.files().hasBlob(&policy.reference)? { continue; }
                }
            }
            if !self.acceptsPolicyForScan(&path, Some(&snapshot), Some(&state)).map_err(|e| e.to_string())? { continue; }
            state.files.insert(path.clone(), FileStamp { size: snapshot.reference.size, modifiedAt: snapshot.modifiedAt });
            if !self.files().hasBlob(&snapshot.reference)? { result.push((path, snapshot)); }
        }
        Ok(result)
    }

    pub(crate) fn captureLimit(&self, path: &str) -> Result<Option<usize>, String> {
        if !FileUtils::isPortableFilePath(path) { return Ok(None); }
        let state = self.load()?;
        // A remote state intentionally held without its body is not a local
        // deletion when rebuilding the transaction journal.
        if state.references.contains_key(path) || state.deferred.contains_key(path) { return Ok(None); }
        let root = managedDirectory(path)?;
        let policy = FileSyncPolicy::load(self.host.as_ref(), &root)?;
        if !policy.includes(self.host.as_ref(), &root, path, false)? { return Ok(None); }
        Ok(Some(if isControl(&root, path) || path.ends_with(REFERENCE_SUFFIX) { MAX_POLICY_BYTES } else { usize::try_from(policy.maxFileBytes.min(policy.maxTotalBytes)).unwrap_or(usize::MAX) }))
    }

    /// Leaves inaccessible incoming files deferred until their permissions permit access.
    fn accepts(&self, path: &str, snapshot: Option<&RuntimeFileSnapshot>) -> Result<bool, String> {
        Ok(self.scanRead(self.acceptsForScan(path, snapshot, None), path, &mut ScanSkips::default())?.is_some_and(|accepted| accepted))
    }

    /// Evaluates incoming policy limits while retaining typed errors from local rules.
    fn acceptsForScan(&self, path: &str, snapshot: Option<&RuntimeFileSnapshot>, state: Option<&ScanState>) -> HostResult<bool> {
        let root = managedDirectory(path).map_err(HostError::new)?;
        if !self.subscribedRoots().map_err(HostError::new)?.contains(&root) { return Ok(false); }
        self.acceptsPolicyForScan(path, snapshot, state)
    }

    fn acceptsPolicyForScan(&self, path: &str, snapshot: Option<&RuntimeFileSnapshot>, state: Option<&ScanState>) -> HostResult<bool> {
        if !FileUtils::isPortableFilePath(path) { return Ok(false); }
        let root = managedDirectory(path).map_err(HostError::new)?;
        let Some(policy) = self.scanPolicy(FileSyncPolicy::loadForScan(self.host.as_ref(), &root), &root) else { return Ok(false); };
        if self.scanPolicy(policy.includesForScan(self.host.as_ref(), &root, path, false), path) != Some(true) {
            return Ok(false);
        }
        let control = isControl(&root, path) || path.ends_with(REFERENCE_SUFFIX);
        let limit = if control { MAX_POLICY_BYTES as u64 } else { policy.maxFileBytes };
        let Some(snapshot) = snapshot else { return Ok(true); };
        if snapshot.reference.size < 0 || snapshot.reference.size as u64 > limit { return Ok(false); }
        if control { return Ok(true); }
        let mut total = snapshot.reference.size as u64;
        let loaded;
        let state = match state { Some(state) => state, None => { loaded = self.load().map_err(HostError::new)?; &loaded } };
        for (other, stamp) in &state.files {
            if other != path && !state.references.contains_key(other) && other.starts_with(&format!("{root}/"))
                && !isControl(&root, other) && !other.ends_with(REFERENCE_SUFFIX) {
                match self.scanPolicy(policy.includesForScan(self.host.as_ref(), &root, other, false), other) {
                    Some(true) => total = total.saturating_add(stamp.size.max(0) as u64),
                    Some(false) => {}
                    None => return Ok(false),
                }
            }
        }
        Ok(total <= policy.maxTotalBytes)
    }

    /// Completes an interrupted incoming write before any scan can publish local changes.
    fn recoverPending(&self, state: &mut ScanState) -> Result<(), String> {
        self.lock.recovered.store(false, Ordering::Release);
        if !state.pendingBatch.is_empty() {
            let errors = self.finishBatch(state, false)?.into_values().filter_map(Result::err).collect::<Vec<_>>();
            if !errors.is_empty() { return Err(errors.join("; ")); }
        }
        if state.pending.as_ref().is_some_and(|(path, _)| !FileUtils::isPortableFilePath(path)) {
            state.pending = None;
            self.save(state)?;
        }
        let content = match &state.pending {
            Some((_, Some(snapshot))) => Some(self.files().readBlob(&snapshot.reference)?),
            _ => None,
        };
        self.finishPending(state, content.as_deref(), true)?;
        self.lock.recovered.store(true, Ordering::Release);
        Ok(())
    }

    /// Publishes already verified bytes and commits the corresponding metadata inventory.
    fn finishPending(&self, state: &mut ScanState, content: Option<&[u8]>, checkpoint: bool) -> Result<(), String> {
        let Some((path, next)) = state.pending.clone() else {
            return Ok(());
        };
        let Some(stamp) = self.scanRead(self.writePending(&path, next.as_ref(), content, checkpoint), &path, &mut ScanSkips::default())? else {
            state.deferred.insert(path, next);
            state.pending = None;
            return self.saveProgress(state, checkpoint);
        };
        match stamp {
            Some(stamp) => { state.files.insert(path.clone(), stamp); }
            None => {
                state.files.remove(&path);
                self.removeEmptyParents(&path)?;
            }
        }
        if checkpoint { self.files().indexMaterializedFile(&path, next.as_ref().map(|snapshot| &snapshot.reference))?; }
        state.pending = None;
        self.saveProgress(state, checkpoint)?;
        if checkpoint && next.is_some() { self.publishMaterialization(); }
        Ok(())
    }

    /// Materializes one pending file while keeping permission failures recoverable.
    fn writePending(&self, path: &str, next: Option<&RuntimeFileSnapshot>, content: Option<&[u8]>, checkpoint: bool) -> HostResult<Option<FileStamp>> {
        validateFilePath(path).map_err(HostError::new)?;
        self.checkDestination(path)?;
        match next {
            Some(reference) => {
                self.host.writeBytes(path, content.ok_or_else(|| HostError::new("Missing verified workspace file bytes"))?)?;
                if let Some(modifiedAt) = reference.modifiedAt {
                    self.host.setModifiedAt(path, modifiedAt)?;
                }
                if checkpoint { self.host.flushFile(path)?; }
                let modifiedAt = Some(self.host.modifiedAt(path)?);
                Ok(Some(FileStamp { size: reference.reference.size, modifiedAt }))
            }
            None => {
                if self.host.exists(path)? {
                    self.host.delete(path, false)?;
                }
                Ok(None)
            }
        }
    }

    /// Removes empty descendants after tombstones, keeping the workspace root.
    fn removeEmptyParents(&self, path: &str) -> Result<(), String> {
        let root = managedDirectory(path)?;
        let mut parent = path.rsplit_once('/').map(|(parent, _)| parent);
        while let Some(directory) = parent {
            if directory == root
                || !self.host.exists(directory).map_err(|e| e.to_string())?
                || !self.host.list(directory).map_err(|e| e.to_string())?.is_empty() { break; }
            // Never recurse: hidden links or newly-created files keep the directory intact.
            if self.host.delete(directory, false).is_err() {
                break;
            }
            parent = directory.rsplit_once('/').map(|(parent, _)| parent);
        }
        Ok(())
    }

    /// Rejects links and type conflicts at every existing destination component.
    fn checkDestination(&self, path: &str) -> HostResult<()> {
        let parts: Vec<_> = path.split('/').collect();
        let mut parent = parts[0].to_string();
        for (index, part) in parts.iter().enumerate().skip(1) {
            let child = format!("{parent}/{part}");
            let entry = self.host.list(&parent)?.into_iter().find(|entry| entry.path == child);
            match entry {
                Some(entry) if entry.isDirectory == (index + 1 < parts.len()) => {}
                Some(_) => return Err(HostError::new(format!("Workspace file/directory conflict: {child}"))),
                None if self.host.exists(&child)? => {
                    return Err(HostError::new(format!(
                        "Workspace synchronization will not follow a link: {child}"
                    )))
                }
                None => return Ok(()),
            }
            parent = child;
        }
        Ok(())
    }
}

/// Matches an inaccessible or excluded path together with all of its descendants.
fn isSkipped(path: &str, skipped: &BTreeSet<String>) -> bool {
    let mut current = path;
    loop {
        if skipped.contains(current) { return true; }
        let Some((parent, _)) = current.rsplit_once('/') else { return false; };
        current = parent;
    }
}

/// Retains only the previous observations of paths that could not be scanned safely.
fn preserveSkipped(current: &mut Inventory, previous: &Inventory, skipped: &BTreeSet<String>) {
    current.retain(|path, _| !isSkipped(path, skipped));
    for (path, stamp) in previous {
        if isSkipped(path, skipped) { current.insert(path.clone(), stamp.clone()); }
    }
}

/// Returns the stable app-managed directory owning one file.
pub fn managedDirectory(path: &str) -> Result<String, String> {
    for (_, root) in MANAGED_FILE_ROOTS {
        if let Some(relative) = path.strip_prefix(&format!("{root}/")) {
            let name = relative.split('/').next().filter(|s| !s.is_empty()).ok_or("Missing managed directory")?;
            return Ok(format!("{root}/{name}"));
        }
    }
    Err(format!("Not a managed file path: {path}"))
}
pub fn managedVfsPath(path: &str) -> Result<String, String> {
    MANAGED_FILE_ROOTS.iter().find_map(|(vfs, storage)| path.strip_prefix(&format!("{storage}/"))
        .map(|relative| operit_vfs::VfsPath::joinVfsPath(vfs, relative)))
        .unwrap_or_else(|| Err("Not a managed VFS file".into()))
}

fn validatePath(path: &str) -> Result<(), String> {
    if !WorkspaceFileSyncStore::manages(path) || path.split('/').any(|p| p.is_empty() || p == "." || p == ".." || p.contains(['\\', '\0'])) || runtimeStorageOwnership(path)? != RuntimeStorageOwnership::Space {
        return Err(format!("Not a managed shared path: {path}"));
    }
    Ok(())
}
fn validateFilePath(path: &str) -> Result<(), String> {
    validatePath(path)?;
    if managedDirectory(path)? == path { return Err("Managed file must belong to a directory".into()); }
    Ok(())
}
