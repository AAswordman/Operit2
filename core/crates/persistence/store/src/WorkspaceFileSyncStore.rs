//! Replicates managed workspace files using the existing file/blob protocol.
//! External mounts are never traversed. The durable inventory detects edits made
//! by terminals/editors and deletions made while the application was stopped.
#![allow(non_snake_case)]

use ignore::gitignore::Gitignore;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Weak};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use operit_util::FileUtils::FileUtils;
use operit_host_api::{HostError, HostResult, RuntimeStorageHost};
use operit_util::RuntimeStorageLayout::{runtimeStorageOwnership, RuntimeStorageOwnership, MANAGED_FILE_ROOTS};
use crate::ChatOutputStore::ChatOutputStore;
use crate::repository::ChatHistoryManager::MOSS_CHAT_ID;
use operit_util::RuntimeStorageLayout::RUNTIME_CHAT_OUTPUTS_DIR_PATH;

const INPUTS: &str = ".operit/attachments";

fn output_root(root: &str) -> bool {
    root.strip_prefix(RUNTIME_CHAT_OUTPUTS_DIR_PATH).is_some_and(|rest| rest.starts_with('/'))
}

/// An input-only subscription still needs the source's policy before any body.
fn selected(path: &str, root: &str, contains: impl Fn(&str) -> bool) -> bool {
    contains(root) || (output_root(root)
        && (path.starts_with(&format!("{root}/{INPUTS}/")) || isControl(root, path))
        && contains(&format!("{root}/{INPUTS}")))
}

fn requested(roots: &[String], path: &str) -> bool {
    managedDirectory(path).is_ok_and(|root| selected(path, &root, |key| roots.iter().any(|r| r == key)))
}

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
    scan: Arc<tokio::sync::Mutex<ScanSchedule>>,
    inventoryVersion: AtomicU64,
    opened: arc_swap::ArcSwap<BTreeSet<String>>,
    revision: AtomicU64,
    recovered: AtomicBool,
    materializedRevision: arc_swap::ArcSwapOption<crate::PreferencesDataStore::MutableStateFlow<i64>>,
}
#[derive(Default)]
struct ScanSchedule {
    subscribedCursor: String,
    localCursor: String,
    nextLocalCheck: i64,
}

