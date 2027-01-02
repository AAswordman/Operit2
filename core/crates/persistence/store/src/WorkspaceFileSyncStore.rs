//! Replicates managed workspace files using the existing file/blob protocol.
//! External mounts are never traversed. The durable inventory detects edits made
//! by terminals/editors and deletions made while the application was stopped.
#![allow(non_snake_case)]

use ignore::gitignore::Gitignore;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, Weak};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use operit_util::FileUtils::FileUtils;
use operit_host_api::{HostError, HostResult, RuntimeStorageHost};
use operit_util::RuntimeStorageLayout::{runtimeStorageOwnership, RuntimeStorageOwnership, MANAGED_FILE_ROOTS};
use crate::FileSyncPolicy::{FileSyncPolicy, FileReference, POLICY_PATH, REFERENCE_SUFFIX, MAX_POLICY_BYTES, readLimitedForScan, ignored, readIgnoreForScan, isControl};
use serde::{Deserialize, Serialize};

use crate::RuntimeFileSyncStore::{
    RuntimeFileSnapshot, RuntimeFileSyncStore, RUNTIME_FILE_SYNC_DOMAIN,
};
use crate::RuntimeStorageHost::storageOperation;
use crate::PreferencesDataStore::StateFlow;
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
// Keep repeated inaccessible-path diagnostics bounded without changing discovery intent.
const SCAN_WARNING_INTERVAL_MS: i64 = 60_000;
const MAX_SCAN_WARNING_PATHS: usize = 1024;

#[derive(Default)]
struct ScanWarningHistory {
    paths: BTreeMap<String, (HostError, i64)>,
}

impl ScanWarningHistory {
    /// Always report a new path or changed error, and periodically repeat persistent failures.
    fn shouldWarn(&mut self, path: &str, error: &HostError, now: i64) -> bool {
        if let Some((previous, last)) = self.paths.get_mut(path) {
            if previous == error && now >= *last && now.saturating_sub(*last) < SCAN_WARNING_INTERVAL_MS {
                return false;
            }
            *previous = error.clone();
            *last = now;
            return true;
        }
        if self.paths.len() >= MAX_SCAN_WARNING_PATHS {
            // Only evict diagnostic history, never a pending synchronization path.
            if let Some(oldest) = self.paths.iter().min_by_key(|(_, (_, time))| *time).map(|(path, _)| path.clone()) {
                self.paths.remove(&oldest);
            }
        }
        self.paths.insert(path.to_string(), (error.clone(), now));
        true
    }
}

#[derive(Default)]
struct WorkspaceSyncLocks {
    scan: Arc<tokio::sync::Mutex<()>>,
    scanWarnings: Mutex<ScanWarningHistory>,
    activity: std::sync::OnceLock<StateFlow<Option<WorkspaceFileActivity>>>,
    schedule: tokio::sync::Mutex<ScanSchedule>,
    inventoryVersion: AtomicU64,
    opened: arc_swap::ArcSwap<BTreeSet<String>>,
    revision: AtomicU64,
    recovered: AtomicBool,
    materializedRevision: arc_swap::ArcSwapOption<crate::PreferencesDataStore::MutableStateFlow<i64>>,
}
/// Local file work is serialized by workspace admission, independently of peer transfers.
#[derive(Clone, PartialEq)]
pub enum WorkspaceFileActivity {
    Scanning(String),
    Applying(String),
}

struct ActiveFile<'a>(&'a StateFlow<Option<WorkspaceFileActivity>>);

impl Drop for ActiveFile<'_> {
    /// Clear the visible path even on failed or cancelled file operations.
    fn drop(&mut self) { self.0.set_value(None); }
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

/// Tracks the durable page intent and errors that must abort the entire page.
struct BatchCheckpoint {
    durable: bool,
    failure: Option<String>,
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

    /// Shares the receiver's exact byte accounting with the workspace usage view.
    fn usage(&mut self, host: &dyn RuntimeStorageHost, root: &str, state: &ScanState) -> HostResult<u128> {
        if let Some(used) = self.usedBytes { return Ok(used); }
        let mut used = 0u128;
        for (path, stamp) in state.files.range(format!("{root}/")..format!("{root}0")) {
            if isControl(root, path) || path.ends_with(REFERENCE_SUFFIX) || state.references.contains_key(path) { continue; }
            if self.includes(host, root, path)? { used += stamp.size.max(0) as u128; }
        }
        self.usedBytes = Some(used);
        Ok(used)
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
    guard: tokio::sync::OwnedMutexGuard<()>,
}

/// Holds workspace admission until its file operations finish and commit notifications can run.
pub struct WorkspaceInventory {
    store: WorkspaceFileSyncStore,
    admission: Arc<WorkspaceAdmission>,
}

struct WorkspaceAdmission {
    // Release admission before dispatching committed callbacks.
    _guard: tokio::sync::OwnedMutexGuard<()>,
    notices: crate::SyncOperationStore::CommitNotices,
}

impl WorkspaceInventory {
    /// Keeps nested file notifications on the outer inventory until its reservation ends.
    pub(crate) async fn withCommitNotices<T>(&self, work: impl std::future::Future<Output = T>) -> T {
        self.admission.notices.scope(work).await
    }

    /// Runs a read-only workspace observation on the Host queue.
    async fn storageRead<T: Send + 'static>(&self, name: &'static str,
        operation: impl FnOnce(&WorkspaceFileSyncStore) -> T + Send + 'static) -> Result<T, String> {
        let store = self.store.clone();
        storageOperation(self.host.as_ref(), name, move || operation(&store)).await.map_err(|e| e.to_string())
    }

    /// Keeps admission and its notices alive until a started Host mutation returns.
    async fn storageMutation<T: Send + 'static>(&self, name: &'static str,
        operation: impl FnOnce(&WorkspaceFileSyncStore) -> T + Send + 'static) -> Result<T, String> {
        let store = self.store.clone();
        let admission = self.admission.clone();
        storageOperation(self.host.as_ref(), name, move || {
            let _admission = admission;
            operation(&store)
        }).await.map_err(|e| e.to_string())
    }
}

impl std::ops::Deref for WorkspaceInventory {
    type Target = WorkspaceFileSyncStore;

    /// Use the same host and revision counters for the entire inventory change.
    fn deref(&self) -> &Self::Target { &self.store }
}

impl WorkspaceReservation {
    /// Retire suspended discovery batches before replacing their on-disk inventory.
    pub(crate) fn invalidateScans(&self) {
        self.store.lock.inventoryVersion.fetch_add(1, Ordering::Release);
        self.store.lock.recovered.store(false, Ordering::Release);
    }