enum ScanScope<'a> {
    All,
    Requested(&'a BTreeSet<String>),
    Background(&'a mut ScanSchedule),
}

impl ScanSchedule {
    /// Select one idle root in stable order, even as subscriptions change between ticks.
    fn rotate(roots: &BTreeSet<String>, cursor: &mut String) -> Option<String> {
        let next = roots.iter().find(|root| root.as_str() > cursor.as_str()).or_else(|| roots.first())?;
        cursor.clone_from(next);
        Some(next.clone())
    }

    /// Check active and dirty roots first. Rotate idle subscriptions independently
    /// of the low-frequency search for locally created, unsubscribed files.
    fn select(&mut self, local: BTreeSet<String>, subscribed: &BTreeSet<String>, opened: &BTreeSet<String>,
        dirty: &BTreeSet<String>) -> BTreeSet<String> {
        let mut selected = BTreeSet::new();
        let mut idle = BTreeSet::new();
        let mut unsubscribed = BTreeSet::new();
        for root in local {
            if opened.contains(&root) || isSkipped(&root, dirty)
                || dirty.range(format!("{root}/")..format!("{root}0")).next().is_some() {
                selected.insert(root);
            } else if subscribed.contains(&root) {
                idle.insert(root);
            } else {
                unsubscribed.insert(root);
            }
        }
        if let Some(root) = Self::rotate(&idle, &mut self.subscribedCursor) { selected.insert(root); }
        let now = operit_host_api::TimeUtils::currentTimeMillis();
        if now >= self.nextLocalCheck {
            if let Some(root) = Self::rotate(&unsubscribed, &mut self.localCursor) {
                selected.insert(root);
                if unsubscribed.last() == Some(&self.localCursor) {
                    self.nextLocalCheck = now.saturating_add(60_000);
                }
            }
        }
        selected
    }
}

type WorkspaceLocks = Vec<(Weak<dyn RuntimeStorageHost>, String, Arc<WorkspaceSyncLocks>)>;
static LOCKS: arc_swap::ArcSwapOption<WorkspaceLocks> = arc_swap::ArcSwapOption::const_empty();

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

/// Storage observations shared only by one scan, download plan or incoming page.
#[derive(Default)]
struct WorkspacePolicyBatch {
    subscriptions: Option<BTreeSet<String>>,
    policies: BTreeMap<String, Option<WorkspacePolicy>>,
}

struct WorkspacePolicy {
    policy: FileSyncPolicy,
    nestedIgnores: bool,
    rules: Option<HostResult<Vec<Gitignore>>>,
    nested: BTreeMap<String, HostResult<Option<Gitignore>>>,
    usedBytes: Option<u128>,
}

impl WorkspacePolicy {
    /// Keeps root rules lazy so control files can arrive even if an ignore file is invalid.
    fn new(policy: FileSyncPolicy) -> Self {
        Self {
            nestedIgnores: policy.ignoreFiles.iter().any(|name| name == ".gitignore"),
            policy,
            rules: None,
            nested: BTreeMap::new(),
            usedBytes: None,
        }
    }

    /// Loads the configured root rules at most once in the batch.
    fn rules(&mut self, host: &dyn RuntimeStorageHost, root: &str) -> HostResult<&[Gitignore]> {
        self.rules.get_or_insert_with(|| self.policy.rulesForScan(host, root))
            .as_deref().map_err(|error| error.clone())
    }

    /// Shares both present and missing nested rules among files and the local scanner.
    fn nestedRule(&mut self, host: &dyn RuntimeStorageHost, directory: &str) -> HostResult<Option<&Gitignore>> {
        self.nested.entry(directory.to_string())
            .or_insert_with(|| readIgnoreForScan(host, &format!("{directory}/.gitignore")))
            .as_ref().map(Option::as_ref).map_err(|error| error.clone())
    }

    /// Applies rules in the same root-to-leaf order as FileSyncPolicy::includesForScan.
    fn includes(&mut self, host: &dyn RuntimeStorageHost, root: &str, path: &str) -> HostResult<bool> {
        if isControl(root, path) { return Ok(true); }
        let mut excluded = ignored(self.rules(host, root)?, path, false);
        if self.nestedIgnores {
            let relative = path.strip_prefix(root).and_then(|rest| rest.strip_prefix('/'))
                .ok_or_else(|| HostError::new("Sync path escaped its root"))?;
            let mut end = root.len();
            for part in relative.rsplit_once('/').into_iter().flat_map(|(parent, _)| parent.split('/')) {
                end += 1 + part.len();
                if let Some(rule) = self.nestedRule(host, &path[..end])? {
                    let matched = rule.matched_path_or_any_parents(path, false);
                    if matched.is_ignore() { excluded = true; }
                    if matched.is_whitelist() { excluded = false; }
                }
            }
        }
        Ok(!excluded)
    }
}

impl WorkspacePolicyBatch {
    /// Reads durable consent once; a new batch observes newly enabled roots.
    fn subscriptions(&mut self, store: &WorkspaceFileSyncStore) -> Result<&BTreeSet<String>, String> {
        Ok(match &mut self.subscriptions {
            Some(roots) => roots,
            slot @ None => slot.insert(store.subscribedRoots()?),
        })
    }

    /// Loads each managed workspace's policy once per batch, including invalid policies.
    fn policy(&mut self, store: &WorkspaceFileSyncStore, root: &str) -> Option<&mut WorkspacePolicy> {
        self.policies.entry(root.to_string()).or_insert_with(|| {
            store.scanPolicy(FileSyncPolicy::loadForScan(store.host.as_ref(), root), root).map(WorkspacePolicy::new)
        }).as_mut()
    }

    /// Drops observations before an incoming write can change a rule or its path type.
    fn invalidateRules(&mut self, path: &str) {
        let path = path.to_uppercase();
        let overlaps = |rule: &str| {
            path == rule || path.strip_prefix(rule).is_some_and(|rest| rest.starts_with('/'))
                || rule.strip_prefix(&path).is_some_and(|rest| rest.starts_with('/'))
        };
        self.policies.retain(|root, policy| {
            let root = root.to_uppercase();
            let Some(relative) = path.strip_prefix(root.as_str()).and_then(|rest| rest.strip_prefix('/')) else { return true; };
            !overlaps(&format!("{root}/{}", POLICY_PATH.to_uppercase()))
                && !policy.as_ref().is_some_and(|current| {
                    (current.nestedIgnores && relative.split('/').any(|part| part == ".GITIGNORE"))
                        || current.policy.ignoreFiles.iter().any(|name| overlaps(&format!("{root}/{}", name.to_uppercase())))
                })
        });
    }

    /// Adjusts an initialized budget after an accepted file changes the inventory.
    fn recordSize(&mut self, path: &str, state: &ScanState, size: Option<i64>) -> Result<(), String> {
        let root = managedDirectory(path)?;
        if isControl(&root, path) || path.ends_with(REFERENCE_SUFFIX) || state.references.contains_key(path) { return Ok(()); }
        if let Some(used) = self.policies.get_mut(&root).and_then(Option::as_mut).and_then(|policy| policy.usedBytes.as_mut()) {
            let previous = state.files.get(path).map_or(0, |stamp| stamp.size.max(0) as u128);
            *used = *used - previous + size.unwrap_or(0).max(0) as u128;
        }
        Ok(())
    }
}

/// A private inventory snapshot. No file lock survives a directory batch.
#[derive(Default)]
pub struct WorkspaceScan {
    version: u64,
    revision: u64,
    state: ScanState,
    dirty: BTreeSet<String>,
    skipped: ScanSkips,
    batch: WorkspacePolicyBatch,
    roots: Vec<String>,
    directories: Vec<(String, usize)>,
    rules: Vec<Gitignore>,
    candidates: Inventory,
    current: Inventory,
    large: Inventory,
    newSubscriptions: Vec<String>,
}

#[derive(Clone)]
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

/// An admitted batch may move to a Host worker before starting its file operations.
pub struct WorkspaceReservation {
    store: WorkspaceFileSyncStore,
    schedule: tokio::sync::OwnedMutexGuard<ScanSchedule>,
}

/// Release the inventory before dispatching thread-local commit notifications.
pub struct WorkspaceInventory {
    store: WorkspaceFileSyncStore,
    schedule: tokio::sync::OwnedMutexGuard<ScanSchedule>,
    _notices: crate::SyncOperationStore::CommitNotices,
}

impl std::ops::Deref for WorkspaceInventory {
    type Target = WorkspaceFileSyncStore;

    /// Use the same host and revision counters for the entire inventory change.
    fn deref(&self) -> &Self::Target { &self.store }
}

impl WorkspaceReservation {
    /// Start notification collection on the thread performing this batch.
    pub fn begin(self) -> WorkspaceInventory {
        WorkspaceInventory { store: self.store, schedule: self.schedule,
            _notices: crate::SyncOperationStore::CommitNotices::begin() }
    }
}

impl WorkspaceFileSyncStore {
    /// Wait for inventory ownership without occupying a Host worker.
    pub async fn reserveInventory(&self) -> WorkspaceReservation {
        WorkspaceReservation { store: self.clone(), schedule: self.lock.scan.clone().lock_owned().await }
    }

    /// Begin a synchronous inventory change on the current executor thread.
    pub async fn inventory(&self) -> WorkspaceInventory {
        self.reserveInventory().await.begin()
    }

    /// Runtime-local notification after received bytes are flushed and committed.
    /// The initial revision lets a late observer recheck a previously missing file.
    pub fn discoveryRevision(&self) -> u64 { self.lock.revision.load(Ordering::Acquire) }

    pub fn materializedFilesRevisionFlow(&self) -> crate::PreferencesDataStore::StateFlow<i64> {
        self.materializationRevision().asStateFlow()
    }

    /// Shares the revision publisher across instances for the same workspace store.
    fn materializationRevision(&self) -> crate::PreferencesDataStore::MutableStateFlow<i64> {
        let slot = &self.lock.materializedRevision;
        if let Some(existing) = slot.load().as_deref() {
            return existing.clone();
        }
        let flow = crate::PreferencesDataStore::MutableStateFlow::new(0);
        let previous = slot.compare_and_swap(&None::<Arc<_>>, Some(Arc::new(flow.clone())));
        match previous.as_deref() {
            Some(existing) => existing.clone(),
            None => flow,
        }
    }

    fn publishMaterialization(&self) {
        let flow = self.materializationRevision();
        crate::SyncOperationStore::afterCommit(move || flow.update(|revision| *revision = revision.wrapping_add(1)));
    }

    /// Serializes inventory owners separately from short filesystem mutations.
    pub fn new(host: Arc<dyn RuntimeStorageHost>, root: impl Into<String>) -> Self {
        let root = root.into();
        let weak = Arc::downgrade(&host);
        let find = |locks: &WorkspaceLocks| {
            locks.iter().find_map(|(other, otherRoot, lock)| {
                (otherRoot == &root && Weak::ptr_eq(other, &weak)).then(|| lock.clone())
            })
        };
        if let Some(lock) = LOCKS.load().as_deref().and_then(find) {
            return Self { host, root, lock };
        }
        let lock = Arc::new(WorkspaceSyncLocks::default());
        let previous = LOCKS.rcu(|current| {
            if current.as_deref().and_then(find).is_some() {
                return current.clone();
            }
            let mut locks = current.as_deref().cloned().unwrap_or_default();
            locks.retain(|(host, _, _)| host.strong_count() > 0);
            locks.push((weak.clone(), root.clone(), lock.clone()));
            Some(Arc::new(locks))
        });
        let lock = match previous.as_deref().and_then(find) {
            Some(existing) => existing,
            None => lock,
        };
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

    // Old subscriptions carry no provenance. Treat every existing entry as
    // consent. Only entries written by automatic discovery can be narrowed.
    fn automaticOutputsPath(&self) -> String {
        format!("{}/workspace_auto_outputs.json", self.root)
    }

    fn readRoots(&self, path: &str) -> Result<BTreeSet<String>, String> {
        if !self.host.exists(path).map_err(|e| e.to_string())? { return Ok(BTreeSet::new()); }
        serde_json::from_slice(&self.host.readBytes(path).map_err(|e| e.to_string())?)
            .map_err(|e| format!("Invalid workspace subscriptions: {e}"))
    }

    /// Apply the actual binding, including when it arrived after discovery.
    /// Never infer a chat's identity from a timestamp or a directory name.
    pub fn automaticRoots(&self, roots: &[String]) -> Result<Vec<String>, String> {
        let explicit = self.readRoots(&self.subscriptionsPath())?;
        self.outputScopes(roots.to_vec(), &explicit)
    }

    fn outputScopes(&self, mut roots: Vec<String>, explicit: &BTreeSet<String>) -> Result<Vec<String>, String> {
        if roots.iter().any(|root| output_root(root) && !explicit.contains(root)) {
            if let Some(directory) = ChatOutputStore::new(self.host.clone()).directory(MOSS_CHAT_ID)? {
                let output = ChatOutputStore::storagePath(&directory)?;
                if !explicit.contains(&output) {
                    for root in &mut roots {
                        if *root == output { *root = format!("{output}/{INPUTS}"); }
                    }
                }
            }
        }
        Ok(roots)
    }

    pub fn subscribedRoots(&self) -> Result<BTreeSet<String>, String> {
        let mut enabled = self.readRoots(&self.subscriptionsPath())?;
        let auto = self.readRoots(&self.automaticOutputsPath())?;
        let pending = auto.difference(&enabled).cloned().collect::<Vec<_>>();
        let scopes = self.outputScopes(pending, &enabled)?;
        enabled.extend(scopes);
        Ok(enabled)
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
                && managedDirectory(path).is_ok_and(|root| requested(roots, path) && !selected(path, &root, |key| enabled.contains(key)))),
            ..WorkspaceDownloadSummary::default()
        };
        let mut blobs = BTreeSet::new();
        for (_, snapshot) in self.plannedDownloads(state, &enabled, Some(roots), false)? {
            result.fileCount += 1;
            if blobs.insert(snapshot.reference.contentHash.clone()) {
                result.downloadBytes = result.downloadBytes.saturating_add(snapshot.reference.size.max(0) as u64);
            }
        }
        Ok(result)
    }

    /// Counts deferred paths independently of the durable metadata receipt.
    pub fn pendingFileCount(&self, roots: &[String]) -> Result<usize, String> {
        let state = self.load()?;
        Ok(state.deferred.keys().filter(|path|
            requested(roots, path))
            .count())
    }

}

impl WorkspaceInventory {
    /// Opening a chat opts small downloads into the existing durable sync path.
    /// Larger downloads remain inactive until the caller confirms explicitly.
    pub fn prepareDownload(&self, roots: &[String]) -> Result<WorkspaceDownloadSummary, String> {
        let mut summary = self.downloadSummary(&self.automaticRoots(roots)?)?;
        // Opening a chat prioritizes its local files without granting download consent.
        self.lock.opened.store(Arc::new(roots.iter().cloned().collect()));
        if summary.requiresActivation
            && summary.downloadBytes < operit_util::RuntimeStorageLayout::CHAT_FILE_SYNC_AUTO_ACTIVATION_BYTES {
            self.subscribeAutomatically(roots)?;
            summary.requiresActivation = false;
        }
        Ok(summary)
    }

    /// Explicit consent always covers the entire root, including Moss outputs.
    pub fn subscribe(&self, roots: &[String]) -> Result<(), String> {
        self.addSubscriptions(roots, false)
    }

    pub fn subscribeAutomatically(&self, roots: &[String]) -> Result<(), String> {
        self.addSubscriptions(roots, true)
    }

    fn addSubscriptions(&self, roots: &[String], automatic: bool) -> Result<(), String> {
        for root in roots {
            validateFilePath(&format!("{root}/file"))?;
            if managedDirectory(&format!("{root}/file"))? != *root {
                return Err(format!("Invalid workspace subscription root: {root}"));
            }
        }
        for outputs in [false, true] {
            let mut additions = roots.iter().filter(|r| (automatic && output_root(r)) == outputs).peekable();
            if additions.peek().is_none() { continue; }
            let path = if outputs { self.automaticOutputsPath() } else { self.subscriptionsPath() };
            let mut enabled = self.readRoots(&path)?;
            let previous = enabled.len();
            enabled.extend(additions.cloned());
            if enabled.len() != previous {
                self.host.writeBytesAtomically(&path,
                    &serde_json::to_vec(&enabled).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
                crate::SyncOperationStore::publishSyncMutation();
            }
        }
        Ok(())
    }

    /// Captures only this chat's managed-file boundary. A global receipt also
    /// contains device-owned records that a target must never replicate.
    pub fn fileReceipt(&self, roots: &[String]) -> Result<crate::SyncOperationStore::SyncReceipt, String> {
        self.scanScope(ScanScope::Requested(&roots.iter().cloned().collect()))?;
        let operations = self.operations().operationsSinceWithBudget(
            &crate::SyncOperationStore::SyncReceipt::default(), &[RUNTIME_FILE_SYNC_DOMAIN.into()],
            usize::MAX, usize::MAX, |operation| WorkspaceFileSyncStore::owns(operation)
                && requested(roots, &operation.entityId))
            .map_err(|e|e.to_string())?;
        let mut receipt = crate::SyncOperationStore::SyncReceipt::default();
        for operation in operations { receipt.observe(&operation.originDeviceId, operation.sequence); }
        Ok(receipt)
    }

    /// Scans only the managed root; mounted VFS directories are not consulted.
    pub fn scan(&self) -> Result<usize, String> {
        self.scanScope(ScanScope::All)
    }

    /// Finish discovery for just the roots used by a handoff or incoming operation.
    fn scanScope(&self, scope: ScanScope<'_>) -> Result<usize, String> {
        let Some(mut scan) = self.prepareScan(scope)? else { return Ok(0); };
        while !self.discoverBatch(&mut scan)? {}
        self.commitScan(scan)
    }

    /// Advance one background discovery turn. A concurrent write invalidates
    /// the snapshot before it can publish stale operations or deletions.
    pub fn scanBatch(&mut self, pending: &mut Option<WorkspaceScan>) -> Result<Option<usize>, String> {
        self.advanceScan(pending, false)
    }

    /// A periodic pass only visits roots with local demand or a scheduled check.
    pub fn scanDueBatch(&mut self, pending: &mut Option<WorkspaceScan>) -> Result<Option<usize>, String> {
        self.advanceScan(pending, true)
    }

    /// Freeze the selection until this inventory commits or is invalidated.
    fn advanceScan(&mut self, pending: &mut Option<WorkspaceScan>, background: bool) -> Result<Option<usize>, String> {
        if pending.is_none() {
            let scope = if background { ScanScope::Background(&mut self.schedule) } else { ScanScope::All };
            *pending = self.store.prepareScan(scope)?;
        }
        if let Some(scan) = pending.as_mut() {
            if !self.discoverBatch(scan)? { return Ok(None); }
        }
        let external = self.files().reconcileExternalEdits()?;
        let Some(scan) = pending.take() else { return Ok(Some(external)); };
        if self.lock.inventoryVersion.load(Ordering::Acquire) != scan.version
            || self.lock.revision.load(Ordering::Acquire) != scan.revision {
            return Ok(Some(external));
        }
        self.commitScan(scan).map(|changes| Some(changes + external))
    }

    /// Publishes received bodies during receipt refresh without traversing local directories.
    pub fn materializeDeferred(&self) -> Result<(), String> {
        let revision = self.lock.revision.load(Ordering::Acquire);
        let mut state = self.load()?;
        let dirty = {
            if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(()); }
            self.recoverPending(&mut state)?;
            self.dirtyScopes()?
        };
        self.materializeDeferredUnlocked(&mut state, &dirty, revision, &mut ScanSkips::default(), &mut WorkspacePolicyBatch::default())
    }