    /// Attach the notification queue to the lifetime of this reservation.
    pub fn begin(self) -> WorkspaceInventory {
        WorkspaceInventory { store: self.store, admission: Arc::new(WorkspaceAdmission {
            _guard: self.guard, notices: crate::SyncOperationStore::CommitNotices::new(),
        }) }
    }
}

/// Current local consumption and incoming files blocked by this root's total limit.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkspaceSyncUsage {
    pub policy: FileSyncPolicy,
    pub usedBytes: u64,
    pub blockedFiles: usize,
}

impl WorkspaceFileSyncStore {
    /// Reads the last inventory without scanning directories or fetching peer content.
    pub fn syncUsage(&self, root: &str) -> Result<WorkspaceSyncUsage, String> {
        let host = self.host.as_ref();
        let mut policy = WorkspacePolicy::new(FileSyncPolicy::load(host, root)?);
        let state = self.load()?;
        let used = policy.usage(host, root, &state).map_err(|e| e.to_string())?;
        let mut blocked = 0;
        for (path, next) in state.deferred.range(format!("{root}/")..format!("{root}0")) {
            let Some(snapshot) = next else { continue; };
            if isControl(root, path) || path.ends_with(REFERENCE_SUFFIX) { continue; }
            let size = snapshot.reference.size as u64;
            if size > policy.policy.maxFileBytes || !policy.includes(host, root, path).map_err(|e| e.to_string())? { continue; }
            let previous = state.files.get(path).filter(|_| !state.references.contains_key(path))
                .map_or(0, |stamp| stamp.size.max(0) as u128);
            if used - previous + size as u128 > policy.policy.maxTotalBytes as u128 { blocked += 1; }
        }
        Ok(WorkspaceSyncUsage { policy: policy.policy, usedBytes: used as u64, blockedFiles: blocked })
    }
}

impl WorkspaceFileSyncStore {
    /// Wait for inventory ownership without occupying a Host worker.
    pub async fn reserveInventory(&self) -> WorkspaceReservation {
        WorkspaceReservation { store: self.clone(), guard: self.lock.scan.clone().lock_owned().await }
    }

    /// Begin a synchronous inventory change on the current executor thread.
    pub async fn inventory(&self) -> WorkspaceInventory {
        self.reserveInventory().await.begin()
    }

    /// Observe only the local workspace, never include paths in peer progress messages.
    pub fn fileActivityFlow(&self) -> StateFlow<Option<WorkspaceFileActivity>> {
        self.lock.activity.get_or_init(|| StateFlow::new(None)).clone()
    }