    /// Joining a Space makes old local operation logs unexportable. Retain local
    /// files, but inventory them again so files unique to this device are not stranded.
    pub fn prepareSpaceJoin(&self) -> Result<(), String> {
        let mut state = self.load()?;
        let pendingPath = state.pending.as_ref().map(|(path, _)| path.clone());
        self.recoverPending(&mut state)?;
        if let Some(path) = pendingPath.filter(|path| state.deferred.contains_key(path)) {
            return Err(format!("Cannot reset workspace inventory while a pending file is inaccessible: {path}"));
        }
        self.save(&ScanState::default())?;
        self.markDirty::<&str>(&[])
    }

    /// Rebuild managed file history under the same admission as incoming pages.
    pub fn resetTransactions(&self) -> Result<usize, String> {
        self.files().resetTransactions(self)
    }

    /// Durably requests discovery without putting a global scan on the write path.
    pub fn track<T>(&self, change: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        self.trackPaths::<T, &str>(&[], change)
    }

    /// Commits a rescan intent before writing; only unfinished remote writes require recovery.
    pub fn trackPaths<T, P: AsRef<str>>(&self, paths: &[P], change: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        for path in paths {
            let path = path.as_ref();
            if !WorkspaceFileSyncStore::affectedBy(path) || path.split('/').any(|part| part.is_empty() || part == "." || part == ".." || part.contains(['\\', '\0'])) {
                return Err(format!("Not a managed mutation scope: {path}"));
            }
        }
        if !self.lock.recovered.load(Ordering::Acquire) {
            self.recoverPending(&mut self.load()?)?;
        }
        self.markDirty(paths)?;
        change()
    }

}

impl WorkspaceFileSyncStore {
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
        self.host.writeBytesAtomically(&self.statePath(), &serde_json::to_vec(state).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        self.lock.inventoryVersion.fetch_add(1, Ordering::Release);
        Ok(())
    }

    /// Checkpoints single-file recovery while batching page-wide inventory writes.
    fn saveProgress(&self, state: &ScanState, checkpoint: bool) -> Result<(), String> {
        if checkpoint { self.save(state) } else { Ok(()) }
    }

    /// Recover unfinished writes before taking the inventory snapshot.
    fn prepareScan(&self, scope: ScanScope<'_>) -> Result<Option<WorkspaceScan>, String> {
        let revision = self.lock.revision.load(Ordering::Acquire);
        let mut state = self.load()?;
        let dirty = {
            if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(None); }
            self.recoverPending(&mut state)?;
            self.dirtyScopes()?
        };
        let opened = self.lock.opened.load_full();
        // Incompatible names are outside sync scope, including old recovery state.
        let previousCounts = (state.files.len(), state.references.len(), state.deferred.len());
        state.files.retain(|path, _| FileUtils::isPortableFilePath(path));
        state.references.retain(|path, _| FileUtils::isPortableFilePath(path));
        state.deferred.retain(|path, _| FileUtils::isPortableFilePath(path));
        if previousCounts != (state.files.len(), state.references.len(), state.deferred.len()) { self.save(&state)?; }
        let mut skipped = ScanSkips::default();
        let mut batch = WorkspacePolicyBatch::default();
        self.materializeDeferredUnlocked(&mut state, &dirty, revision, &mut skipped, &mut batch)?;
        let subscribed = batch.subscriptions(self)?;
        let mut roots = Vec::new();
        for (_, root) in MANAGED_FILE_ROOTS {
            if let ScanScope::Requested(requested) = &scope {
                if !requested.iter().any(|path| path.starts_with(&format!("{root}/"))) { continue; }
            }
            let Some(exists) = self.scanRead(self.host.exists(root), root, &mut skipped)? else { continue; };
            if !exists {
                if state.files.keys().any(|path| path.starts_with(&format!("{root}/"))) {
                    return Err(format!("Managed root {root} is unavailable; refusing mass deletions"));
                }
                continue;
            }
            let Some(entries) = self.scanRead(self.host.list(root), root, &mut skipped)? else { continue; };
            roots.extend(entries.into_iter().filter(|entry| entry.isDirectory && FileUtils::isPortableFilePath(&entry.path))
                .map(|entry| entry.path));
        }
        if !matches!(scope, ScanScope::All) {
            // Previously observed roots may have disappeared. Keep them eligible for
            // discovery, but never interpret an unselected root as a deletion.
            let mut known = BTreeSet::new();
            for path in state.files.keys().chain(state.references.keys()) {
                known.insert(managedDirectory(path)?);
            }
            let selected = match scope {
                ScanScope::Background(schedule) => {
                    let mut local = known.clone();
                    local.extend(roots.iter().cloned());
                    schedule.select(local, subscribed, &opened, &dirty)
                }
                ScanScope::Requested(requested) => {
                    // Split an ancestor-wide intent into the roots still awaiting discovery.
                    for path in &dirty {
                        if isSkipped(path, requested) { continue; }
                        if requested.iter().any(|root| root.starts_with(&format!("{path}/"))) {
                            skipped.unresolved.extend(known.iter().chain(&roots).filter(|root|
                                !requested.contains(*root) && root.starts_with(&format!("{path}/"))).cloned());
                            skipped.unresolved.extend(MANAGED_FILE_ROOTS.iter().filter_map(|(_, parent)|
                                (parent.starts_with(&format!("{path}/")) && !requested.iter().any(|root|
                                    root.starts_with(&format!("{parent}/")))).then(|| parent.to_string())));
                        } else {
                            skipped.unresolved.insert(path.clone());
                        }
                    }
                    requested.clone()
                }
                ScanScope::All => unreachable!(),
            };
            skipped.paths.extend(known.difference(&selected).cloned());
            roots.retain(|root| selected.contains(root));
            roots.sort_by_key(|root| !opened.contains(root));
        }
        roots.reverse();
        Ok(Some(WorkspaceScan {
            version: self.lock.inventoryVersion.load(Ordering::Acquire), revision, state, dirty, skipped, batch, roots,
            ..WorkspaceScan::default()
        }))
    }

    /// Walk depth first, retaining inherited ignore rules across scheduler turns.
    fn discoverBatch(&self, scan: &mut WorkspaceScan) -> Result<bool, String> {
        let WorkspaceScan { roots, directories, batch, skipped, state, candidates, rules,
            newSubscriptions, current, large, .. } = scan;
        for _ in 0..16 {
            let Some(root) = roots.last() else { return Ok(true); };
            let subscribed = batch.subscriptions(self)?.contains(root);
            let Some(policy) = batch.policy(self, root) else {
                skipped.unresolved.insert(root.clone());
                skipped.paths.insert(roots.pop().unwrap());
                continue;
            };
            if directories.is_empty() {
                let Some(base) = self.scanPolicy(policy.rules(self.host.as_ref(), root), root) else {
                    skipped.unresolved.insert(root.clone());
                    skipped.paths.insert(roots.pop().unwrap());
                    continue;
                };
                *rules = base.to_vec();
                directories.push((root.clone(), rules.len()));
            }
            let (directory, inherited) = directories.pop().unwrap();
            rules.truncate(inherited);
            self.collectDirectory(root, &directory, policy, rules, candidates, skipped, directories)?;
            if !directories.is_empty() { continue; }
            // Locally authored files and existing offline copies retain automatic
            // sync. Merely preparing .operit/sync.json while reading chat metadata
            // must never opt a remote workspace into downloading its contents.
            if !subscribed
                && !state.deferred.range(format!("{}/", root)..).next()
                    .is_some_and(|(path, _)| path.starts_with(&format!("{}/", root)))
                && candidates.keys().any(|path| !isControl(root, path)) {
                newSubscriptions.push(root.clone());
            }
            let mut total = 0u64;
            for (path, stamp) in std::mem::take(candidates) {
                let control = isControl(root, &path);
                let reference = path.ends_with(REFERENCE_SUFFIX);
                let size = u64::try_from(stamp.size).map_err(|_| format!("Invalid file size: {path}"))?;
                if control || reference || (size <= policy.policy.maxFileBytes && size <= policy.policy.maxTotalBytes.saturating_sub(total)) {
                    if !control && !reference { total += size; }
                    current.insert(path, stamp);
                } else { large.insert(path, stamp); }
            }
            roots.pop();
        }
        Ok(roots.is_empty())
    }

}