    /// Publish a managed path for the lifetime of the corresponding operation.
    fn activeFile(&self, activity: impl FnOnce() -> WorkspaceFileActivity) -> Option<ActiveFile<'_>> {
        let flow = self.lock.activity.get()?;
        flow.set_value(Some(activity()));
        Some(ActiveFile(flow))
    }

    /// Runtime-local notification after received bytes are flushed and committed.
    /// The initial revision lets a late observer recheck a previously missing file.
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

    /// Device-local subscriptions never travel with Space preferences or files.
    pub fn subscribedRoots(&self) -> Result<BTreeSet<String>, String> {
        let path = self.subscriptionsPath();
        if !self.host.exists(&path).map_err(|e| e.to_string())? { return Ok(BTreeSet::new()); }
        serde_json::from_slice(&self.host.readBytes(&path).map_err(|e| e.to_string())?)
            .map_err(|e| format!("Invalid workspace subscriptions: {e}"))
    }

    /// Persists new subscriptions and reports whether the set changed.
    fn persistSubscriptions(&self, roots: &[String]) -> Result<bool, String> {
        for root in roots {
            validateFilePath(&format!("{root}/file"))?;
            if managedDirectory(&format!("{root}/file"))? != *root {
                return Err(format!("Invalid workspace subscription root: {root}"));
            }
        }
        let mut enabled = self.subscribedRoots()?;
        let previous = enabled.len();
        enabled.extend(roots.iter().cloned());
        if enabled.len() != previous {
            self.host.writeBytesAtomically(&self.subscriptionsPath(),
                &serde_json::to_vec(&enabled).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Metadata can arrive before the live file; callers need not inspect sync internals.
    pub fn downloadPending(&self, path: &str) -> Result<bool, String> {
        Ok(self.load()?.deferred.get(path).is_some_and(Option::is_some))
    }

    /// Estimates missing eligible blobs using the latest deferred states only.
    pub async fn downloadSummary(&self, roots: &[String]) -> Result<WorkspaceDownloadSummary, String> {
        let enabled = self.subscribedRoots()?;
        let state = self.load()?;
        let mut result = WorkspaceDownloadSummary {
            requiresActivation: state.deferred.iter().any(|(path, snapshot)| snapshot.is_some()
                && managedDirectory(path).is_ok_and(|root| roots.contains(&root) && !enabled.contains(&root))),
            ..WorkspaceDownloadSummary::default()
        };
        let mut blobs = BTreeSet::new();
        for (_, snapshot) in self.plannedDownloads(state, &enabled, Some(roots), false).await? {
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
            managedDirectory(path).is_ok_and(|root| roots.contains(&root)))
            .count())
    }

}

impl WorkspaceInventory {
    /// Opening a chat opts small downloads into the existing durable sync path.
    /// Larger downloads remain inactive until the caller confirms explicitly.
    pub async fn prepareDownload(&self, roots: &[String]) -> Result<WorkspaceDownloadSummary, String> {
        let mut summary = self.downloadSummary(roots).await?;
        // Opening a chat prioritizes its local files without granting download consent.
        self.lock.opened.store(Arc::new(roots.iter().cloned().collect()));
        if summary.requiresActivation
            && summary.downloadBytes < operit_util::RuntimeStorageLayout::CHAT_FILE_SYNC_AUTO_ACTIVATION_BYTES {
            self.subscribeOnHost(roots.to_vec()).await?;
            summary.requiresActivation = false;
        }
        Ok(summary)
    }

    /// Enables subsequent automatic transfers for exactly these managed directories.
    pub fn subscribe(&self, roots: &[String]) -> Result<(), String> {
        if self.persistSubscriptions(roots)? {
            self.admission.notices.push(crate::SyncOperationStore::publishSyncMutation);
        }
        Ok(())
    }

    /// Updates automatic consent on the Host while retaining its commit notification.
    async fn subscribeOnHost(&self, roots: Vec<String>) -> Result<(), String> {
        let notices = self.admission.notices.clone();
        self.storageMutation("save workspace subscriptions", move |store| -> Result<(), String> {
            if store.persistSubscriptions(&roots)? {
                notices.push(crate::SyncOperationStore::publishSyncMutation);
            }
            Ok(())
        }).await?
    }

    /// Scans only the managed root; mounted VFS directories are not consulted.
    pub async fn scan(&self) -> Result<usize, String> {
        self.scanScope(ScanScope::All).await
    }

    /// Finish discovery for the requested roots before applying incoming operations.
    async fn scanScope(&self, scope: ScanScope<'_>) -> Result<usize, String> {
        self.withCommitNotices(async {
            let Some(mut scan) = self.prepareScan(scope).await? else { return Ok(0); };
            loop {
                let (discovered, complete) = self.discoverOnHost(scan).await?;
                scan = discovered;
                if complete? { break; }
            }
            Box::pin(self.commitScan(scan)).await
        }).await
    }

    /// Advance one background discovery turn. A concurrent write invalidates
    /// the snapshot before it can publish stale operations or deletions.
    pub async fn scanBatch(&mut self, pending: &mut Option<WorkspaceScan>) -> Result<Option<usize>, String> {
        self.advanceScan(pending, false).await
    }

    /// A periodic pass only visits roots with local demand or a scheduled check.
    pub async fn scanDueBatch(&mut self, pending: &mut Option<WorkspaceScan>) -> Result<Option<usize>, String> {
        self.advanceScan(pending, true).await
    }

    /// Freeze the selection until this inventory commits or is invalidated.
    async fn advanceScan(&mut self, pending: &mut Option<WorkspaceScan>, background: bool) -> Result<Option<usize>, String> {
        if pending.is_none() {
            *pending = if background {
                let mut schedule = self.lock.schedule.lock().await;
                self.prepareScan(ScanScope::Background(&mut schedule)).await?
            } else {
                self.prepareScan(ScanScope::All).await?
            };
        }
        self.withCommitNotices(async {
            if let Some(scan) = pending.take() {
                let (scan, complete) = self.discoverOnHost(scan).await?;
                *pending = Some(scan);
                if !complete? { return Ok(None); }
            }
            let external = self.files().reconcileExternalEdits().await?;
            let Some(scan) = pending.take() else { return Ok(Some(external)); };
            if self.lock.inventoryVersion.load(Ordering::Acquire) != scan.version
                || self.lock.revision.load(Ordering::Acquire) != scan.revision {
                return Ok(Some(external));
            }
            Box::pin(self.commitScan(scan)).await.map(|changes| Some(changes + external))
        }).await
    }

    /// Publishes received bodies during receipt refresh without traversing local directories.
    pub async fn materializeDeferred(&self) -> Result<(), String> {
        self.withCommitNotices(async {
            let revision = self.lock.revision.load(Ordering::Acquire);
            let mut state = self.loadOnHost().await?;
            let dirty = {
                if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(()); }
                self.recoverPending(&mut state).await?;
                self.storageRead("read workspace rescan intent", |store| store.dirtyScopes()).await??
            };
            self.materializeDeferredUnlocked(&mut state, &dirty, revision, &mut ScanSkips::default(), &mut WorkspacePolicyBatch::default()).await
        }).await
    }

    /// Joining a Space makes old local operation logs unexportable. Retain local
    /// files, but inventory them again so files unique to this device are not stranded.
    pub async fn prepareSpaceJoin(&self) -> Result<(), String> {
        self.withCommitNotices(async {
            let mut state = self.loadOnHost().await?;
            let pendingPath = state.pending.as_ref().map(|(path, _)| path.clone());
            self.recoverPending(&mut state).await?;
            if let Some(path) = pendingPath.filter(|path| state.deferred.contains_key(path)) {
                return Err(format!("Cannot reset workspace inventory while a pending file is inaccessible: {path}"));
            }
            self.saveStateOnHost(&mut ScanState::default()).await?;
            self.storageMutation("mark workspace inventory dirty", |store| store.markDirty::<&str>(&[])).await?
        }).await
    }

    /// Rebuild managed file history under the same admission as incoming pages.
    pub async fn resetTransactions(&self) -> Result<usize, String> {
        self.withCommitNotices(self.files().resetTransactions(self)).await
    }

    /// Durably requests discovery without putting a global scan on the write path.
    pub async fn track<T>(&self, change: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        self.trackPaths::<T, &str>(&[], change).await
    }

    /// Commits a rescan intent before writing; only unfinished remote writes require recovery.
    pub async fn trackPaths<T, P: AsRef<str>>(&self, paths: &[P], change: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        self.withCommitNotices(async {
            self.prepareTrackedPaths(paths).await?;
            change()
        }).await
    }

    /// Recovers pending incoming writes and persists the rescan intent before mutation.
    pub(crate) async fn prepareTrackedPaths<P: AsRef<str>>(&self, paths: &[P]) -> Result<(), String> {
        for path in paths {
            let path = path.as_ref();
            if !WorkspaceFileSyncStore::affectedBy(path) || path.split('/').any(|part| part.is_empty() || part == "." || part == ".." || part.contains(['\\', '\0'])) {
                return Err(format!("Not a managed mutation scope: {path}"));
            }
        }
        if !self.lock.recovered.load(Ordering::Acquire) {
            self.recoverPending(&mut self.loadOnHost().await?).await?;
        }
        let paths = paths.iter().map(|path| path.as_ref().to_owned()).collect::<Vec<_>>();
        self.storageMutation("mark workspace paths dirty", move |store| store.markDirty(&paths)).await?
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

    /// Reads and parses the inventory on the Host queue.
    async fn loadOnHost(&self) -> Result<ScanState, String> {
        let store = self.clone();
        storageOperation(self.host.as_ref(), "load workspace inventory", move || store.load())
            .await.map_err(|e| e.to_string())?
    }

    /// Publishes an inventory or recovery intent atomically.
    fn save(&self, state: &ScanState) -> Result<(), String> {
        self.host.writeBytesAtomically(&self.statePath(), &serde_json::to_vec(state).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        self.lock.inventoryVersion.fetch_add(1, Ordering::Release);
        Ok(())
    }

}

impl WorkspaceInventory {
    /// Checkpoints owned inventory state without duplicating its maps.
    async fn saveStateOnHost(&self, state: &mut ScanState) -> Result<(), String> {
        let owned = std::mem::take(state);
        let (saved, result) = self.storageMutation("save workspace inventory", move |store| {
            let result = store.save(&owned);
            (owned, result)
        }).await?;
        *state = saved;
        result
    }

    /// Checkpoints single-file recovery while batching page-wide inventory writes.
    async fn saveProgress(&self, state: &mut ScanState, checkpoint: bool) -> Result<(), String> {
        if checkpoint { self.saveStateOnHost(state).await } else { Ok(()) }
    }

    /// Recover unfinished writes before taking the inventory snapshot.
    async fn prepareScan(&self, scope: ScanScope<'_>) -> Result<Option<WorkspaceScan>, String> {
        let revision = self.lock.revision.load(Ordering::Acquire);
        let mut state = self.loadOnHost().await?;
        let dirty = {
            if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(None); }
            self.recoverPending(&mut state).await?;
            self.storageRead("read workspace rescan intent", |store| store.dirtyScopes()).await??
        };
        let opened = self.lock.opened.load_full();
        // Incompatible names are outside sync scope, including old recovery state.
        let previousCounts = (state.files.len(), state.references.len(), state.deferred.len());
        state.files.retain(|path, _| FileUtils::isPortableFilePath(path));
        state.references.retain(|path, _| FileUtils::isPortableFilePath(path));
        state.deferred.retain(|path, _| FileUtils::isPortableFilePath(path));
        if previousCounts != (state.files.len(), state.references.len(), state.deferred.len()) {
            self.saveStateOnHost(&mut state).await?;
        }
        let mut skipped = ScanSkips::default();
        let mut batch = WorkspacePolicyBatch::default();
        self.materializeDeferredUnlocked(&mut state, &dirty, revision, &mut skipped, &mut batch).await?;
        let requested = match &scope {
            ScanScope::Requested(roots) => Some((**roots).clone()),
            _ => None,
        };
        let (state, mut skipped, mut roots, batch) = self.storageRead("list workspace scan roots", move |store| -> Result<_, String> {
            batch.subscriptions(store)?;
            let mut roots = Vec::new();
            for (_, root) in MANAGED_FILE_ROOTS {
                if let Some(requested) = &requested {
                    if !requested.iter().any(|path| path.starts_with(&format!("{root}/"))) { continue; }
                }
                let Some(exists) = store.scanRead(store.host.exists(root), root, &mut skipped)? else { continue; };
                if !exists {
                    if state.files.keys().any(|path| path.starts_with(&format!("{root}/"))) {
                        return Err(format!("Managed root {root} is unavailable; refusing mass deletions"));
                    }
                    continue;
                }
                let Some(entries) = store.scanRead(store.host.list(root), root, &mut skipped)? else { continue; };
                roots.extend(entries.into_iter().filter(|entry| entry.isDirectory && FileUtils::isPortableFilePath(&entry.path))
                    .map(|entry| entry.path));
            }
            Ok((state, skipped, roots, batch))
        }).await??;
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
                    let subscribed = batch.subscriptions.as_ref().expect("subscriptions were loaded with scan roots");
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

    /// Transfers the in-progress scan as owned state for one Host turn.
    async fn discoverOnHost(&self, mut scan: WorkspaceScan) -> Result<(WorkspaceScan, Result<bool, String>), String> {
        let store = self.store.clone();
        storageOperation(self.host.as_ref(), "discover workspace batch", move || {
            let complete = store.discoverBatch(&mut scan);
            (scan, complete)
        }).await.map_err(|e| e.to_string())
    }
}

impl WorkspaceFileSyncStore {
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
    async fn commitScan(&self, scan: WorkspaceScan) -> Result<usize, String> {
        let WorkspaceScan { revision, mut state, dirty, mut skipped, mut batch,
            mut current, mut large, newSubscriptions, .. } = scan;
        let mut changes = 0;
        if !newSubscriptions.is_empty() { self.subscribeOnHost(newSubscriptions).await?; }
        // Sidecars are small synchronized files. The large original stays on its source node.
        for (path, stamp) in &large {
            if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(changes); }
            if isSkipped(path, &skipped.paths) { continue; }
            let sidecar = format!("{path}{REFERENCE_SUFFIX}");
            if !FileUtils::isPortableFilePath(&sidecar) { skipped.paths.insert(path.clone()); continue; }
            // A formerly small file exceeding the limit is no longer uploaded,
            // but changing a limit must not erase the peer's existing copy.
            let source = path.clone();
            let stamp = stamp.clone();
            let previous = state.references.get(path).cloned();
            let observed = current.get(&sidecar).cloned();
            let captured = self.storageMutation("save workspace file reference", move |store| {
                store.captureReference(&source, &stamp, previous.as_ref(), observed.as_ref())
            }).await?;
            let Some(referenceStamp) = self.scanRead(captured, path, &mut skipped)? else {
                skipped.paths.insert(sidecar);
                continue;
            };
            current.insert(sidecar, referenceStamp);
        }
        for path in state.references.keys().filter(|path| !large.contains_key(*path)) {
            if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(changes); }
            if isSkipped(path, &skipped.paths) { continue; }
            let _activity = self.activeFile(|| WorkspaceFileActivity::Scanning(path.clone()));
            let sidecar = format!("{path}{REFERENCE_SUFFIX}");
            let source = path.clone();
            let removed = self.storageMutation("remove workspace file reference", move |store| {
                store.removeLocalReference(&source)
            }).await?;
            let Some(removed) = self.scanRead(removed, path, &mut skipped)? else {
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
                let _activity = self.activeFile(|| WorkspaceFileActivity::Scanning(path.clone()));
                let root = managedDirectory(path)?;
                let source = path.clone();
                let policyRoot = root.clone();
                let (policies, observed) = self.storageRead("read workspace snapshot bytes", move |store| {
                    let observed = batch.policy(store, &policyRoot).map(|policy| -> HostResult<_> {
                        let limit = if source.ends_with(REFERENCE_SUFFIX) || isControl(&policyRoot, &source) {
                            MAX_POLICY_BYTES
                        } else {
                            usize::try_from(policy.policy.maxFileBytes).unwrap_or(usize::MAX)
                        };
                        let bytes = readLimitedForScan(store.host.as_ref(), &source, limit)?;
                        Ok((bytes, store.host.modifiedAt(&source)?))
                    });
                    (batch, observed)
                }).await?;
                batch = policies;
                let Some(observed) = observed else {
                    skipped.unresolved.insert(root.clone());
                    skipped.paths.insert(root);
                    continue;
                };
                let Some((bytes, modifiedAt)) = self.scanRead(observed, path, &mut skipped)? else { continue; };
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
                    files.recordDeletion(&previous).await?;
                    state.files.remove(&previous);
                    changes += 1;
                }
                files.recordSnapshot(path, Some(&bytes), false).await?;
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
            let target = path.clone();
            let exists = self.storageRead("check workspace deletion", move |store| store.host.exists(&target)).await?;
            let Some(exists) = self.scanRead(exists, &path, &mut skipped)? else {
                if let Some(stamp) = state.files.get(&path) { current.insert(path.clone(), stamp.clone()); }
                continue;
            };
            if exists {
                if let Some(stamp) = state.files.get(&path) { current.insert(path.clone(), stamp.clone()); }
                skipped.unresolved.insert(path);
                continue;
            }
            if state.deferred.contains_key(&path) {
                let target = path.clone();
                if !self.storageRead("check workspace deletion policy", move |store| store.accepts(&target, None)).await?? { continue; }
            }
            let _activity = self.activeFile(|| WorkspaceFileActivity::Scanning(path.clone()));
            files.recordDeletion(&path).await?;
            state.deferred.remove(&path);
            changes += 1;
        }
        let inventoryChanged = state.files != current || !dirty.is_empty();
        state.files = current;
        let referencesChanged = state.references != large;
        state.references = large;
        if inventoryChanged || referencesChanged {
            self.storageMutation("commit workspace inventory", move |store| -> Result<(), String> {
                store.save(&state)?;
                if store.lock.revision.load(Ordering::Acquire) == revision && !dirty.is_empty() {
                    // Errors retain only overlapping intent. Ignored and oversized files are settled.
                    let mut remaining = BTreeSet::new();
                    for path in &skipped.unresolved {
                        if isSkipped(path, &dirty) { remaining.insert(path.clone()); }
                        else { remaining.extend(dirty.range(format!("{path}/")..format!("{path}0")).cloned()); }
                    }
                    if remaining.is_empty() { store.host.delete(&store.dirtyPath(), false).map_err(|e| e.to_string())?; }
                    else { store.host.writeBytesAtomically(&store.dirtyPath(), &serde_json::to_vec(&remaining).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?; }
                }
                Ok(())
            }).await??;
        }
        Ok(changes)
    }

}

impl WorkspaceInventory {
    /// Reuses received-file recovery and policy checks in scanning and receipt refresh.
    async fn materializeDeferredUnlocked(&self, state: &mut ScanState, dirty: &BTreeSet<String>, revision: u64, skipped: &mut ScanSkips,
        batch: &mut WorkspacePolicyBatch) -> Result<(), String> {
        let files = self.files();
        let mut settled = Vec::new();
        if state.deferred.is_empty() { return Ok(()); }
        // Seek straight to subscribed roots without copying or dispatching remote-only entries.
        let roots = self.storageRead("read workspace subscriptions", WorkspaceFileSyncStore::subscribedRoots).await??;
        let paths = roots.iter().flat_map(|root| state.deferred.range(format!("{root}/")..format!("{root}0")))
            .map(|(path, _)| path.clone()).collect::<Vec<_>>();
        batch.subscriptions = Some(roots);
        for path in paths {
            if !FileUtils::isPortableFilePath(&path) || isSkipped(&path, dirty) { continue; }
            if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(()); }
            let next = state.deferred[&path].clone();
            if let Some(destination) = self.inspectPendingDestination(state, &path, next.as_ref(), batch, skipped).await?? {
                let content = match &next {
                    Some(snapshot) => {
                        let Some(content) = files.readAvailableBlob(&snapshot.reference).await? else { continue; };
                        Some(content)
                    }
                    None if !destination && !state.files.contains_key(&path) => {
                        // The deferred tombstone has no body or observed file to recover.
                        batch.invalidateRules(&path);
                        self.removeEmptyParentsOnHost(&path).await?;
                        settled.push(path);
                        continue;
                    }
                    None => None,
                };
                let _activity = self.activeFile(|| WorkspaceFileActivity::Applying(path.clone()));
                state.deferred.remove(&path);
                state.pending = Some((path.clone(), next));
                self.lock.recovered.store(false, Ordering::Release);
                self.saveStateOnHost(state).await?;
                self.finishPending(state, content, destination, true, batch).await?;
                self.lock.recovered.store(true, Ordering::Release);
                if state.deferred.contains_key(&path) { skipped.paths.insert(path); }
            }
        }
        if !settled.is_empty() {
            if self.lock.revision.load(Ordering::Acquire) != revision { return Ok(()); }
            files.indexMaterializedFiles(&settled.iter().map(|path| (path.as_str(), None)).collect::<Vec<_>>()).await?;
            for path in settled { state.deferred.remove(&path); }
            self.saveStateOnHost(state).await?;
        }
        Ok(())
    }

}