impl WorkspaceInventory {
    /// Publish only a complete inventory while serialized with remote materialization.
    fn commitScan(&self, scan: WorkspaceScan) -> Result<usize, String> {
        let WorkspaceScan { revision, mut state, dirty, mut skipped, mut batch,
            mut current, mut large, newSubscriptions, .. } = scan;
        let mut changes = 0;
        if !newSubscriptions.is_empty() { self.subscribeAutomatically(&newSubscriptions)?; }
        // Sidecars are small synchronized files. The large original stays on its source node.
        for (path, stamp) in &large {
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
                let Some(policy) = batch.policy(self, &root) else {
                    skipped.unresolved.insert(root.clone());
                    skipped.paths.insert(root);
                    continue;
                };
                let limit = if path.ends_with(REFERENCE_SUFFIX) || isControl(&root, path) { MAX_POLICY_BYTES } else { usize::try_from(policy.policy.maxFileBytes).unwrap_or(usize::MAX) };
                let Some(bytes) = self.scanRead(readLimitedForScan(self.host.as_ref(), path, limit), path, &mut skipped)? else { continue; };
                let Some(modifiedAt) = self.scanRead(self.host.modifiedAt(path), path, &mut skipped)? else { continue; };
                if bytes.len() as i64 != stamp.size || Some(modifiedAt) != stamp.modifiedAt {
                    skipped.unresolved.insert(path.clone());
                    skipped.paths.insert(path.clone());
                    continue;
                }
                // A verified file can replace an old directory, or a new child can
                // replace an old file. Publish those tombstones before the upsert.
                let mut replaced = BTreeSet::new();
                let mut ancestor = path.as_str();
                while let Some((parent, _)) = ancestor.rsplit_once('/') {
                    if state.files.contains_key(parent) { replaced.insert(parent.to_string()); }
                    ancestor = parent;
                }
                replaced.extend(state.files.range(format!("{path}/")..format!("{path}0")).map(|(child, _)| child.clone()));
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

}

impl WorkspaceFileSyncStore {
    /// Reuses received-file recovery and policy checks in scanning and receipt refresh.
    fn materializeDeferredUnlocked(&self, state: &mut ScanState, dirty: &BTreeSet<String>, revision: u64, skipped: &mut ScanSkips,
        batch: &mut WorkspacePolicyBatch) -> Result<(), String> {
        let files = self.files();
        let mut settled = Vec::new();
        for (path, next) in state.deferred.clone() {
            if !FileUtils::isPortableFilePath(&path) || isSkipped(&path, dirty) { continue; }
            if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(()); }
            let accepted = self.acceptsForScan(&path, next.as_ref(), Some(state), batch);
            if self.scanRead(accepted, &path, skipped)?.unwrap_or(false) {
                let Some(destination) = self.scanRead(self.checkDestination(&path), &path, skipped)? else { continue; };
                let content = match &next {
                    Some(snapshot) => {
                        let Some(content) = files.readAvailableBlob(&snapshot.reference)? else { continue; };
                        Some(content)
                    }
                    None if !destination && !state.files.contains_key(&path) => {
                        // The deferred tombstone has no body or observed file to recover.
                        batch.invalidateRules(&path);
                        self.removeEmptyParents(&path)?;
                        settled.push(path);
                        continue;
                    }
                    None => None,
                };
                state.deferred.remove(&path);
                state.pending = Some((path.clone(), next));
                self.lock.recovered.store(false, Ordering::Release);
                self.save(state)?;
                self.finishPending(state, content.as_deref(), destination, true, batch)?;
                self.lock.recovered.store(true, Ordering::Release);
                if state.deferred.contains_key(&path) { skipped.paths.insert(path); }
            }
        }
        if !settled.is_empty() {
            if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(()); }
            files.indexMaterializedFiles(&settled.iter().map(|path| (path.as_str(), None)).collect::<Vec<_>>())?;
            for path in settled { state.deferred.remove(&path); }
            self.save(state)?;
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

    /// Queue child directories with the depth of their inherited rules.
    fn collectDirectory(&self, root: &str, directory: &str, policy: &mut WorkspacePolicy, rules: &mut Vec<Gitignore>, files: &mut Inventory, skipped: &mut ScanSkips, directories: &mut Vec<(String, usize)>) -> Result<(), String> {
        let Some(entries) = self.scanRead(self.host.listForScan(directory), directory, skipped)? else { return Ok(()); };
        if directory != root && policy.nestedIgnores {
            let Some(rule) = self.scanRead(policy.nestedRule(self.host.as_ref(), directory), directory, skipped)? else { return Ok(()); };
            if let Some(rule) = rule { rules.push(rule.clone()); }
        }
        for (entry, modified) in entries {
            if !FileUtils::isPortableFilePath(&entry.path) { continue; }
            validatePath(&entry.path)?;
            entry.path.strip_prefix(&format!("{directory}/")).ok_or_else(|| format!("Managed entry escaped directory: {}", entry.path))?;
            if isSkipped(&entry.path, &skipped.paths) { continue; }
            if !isControl(root, &entry.path) && ignored(rules, &entry.path, entry.isDirectory) { skipped.paths.insert(entry.path); continue; }
            if entry.isDirectory { directories.push((entry.path, rules.len())); }
            else {
                let Some(modifiedAt) = self.scanRead(modified, &entry.path, skipped)? else { continue; };
                files.insert(entry.path, FileStamp { size: entry.size, modifiedAt: Some(modifiedAt) });
            }
        }
        Ok(())
    }

}

impl WorkspaceInventory {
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
            if !WorkspaceFileSyncStore::owns(operation) || operation.entityType != "file" { return Err("Invalid workspace operation".into()); }
            if FileUtils::isPortableFilePath(&operation.entityId) { validateFilePath(&operation.entityId)?; }
        }
        // Repeated paths preserve their original ordered conflict and policy decisions.
        let mut paths = BTreeSet::new();
        if batch.iter().any(|op| !paths.insert(&op.entityId)) {
            return Ok(batch.iter().map(|op| self.materializeOperation(op, bootstrap)).collect());
        }
        let roots = batch.iter().map(|op| managedDirectory(&op.entityId)).collect::<Result<BTreeSet<_>, _>>()?;
        self.scanScope(ScanScope::Requested(&roots))?;
        self.requireDiscoveredWrites(batch.iter().map(|operation| operation.entityId.as_str()))?;
        let mut state = self.load()?;
        let mut decisions = if bootstrap { vec![true; batch.len()] } else {
            self.operations().shouldApplyOperations(batch).map_err(|e| e.to_string())?
        };
        for (operation, apply) in batch.iter().zip(&mut decisions) {
            *apply &= FileUtils::isPortableFilePath(&operation.entityId);
            if *apply {
                // Validate payloads before publishing any multi-file recovery intent.
                if operation.operation == "upsert" {
                    serde_json::from_value::<RuntimeFileSnapshot>(operation.payload.clone()).map_err(|e|e.to_string())?;
                } else if operation.operation != "delete" { return Err("Unsupported managed file operation".into()); }
                state.pendingBatch.push((*operation).clone());
            }
        }
        let mut outcomes = BTreeMap::new();
        if !state.pendingBatch.is_empty() {
            self.lock.recovered.store(false, Ordering::Release);
            outcomes = self.finishBatch(&mut state, bootstrap, false)?;
            self.lock.recovered.store(state.pendingBatch.is_empty(), Ordering::Release);
        }
        Ok(batch.iter().zip(decisions).map(|(operation, apply)| {
            if apply { outcomes.remove(&operation.opId).ok_or("Workspace batch lost its operation")?.map(|()| true) }
            else { Ok(false) }
        }).collect())
    }
}

impl WorkspaceFileSyncStore {

    /// One durable intent covers the page; recovery replays it before any local scan.
    fn finishBatch(&self, state: &mut ScanState, bootstrap: bool, mut durable: bool) -> Result<BTreeMap<String, Result<(), String>>, String> {
        let mut outcomes = BTreeMap::new();
        let mut retry = Vec::new();
        let mut applied = Vec::new();
        let mut batch = WorkspacePolicyBatch::default();
        let mut checkpointError = None;
        for operation in state.pendingBatch.clone() {
            if !FileUtils::isPortableFilePath(&operation.entityId) { continue; }
            match self.applyToState(state, &operation.entityId, &operation.operation, operation.payload.clone(), false, &mut batch, |state| {
                if !durable {
                    if let Err(error) = self.save(state) {
                        checkpointError = Some(error.clone());
                        return Err(error);
                    }
                    durable = true;
                }
                Ok(())
            }) {
                Ok(()) => { outcomes.insert(operation.opId.clone(), Ok(())); applied.push(operation); },
                Err(error) => {
                    // Missing blobs have not touched the destination and stay in the journal.
                    outcomes.insert(operation.opId.clone(), Err(error));
                    if state.pending.is_some() { retry.push(operation); }
                }
            }
            if let Some(error) = checkpointError.take() { return Err(error); }
            state.pending = None;
        }
        let indexed = applied.iter().filter(|op| !state.deferred.contains_key(&op.entityId))
            .map(|op| RuntimeFileSyncStore::requiredBlob(op).map(|reference| (op.entityId.as_str(), reference)))
            .collect::<Result<Vec<_>, _>>()?;
        // The durable batch intent remains on disk if any file or directory flush fails.
        let written = indexed.iter().filter(|(_, reference)| reference.is_some())
            .map(|(path, _)| *path).collect::<Vec<_>>();
        if !written.is_empty() { self.host.flushFiles(&written).map_err(|e| e.to_string())?; }
        self.files().indexMaterializedFiles(&indexed.iter().map(|(path, reference)| {
            (*path, reference.as_ref().map(|reference| (reference, state.files[*path].modifiedAt)))
        }).collect::<Vec<_>>())?;
        state.pendingBatch = retry;
        // Metadata-only pages must make the deferred states durable before their versions.
        if !durable { self.save(state)?; }
        if bootstrap { self.operations().recordBootstrapAppliedOperations(&applied) }
        else { self.operations().recordAppliedOperations(&applied) }.map_err(|e|e.to_string())?;
        if durable { self.save(state)?; }
        if !written.is_empty() { self.publishMaterialization(); }
        Ok(outcomes)
    }

}

impl WorkspaceInventory {
    /// Low-level file materialization used by RuntimeFileSyncStore callers.
    pub fn apply(
        &self,
        path: &str,
        operation: &str,
        payload: serde_json::Value,
    ) -> Result<(), String> {
        validateFilePath(path)?;
        self.scanScope(ScanScope::Requested(&BTreeSet::from([managedDirectory(path)?])))?;
        self.requireDiscoveredWrites(std::iter::once(path))?;
        self.applyUnlocked(path, operation, payload)
    }
}