impl WorkspaceFileSyncStore {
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
            let warn = operit_host_api::TimeUtils::tryCurrentTimeMillis().map_or(true, |now| {
                self.lock.scanWarnings.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).shouldWarn(path, error, now)
            });
            if warn {
                operit_util::AppLogger::AppLogger::w("WorkspaceFileSyncStore",
                    &format!("Skipping inaccessible workspace path {path}; retaining prior sync state: {error}"));
            }
        }).map_err(|error| format!("Workspace path {path}: {error}"))
    }

    /// Updates a large-file locator while preserving typed access failures.
    fn captureReference(&self, path: &str, stamp: &FileStamp, previous: Option<&FileStamp>, observed: Option<&FileStamp>) -> HostResult<FileStamp> {
        let sidecar = format!("{path}{REFERENCE_SUFFIX}");
        let missing = !self.host.exists(&sidecar)?;
        if previous != Some(stamp) || missing || observed.is_none() {
            let _activity = self.activeFile(|| WorkspaceFileActivity::Scanning(path.to_owned()));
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
    pub async fn applyOperation(&self, operation: &SyncOperation, bootstrap: bool) -> Result<bool, String> {
        self.withCommitNotices(async {
            let applied = self.materializeOperation(operation, bootstrap).await?;
            self.operations().commitOperations(std::slice::from_ref(operation)).await.map_err(|e| e.to_string())?;
            crate::SyncOperationStore::afterCommit(crate::SyncOperationStore::publishSyncMutation);
            if !FileUtils::isPortableFilePath(&operation.entityId) {
                self.operations().ignoreFileOperations(&operation.domain, &operation.entityId).await.map_err(|e| e.to_string())?;
            }
            Ok(applied)
        }).await
    }

    /// Materialize without advancing the vector clock ahead of the application's batch.
    pub async fn materializeOperation(&self, operation: &SyncOperation, bootstrap: bool) -> Result<bool, String> {
        Ok(self.materializeOperations(&[operation], bootstrap).await?[0])
    }

    /// Excludes non-portable paths before validation and records only materialized versions.
    pub async fn materializeOperations(&self, batch: &[&SyncOperation], bootstrap: bool) -> Result<Vec<bool>, String> {
        self.materializeOutcomes(batch, bootstrap).await?.into_iter().collect()
    }

    /// Scans and commits one page, retaining an independent result for every file.
    pub async fn materializeOutcomes(&self, batch: &[&SyncOperation], bootstrap: bool) -> Result<Vec<Result<bool, String>>, String> {
        if batch.is_empty() { return Ok(Vec::new()); }
        for operation in batch {
            if !WorkspaceFileSyncStore::owns(operation) || operation.entityType != "file" { return Err("Invalid workspace operation".into()); }
            if FileUtils::isPortableFilePath(&operation.entityId) { validateFilePath(&operation.entityId)?; }
        }
        // Repeated paths preserve their original ordered conflict and policy decisions.
        let mut paths = BTreeSet::new();
        if batch.iter().any(|op| !paths.insert(&op.entityId)) {
            let mut outcomes = Vec::with_capacity(batch.len());
            for operation in batch {
                let outcome = Box::pin(self.materializeDistinctPaths(&[operation], bootstrap)).await;
                outcomes.push(outcome.and_then(|mut results| results.remove(0)));
            }
            return Ok(outcomes);
        }
        Box::pin(self.materializeDistinctPaths(batch, bootstrap)).await
    }

    /// Applies one page whose file paths are unique.
    async fn materializeDistinctPaths(&self, batch: &[&SyncOperation], bootstrap: bool) -> Result<Vec<Result<bool, String>>, String> {
        self.withCommitNotices(async {
            let roots = batch.iter().map(|op| managedDirectory(&op.entityId)).collect::<Result<BTreeSet<_>, _>>()?;
            self.scanScope(ScanScope::Requested(&roots)).await?;
            self.requireDiscoveredWrites(batch.iter().map(|operation| operation.entityId.clone()).collect()).await?;
            let mut state = self.loadOnHost().await?;
            let mut decisions = if bootstrap { vec![true; batch.len()] } else {
                self.operations().shouldApplyOperations(batch).await.map_err(|e| e.to_string())?
            };
            for (operation, apply) in batch.iter().zip(&mut decisions) {
                *apply &= FileUtils::isPortableFilePath(&operation.entityId);
                if *apply {
                    // Validate payloads before publishing any multi-file recovery intent.
                    if operation.operation == "upsert" {
                        RuntimeFileSnapshot::deserialize(&operation.payload).map_err(|e|e.to_string())?;
                    } else if operation.operation != "delete" { return Err("Unsupported managed file operation".into()); }
                    state.pendingBatch.push((*operation).clone());
                }
            }
            let mut outcomes = BTreeMap::new();
            if !state.pendingBatch.is_empty() {
                self.lock.recovered.store(false, Ordering::Release);
                outcomes = Box::pin(self.finishBatch(&mut state, bootstrap, false)).await?;
                self.lock.recovered.store(state.pendingBatch.is_empty(), Ordering::Release);
            }
            Ok(batch.iter().zip(decisions).map(|(operation, apply)| {
                if apply { outcomes.remove(&operation.opId).ok_or("Workspace batch lost its operation")?.map(|()| true) }
                else { Ok(false) }
            }).collect())
        }).await
    }
}

impl WorkspaceInventory {

    /// One durable intent covers the page; recovery replays it before any local scan.
    async fn finishBatch(&self, state: &mut ScanState, bootstrap: bool, durable: bool) -> Result<BTreeMap<String, Result<(), String>>, String> {
        let mut outcomes = BTreeMap::new();
        let mut retry = Vec::new();
        let mut applied = Vec::new();
        let mut batch = WorkspacePolicyBatch::default();
        let mut checkpoint = BatchCheckpoint { durable, failure: None };
        for index in 0..state.pendingBatch.len() {
            let operation = state.pendingBatch[index].clone();
            if !FileUtils::isPortableFilePath(&operation.entityId) { continue; }
            match self.applyToState(state, &operation.entityId, &operation.operation, &operation.payload, &mut batch, Some(&mut checkpoint)).await {
                Ok(()) => { outcomes.insert(operation.opId.clone(), Ok(())); applied.push(operation); },
                Err(error) => {
                    // Missing blobs have not touched the destination and stay in the journal.
                    outcomes.insert(operation.opId.clone(), Err(error));
                    if state.pending.is_some() { retry.push(operation); }
                }
            }
            if let Some(error) = checkpoint.failure.take() { return Err(error); }
            state.pending = None;
        }
        let indexed = applied.iter().filter(|op| !state.deferred.contains_key(&op.entityId))
            .map(|op| RuntimeFileSyncStore::requiredBlob(op).map(|reference| (op.entityId.as_str(), reference)))
            .collect::<Result<Vec<_>, _>>()?;
        // The durable batch intent remains on disk if any file or directory flush fails.
        let written = indexed.iter().filter(|(_, reference)| reference.is_some())
            .map(|(path, _)| *path).collect::<Vec<_>>();
        if !written.is_empty() {
            let paths = written.iter().map(|path| (*path).to_owned()).collect::<Vec<_>>();
            self.storageMutation("flush workspace file batch", move |store| {
                store.host.flushFiles(&paths.iter().map(String::as_str).collect::<Vec<_>>()).map_err(|e| e.to_string())
            }).await??;
        }
        self.files().indexMaterializedFiles(&indexed.iter().map(|(path, reference)| {
            (*path, reference.as_ref().map(|reference| (reference, state.files[*path].modifiedAt)))
        }).collect::<Vec<_>>()).await?;
        state.pendingBatch = retry;
        // Metadata-only pages must make the deferred states durable before their versions.
        if !checkpoint.durable { self.saveStateOnHost(state).await?; }
        if bootstrap { self.operations().recordBootstrapAppliedOperations(&applied).await }
        else { self.operations().recordAppliedOperations(&applied).await }.map_err(|e|e.to_string())?;
        if checkpoint.durable { self.saveStateOnHost(state).await?; }
        if !written.is_empty() { self.publishMaterialization(); }
        Ok(outcomes)
    }

}

impl WorkspaceInventory {
    /// Low-level file materialization used by RuntimeFileSyncStore callers.
    pub async fn apply(
        &self,
        path: &str,
        operation: &str,
        payload: serde_json::Value,
    ) -> Result<(), String> {
        self.withCommitNotices(async {
            validateFilePath(path)?;
            self.scanScope(ScanScope::Requested(&BTreeSet::from([managedDirectory(path)?]))).await?;
            self.requireDiscoveredWrites(vec![path.to_owned()]).await?;
            self.applyUnlocked(path, operation, payload).await
        }).await
    }
}

impl WorkspaceInventory {

    /// A concurrent local edit must be journaled before any remote conflict decision.
    async fn requireDiscoveredWrites(&self, paths: Vec<String>) -> Result<(), String> {
        self.storageRead("check pending workspace discovery", move |store| {
            let dirty = store.dirtyScopes()?;
            for path in paths {
                let root = managedDirectory(&path)?;
                if isSkipped(&root, &dirty) || dirty.range(format!("{root}/")..format!("{root}0")).next().is_some() {
                    return Err(format!("Workspace changed during synchronization; local discovery is pending: {root}"));
                }
            }
            Ok(())
        }).await?
    }

    /// Saves a complete recovery intent before materializing the incoming state.
    async fn applyUnlocked(&self, path: &str, operation: &str, payload: serde_json::Value) -> Result<(), String> {
        self.lock.recovered.store(false, Ordering::Release);
        self.applyToState(&mut self.loadOnHost().await?, path, operation, &payload, &mut WorkspacePolicyBatch::default(), None).await?;
        self.lock.recovered.store(true, Ordering::Release);
        Ok(())
    }

    /// Checks policy and destination in order while keeping scan errors distinct from queue failures.
    async fn inspectPendingDestination(&self, state: &mut ScanState, path: &str, next: Option<&RuntimeFileSnapshot>,
        batch: &mut WorkspacePolicyBatch, skipped: &mut ScanSkips) -> Result<Result<Option<bool>, String>, String> {
        // The first inspection loads subscriptions for the page on the Host queue.
        if let Some(roots) = &batch.subscriptions {
            if !roots.contains(&managedDirectory(path)?) { return Ok(Ok(None)); }
        }
        let owned = std::mem::take(state);
        let mut policy = std::mem::take(batch);
        let mut skips = std::mem::take(skipped);
        let path = path.to_owned();
        let next = next.cloned();
        let (inventory, policy, skips, result) = self.storageRead("inspect workspace destination", move |store| {
            let accepted = store.acceptsForScan(&path, next.as_ref(), Some(&owned), &mut policy);
            let result = store.scanRead(accepted, &path, &mut skips).and_then(|accepted| {
                if accepted == Some(true) { store.scanRead(store.checkDestination(&path), &path, &mut skips) }
                else { Ok(None) }
            });
            (owned, policy, skips, result)
        }).await?;
        *state = inventory;
        *batch = policy;
        *skipped = skips;
        Ok(result)
    }

    /// Applies one incoming state using the current page's inventory and policy limits.
    async fn applyToState(&self, state: &mut ScanState, path: &str, operation: &str, payload: &serde_json::Value,
        batch: &mut WorkspacePolicyBatch, mut page: Option<&mut BatchCheckpoint>) -> Result<(), String> {
        let checkpoint = page.is_none();
        if !FileUtils::isPortableFilePath(path) { return Ok(()); }
        let next: Option<RuntimeFileSnapshot> = match operation {
            "upsert" => Some(RuntimeFileSnapshot::deserialize(payload).map_err(|e| e.to_string())?),
            "delete" => None,
            other => return Err(format!("Unsupported managed file operation: {other}")),
        };
        let observed = self.inspectPendingDestination(state, path, next.as_ref(), batch, &mut ScanSkips::default()).await;
        // A lost Host handoff can consume the owned state; stop the page before using it again.
        let observed = observed.map_err(|error| {
            if let Some(page) = page.as_deref_mut() { page.failure = Some(error.clone()); }
            error
        })?;
        let Some(destination) = observed? else {
            state.deferred.insert(path.to_string(), next);
            return self.saveProgress(state, checkpoint).await;
        };
        // Metadata can commit before a missing body is transferred.
        let content = match &next {
            Some(snapshot) => {
                let Some(content) = self.files().readAvailableBlob(&snapshot.reference).await? else {
                    state.deferred.insert(path.to_string(), next);
                    return self.saveProgress(state, checkpoint).await;
                };
                Some(content)
            }
            None => None,
        };
        let _activity = self.activeFile(|| WorkspaceFileActivity::Applying(path.to_owned()));
        // Persist the original page before touching a file or removing empty directories.
        if let Some(page) = page {
            if !page.durable {
                self.saveStateOnHost(state).await.map_err(|error| {
                    page.failure = Some(error.clone());
                    error
                })?;
                page.durable = true;
            }
        }
        if next.is_none() && !destination && !state.files.contains_key(path) {
            batch.invalidateRules(path);
            self.removeEmptyParentsOnHost(path).await?;
            state.deferred.remove(path);
            if checkpoint { self.files().indexMaterializedFiles(&[(path, None)]).await?; }
            return self.saveProgress(state, checkpoint).await;
        }
        state.deferred.remove(path);
        state.pending = Some((path.to_string(), next));
        self.saveProgress(state, checkpoint).await?;
        self.finishPending(state, content, destination, checkpoint, batch).await
    }

}

impl WorkspaceFileSyncStore {
    /// Policy decisions precede content transfer as well as materialization.
    pub fn wantsBlob(&self, operation: &SyncOperation) -> Result<bool, String> {
        if !FileUtils::isPortableFilePath(&operation.entityId) { return Ok(false); }
        let snapshot = if operation.operation == "upsert" { Some(serde_json::from_value::<RuntimeFileSnapshot>(operation.payload.clone()).map_err(|e| e.to_string())?) } else { None };
        self.accepts(&operation.entityId, snapshot.as_ref())
    }

    /// Files deferred by a policy become eligible for transfer when it changes.
    pub async fn deferredBlobs(&self) -> Result<Vec<crate::RuntimeFileSyncStore::RuntimeFileSyncReference>, String> {
        let enabled = self.subscribedRoots()?;
        Ok(self.plannedDownloads(self.load()?, &enabled, None, true).await?.into_iter().map(|(_, snapshot)| snapshot.reference).collect())
    }

    /// Reserve each accepted file's size while planning a batch so thousands of
    /// individually small files cannot bypass the receiving root's total budget.
    async fn plannedDownloads(&self, mut state: ScanState, enabled: &BTreeSet<String>, roots: Option<&[String]>, subscribedOnly: bool) -> Result<Vec<(String, RuntimeFileSnapshot)>, String> {
        let mut batch = WorkspacePolicyBatch::default();
        let mut policyReady = BTreeMap::new();
        let deferred = std::mem::take(&mut state.deferred);
        let mut result = Vec::new();
        for (path, snapshot) in &deferred {
            let Some(snapshot) = snapshot else { continue; };
            let root = managedDirectory(path)?;
            if roots.is_some_and(|roots| !roots.contains(&root)) || subscribedOnly && !enabled.contains(&root) { continue; }
            // Apply the source's policy before requesting the rest of that root.
            let policyPath = format!("{root}/{POLICY_PATH}");
            if subscribedOnly && path != &policyPath {
                let ready = match policyReady.entry(root.clone()) {
                    std::collections::btree_map::Entry::Occupied(entry) => *entry.get(),
                    std::collections::btree_map::Entry::Vacant(entry) => *entry.insert(match deferred.get(&policyPath) {
                        Some(Some(policy)) => self.files().hasBlob(&policy.reference).await?,
                        _ => true,
                    }),
                };
                if !ready { continue; }
            }
            if !self.acceptsPolicyForScan(path, &root, Some(snapshot), Some(&state), &mut batch).map_err(|e| e.to_string())? { continue; }
            batch.recordSize(path, &state, Some(snapshot.reference.size))?;
            state.files.insert(path.clone(), FileStamp { size: snapshot.reference.size, modifiedAt: snapshot.modifiedAt });
            if !self.files().hasBlob(&snapshot.reference).await? { result.push((path.clone(), snapshot.clone())); }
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
        if !batch.subscriptions(self).map_err(HostError::new)?.contains(&root) { return Ok(false); }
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
        let Some(used) = self.scanPolicy(policy.usage(self.host.as_ref(), root, state), root) else { return Ok(false); };
        let previous = if state.references.contains_key(path) { 0 } else { state.files.get(path).map_or(0, |stamp| stamp.size.max(0) as u128) };
        let total = (used - previous + snapshot.reference.size as u128).min(u64::MAX as u128);
        Ok(total <= policy.policy.maxTotalBytes as u128)
    }

}

impl WorkspaceInventory {
    /// Cleans up directories under the same admission as the associated deletion.
    async fn removeEmptyParentsOnHost(&self, path: &str) -> Result<(), String> {
        let path = path.to_owned();
        self.storageMutation("remove empty workspace directories", move |store| store.removeEmptyParents(&path)).await?
    }

    /// Completes an interrupted incoming write before any scan can publish local changes.
    async fn recoverPending(&self, state: &mut ScanState) -> Result<(), String> {
        self.lock.recovered.store(false, Ordering::Release);
        if !state.pendingBatch.is_empty() {
            let errors = Box::pin(self.finishBatch(state, false, true)).await?.into_values().filter_map(Result::err).collect::<Vec<_>>();
            if !errors.is_empty() { return Err(errors.join("; ")); }
        }
        if state.pending.as_ref().is_some_and(|(path, _)| !FileUtils::isPortableFilePath(path)) {
            state.pending = None;
            self.saveStateOnHost(state).await?;
        }
        if let Some((path, next)) = &state.pending {
            let content = match next {
                Some(snapshot) => Some(self.files().readBlob(&snapshot.reference).await?),
                None => None,
            };
            let target = path.clone();
            let destination = self.storageRead("check workspace recovery destination", move |store| store.checkDestination(&target)).await?;
            if let Some(destination) = self.scanRead(destination, path, &mut ScanSkips::default())? {
                self.finishPending(state, content, destination, true, &mut WorkspacePolicyBatch::default()).await?;
            } else if let Some((path, next)) = state.pending.take() {
                state.deferred.insert(path, next);
                self.saveStateOnHost(state).await?;
            }
        }
        self.lock.recovered.store(true, Ordering::Release);
        Ok(())
    }

    /// Publishes already verified bytes and commits the corresponding metadata inventory.
    async fn finishPending(&self, state: &mut ScanState, content: Option<Vec<u8>>, destination: bool, checkpoint: bool, batch: &mut WorkspacePolicyBatch) -> Result<(), String> {
        let Some((path, next)) = state.pending.clone() else {
            return Ok(());
        };
        batch.invalidateRules(&path);
        let target = path.clone();
        let snapshot = next.clone();
        let written = self.storageMutation("write pending workspace file", move |store| {
            store.writePending(&target, snapshot.as_ref(), content.as_deref(), destination, checkpoint)
        }).await?;
        let Some(stamp) = self.scanRead(written, &path, &mut ScanSkips::default())? else {
            state.deferred.insert(path, next);
            state.pending = None;
            return self.saveProgress(state, checkpoint).await;
        };
        batch.recordSize(&path, state, stamp.as_ref().map(|stamp| stamp.size))?;
        let modifiedAt = stamp.as_ref().and_then(|stamp| stamp.modifiedAt);
        match stamp {
            Some(stamp) => { state.files.insert(path.clone(), stamp); }
            None => {
                state.files.remove(&path);
                self.removeEmptyParentsOnHost(&path).await?;
            }
        }
        if checkpoint {
            self.files().indexMaterializedFiles(&[(&path, next.as_ref().map(|snapshot| (&snapshot.reference, modifiedAt)))]).await?;
        }
        state.pending = None;
        self.saveProgress(state, checkpoint).await?;
        if checkpoint && next.is_some() { self.publishMaterialization(); }
        Ok(())
    }

}

impl WorkspaceFileSyncStore {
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

#[cfg(test)]
mod scan_warning_tests {
    use super::*;

    #[test]
    fn warning_history_reports_new_errors_and_repeats_at_interval() {
        let mut history = ScanWarningHistory::default();
        let denied = HostError::from(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        let missing = HostError::from(std::io::Error::from(std::io::ErrorKind::NotFound));
        assert!(history.shouldWarn("a", &denied, 100));
        assert!(!history.shouldWarn("a", &denied, 100 + SCAN_WARNING_INTERVAL_MS - 1));
        assert!(history.shouldWarn("a", &denied, 100 + SCAN_WARNING_INTERVAL_MS));
        assert!(history.shouldWarn("b", &denied, 100 + SCAN_WARNING_INTERVAL_MS));
        assert!(history.shouldWarn("a", &missing, 100 + SCAN_WARNING_INTERVAL_MS));
        assert!(!history.shouldWarn("a", &missing, 100 + SCAN_WARNING_INTERVAL_MS));
        // A backwards wall-clock adjustment must not silence the warning indefinitely.
        assert!(history.shouldWarn("a", &missing, 99));
    }

    #[test]
    fn warning_history_is_bounded_and_evicts_only_diagnostics() {
        let mut history = ScanWarningHistory::default();
        let denied = HostError::from(std::io::Error::from(std::io::ErrorKind::PermissionDenied));
        for index in 0..MAX_SCAN_WARNING_PATHS {
            assert!(history.shouldWarn(&index.to_string(), &denied, index as i64));
        }
        assert!(history.shouldWarn("new", &denied, MAX_SCAN_WARNING_PATHS as i64));
        assert_eq!(history.paths.len(), MAX_SCAN_WARNING_PATHS);
        assert!(!history.shouldWarn("1", &denied, MAX_SCAN_WARNING_PATHS as i64));
        assert!(history.shouldWarn("0", &denied, MAX_SCAN_WARNING_PATHS as i64));
        assert_eq!(history.paths.len(), MAX_SCAN_WARNING_PATHS);
    }
}