impl WorkspaceFileSyncStore {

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
        self.applyToState(&mut self.load()?, path, operation, payload, true, &mut WorkspacePolicyBatch::default(), |_| Ok(()))?;
        self.lock.recovered.store(true, Ordering::Release);
        Ok(())
    }

    /// Applies one incoming state using the current page's inventory and policy limits.
    fn applyToState(&self, state: &mut ScanState, path: &str, operation: &str, payload: serde_json::Value,
        checkpoint: bool, batch: &mut WorkspacePolicyBatch, checkpointBatch: impl FnOnce(&ScanState) -> Result<(), String>) -> Result<(), String> {
        if !FileUtils::isPortableFilePath(path) { return Ok(()); }
        let next: Option<RuntimeFileSnapshot> = match operation {
            "upsert" => Some(serde_json::from_value(payload).map_err(|e| e.to_string())?),
            "delete" => None,
            other => return Err(format!("Unsupported managed file operation: {other}")),
        };
        if !self.scanRead(self.acceptsForScan(path, next.as_ref(), Some(state), batch), path, &mut ScanSkips::default())?.unwrap_or(false) {
            state.deferred.insert(path.to_string(), next);
            return self.saveProgress(state, checkpoint);
        }
        let Some(destination) = self.scanRead(self.checkDestination(path), path, &mut ScanSkips::default())? else {
            state.deferred.insert(path.to_string(), next);
            return self.saveProgress(state, checkpoint);
        };
        // Metadata can commit before a missing body is transferred.
        let content = match &next {
            Some(snapshot) => {
                let Some(content) = self.files().readAvailableBlob(&snapshot.reference)? else {
                    state.deferred.insert(path.to_string(), next);
                    return self.saveProgress(state, checkpoint);
                };
                Some(content)
            }
            None => None,
        };
        if next.is_none() && !destination && !state.files.contains_key(path) {
            batch.invalidateRules(path);
            self.removeEmptyParents(path)?;
            state.deferred.remove(path);
            if checkpoint { self.files().indexMaterializedFiles(&[(path, None)])?; }
            return self.saveProgress(state, checkpoint);
        }
        // Persist the page with its original inventory before the first live mutation.
        checkpointBatch(state)?;
        state.deferred.remove(path);
        state.pending = Some((path.to_string(), next));
        self.saveProgress(state, checkpoint)?;
        self.finishPending(state, content.as_deref(), destination, checkpoint, batch)
    }

    /// Policy decisions precede content transfer as well as materialization.
    pub fn wantsBlob(&self, operation: &SyncOperation) -> Result<bool, String> {
        if !FileUtils::isPortableFilePath(&operation.entityId) { return Ok(false); }
        let snapshot = if operation.operation == "upsert" { Some(serde_json::from_value::<RuntimeFileSnapshot>(operation.payload.clone()).map_err(|e| e.to_string())?) } else { None };
        self.accepts(&operation.entityId, snapshot.as_ref())
    }

    /// Files deferred by a policy become eligible for transfer when it changes.
    pub fn deferredBlobs(&self) -> Result<Vec<crate::RuntimeFileSyncStore::RuntimeFileSyncReference>, String> {
        let enabled = self.subscribedRoots()?;
        Ok(self.plannedDownloads(self.load()?, &enabled, None, true)?.into_iter().map(|(_, snapshot)| snapshot.reference).collect())
    }

    /// Reserve each accepted file's size while planning a batch so thousands of
    /// individually small files cannot bypass the receiving root's total budget.
    fn plannedDownloads(&self, mut state: ScanState, enabled: &BTreeSet<String>, roots: Option<&[String]>, subscribedOnly: bool) -> Result<Vec<(String, RuntimeFileSnapshot)>, String> {
        let mut batch = WorkspacePolicyBatch::default();
        let mut policyReady = BTreeMap::new();
        let deferred = std::mem::take(&mut state.deferred);
        let mut result = Vec::new();
        for (path, snapshot) in &deferred {
            let Some(snapshot) = snapshot else { continue; };
            let root = managedDirectory(path)?;
            if roots.is_some_and(|roots| !requested(roots, path)) || subscribedOnly && !selected(path, &root, |key| enabled.contains(key)) { continue; }
            // Apply the source's policy before requesting the rest of that root.
            let policyPath = format!("{root}/{POLICY_PATH}");
            if subscribedOnly && path != &policyPath {
                let ready = match policyReady.entry(root.clone()) {
                    std::collections::btree_map::Entry::Occupied(entry) => *entry.get(),
                    std::collections::btree_map::Entry::Vacant(entry) => *entry.insert(match deferred.get(&policyPath) {
                        Some(Some(policy)) => self.files().hasBlob(&policy.reference)?,
                        _ => true,
                    }),
                };
                if !ready { continue; }
            }
            if !self.acceptsPolicyForScan(path, &root, Some(snapshot), Some(&state), &mut batch).map_err(|e| e.to_string())? { continue; }
            batch.recordSize(path, &state, Some(snapshot.reference.size))?;
            state.files.insert(path.clone(), FileStamp { size: snapshot.reference.size, modifiedAt: snapshot.modifiedAt });
            if !self.files().hasBlob(&snapshot.reference)? { result.push((path.clone(), snapshot.clone())); }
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
        Ok(self.scanRead(self.acceptsForScan(path, snapshot, None, &mut WorkspacePolicyBatch::default()), path, &mut ScanSkips::default())?.is_some_and(|accepted| accepted))
    }

    /// Checks consent before observing rules or inventory for an incoming file.
    fn acceptsForScan(&self, path: &str, snapshot: Option<&RuntimeFileSnapshot>, state: Option<&ScanState>,
        batch: &mut WorkspacePolicyBatch) -> HostResult<bool> {
        let root = managedDirectory(path).map_err(HostError::new)?;
        let subscribed = batch.subscriptions(self).map_err(HostError::new)?;
        if !selected(path, &root, |key| subscribed.contains(key)) { return Ok(false); }
        self.acceptsPolicyForScan(path, &root, snapshot, state, batch)
    }

    /// Checks per-file limits and reserves capacity against the current workspace inventory.
    fn acceptsPolicyForScan(&self, path: &str, root: &str, snapshot: Option<&RuntimeFileSnapshot>, state: Option<&ScanState>,
        batch: &mut WorkspacePolicyBatch) -> HostResult<bool> {
        if !FileUtils::isPortableFilePath(path) { return Ok(false); }
        let Some(policy) = batch.policy(self, root) else { return Ok(false); };
        if self.scanPolicy(policy.includes(self.host.as_ref(), root, path), path) != Some(true) { return Ok(false); }
        let control = isControl(root, path) || path.ends_with(REFERENCE_SUFFIX);
        let limit = if control { MAX_POLICY_BYTES as u64 } else { policy.policy.maxFileBytes };
        let Some(snapshot) = snapshot else { return Ok(true); };
        if snapshot.reference.size < 0 || snapshot.reference.size as u64 > limit { return Ok(false); }
        if control { return Ok(true); }
        let loaded;
        let state = match state { Some(state) => state, None => { loaded = self.load().map_err(HostError::new)?; &loaded } };
        let used = match policy.usedBytes {
            Some(used) => used,
            None => {
                let mut used = 0u128;
                for (other, stamp) in state.files.range(format!("{root}/")..format!("{root}0")) {
                    if isControl(root, other) || other.ends_with(REFERENCE_SUFFIX) || state.references.contains_key(other) { continue; }
                    match self.scanPolicy(policy.includes(self.host.as_ref(), root, other), other) {
                        Some(true) => used += stamp.size.max(0) as u128,
                        Some(false) => {}
                        None => return Ok(false),
                    }
                }
                policy.usedBytes = Some(used);
                used
            }
        };
        let previous = if state.references.contains_key(path) { 0 } else { state.files.get(path).map_or(0, |stamp| stamp.size.max(0) as u128) };
        let total = (used - previous + snapshot.reference.size as u128).min(u64::MAX as u128);
        Ok(total <= policy.policy.maxTotalBytes as u128)
    }

    /// Completes an interrupted incoming write before any scan can publish local changes.
    fn recoverPending(&self, state: &mut ScanState) -> Result<(), String> {
        self.lock.recovered.store(false, Ordering::Release);
        if !state.pendingBatch.is_empty() {
            let errors = self.finishBatch(state, false, true)?.into_values().filter_map(Result::err).collect::<Vec<_>>();
            if !errors.is_empty() { return Err(errors.join("; ")); }
        }
        if state.pending.as_ref().is_some_and(|(path, _)| !FileUtils::isPortableFilePath(path)) {
            state.pending = None;
            self.save(state)?;
        }
        if let Some((path, next)) = &state.pending {
            let content = next.as_ref().map(|snapshot| self.files().readBlob(&snapshot.reference)).transpose()?;
            if let Some(destination) = self.scanRead(self.checkDestination(path), path, &mut ScanSkips::default())? {
                self.finishPending(state, content.as_deref(), destination, true, &mut WorkspacePolicyBatch::default())?;
            } else if let Some((path, next)) = state.pending.take() {
                state.deferred.insert(path, next);
                self.save(state)?;
            }
        }
        self.lock.recovered.store(true, Ordering::Release);
        Ok(())
    }

    /// Publishes already verified bytes and commits the corresponding metadata inventory.
    fn finishPending(&self, state: &mut ScanState, content: Option<&[u8]>, destination: bool, checkpoint: bool, batch: &mut WorkspacePolicyBatch) -> Result<(), String> {
        let Some((path, next)) = state.pending.clone() else {
            return Ok(());
        };
        batch.invalidateRules(&path);
        let Some(stamp) = self.scanRead(self.writePending(&path, next.as_ref(), content, destination, checkpoint), &path, &mut ScanSkips::default())? else {
            state.deferred.insert(path, next);
            state.pending = None;
            return self.saveProgress(state, checkpoint);
        };
        batch.recordSize(&path, state, stamp.as_ref().map(|stamp| stamp.size))?;
        let modifiedAt = stamp.as_ref().and_then(|stamp| stamp.modifiedAt);
        match stamp {
            Some(stamp) => { state.files.insert(path.clone(), stamp); }
            None => {
                state.files.remove(&path);
                self.removeEmptyParents(&path)?;
            }
        }
        if checkpoint {
            self.files().indexMaterializedFiles(&[(&path, next.as_ref().map(|snapshot| (&snapshot.reference, modifiedAt)))])?;
        }
        state.pending = None;
        self.saveProgress(state, checkpoint)?;
        if checkpoint && next.is_some() { self.publishMaterialization(); }
        Ok(())
    }

    /// Materializes one pending file while keeping permission failures recoverable.
    fn writePending(&self, path: &str, next: Option<&RuntimeFileSnapshot>, content: Option<&[u8]>, destination: bool, checkpoint: bool) -> HostResult<Option<FileStamp>> {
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
                if destination { self.host.delete(path, false)?; }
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

    /// Reports whether the destination file exists after checking every component.
    fn checkDestination(&self, path: &str) -> HostResult<bool> {
        validateFilePath(path).map_err(HostError::new)?;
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
                None => return Ok(false),
            }
            parent = child;
        }
        Ok(true)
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
