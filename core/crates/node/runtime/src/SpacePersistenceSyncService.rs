#[path = "SyncConsistency.rs"]
mod consistency;

use crate::PeerSync::{PeerSyncMethod, SyncRequest, NODE_SYNC_TARGET};
use futures_util::{stream, StreamExt};
use operit_util::in_flight::{Claim, InFlight};
use tokio::sync::{Semaphore, SemaphorePermit};
use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_link::{fromCoreValue, toCoreValue, CoreCallRequest, CorePushRequest, CoreValue};
use operit_store::sync::SPACE_SYNC_DOMAINS;
use operit_store::SyncOperationStore::SyncReceipt;
use operit_store::CoreSpaceStore::{CoreSpace, CoreSpaceStore};
use operit_store::NetworkControlStore::NetworkControlStore;
use operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore;
use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
use operit_store::RuntimeFileSyncStore::{BlobTransfer, RuntimeFileSyncReference, RuntimeFileSyncStore, SYNC_BLOB_CHUNK_BYTES};
use operit_store::SyncOperationStore::{subscribeSyncMutations, syncMutationRevision, SyncMutationSubscription, SyncOperation, SyncOperationKnowledge};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use operit_store::PreferencesDataStore::StateFlow;
use crate::SpaceSyncProgress::{SpaceSyncObservation, SpaceSyncProgress, SpaceSyncStage, SyncProgressTracker};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Weak};
use arc_swap::{ArcSwap, ArcSwapOption};

use crate::CoreNodeRouter::{CoreNodeLocalRuntime, CoreNodeRouter};

/// Bounds transfer concurrency while each stream assembles at most one chunk.
const SYNC_BLOB_TRANSFER_CONCURRENCY: usize = 8;
/// Wire reservation for the Link request envelope, AEAD tag and frame prefix.
/// One operation above this reservation cannot travel in any single message.
const SYNC_PAGE_ENVELOPE_BYTES: usize = 4 * 1024;
/// Slack kept below the connection ceiling so MessagePack container headers
/// never push a measured page over the transport limit.
const SYNC_PAGE_HEADROOM_BYTES: usize = 64 * 1024;
/// Upper bound on pages one synchronization pass exchanges before yielding.
/// A device that writes continuously must not hold one pass open forever.
const MAX_SYNC_PAGES_PER_PASS: usize = 64;
/// Amortize owner commits for small edits while retaining the export and transport byte limits.
const MAX_SYNC_PAGE_OPERATIONS: usize = 8192;
/// Delay before the first retry of a failed full synchronization pass with one peer.
const PEER_FULL_SYNC_BACKOFF_BASE_MS: i64 = 2_000;
/// Ceiling for the exponential retry delay of one peer's full synchronization pass.
const PEER_FULL_SYNC_BACKOFF_MAX_MS: i64 = 60_000;
/// Polls for app and external-editor changes without putting discovery on app writes.
const WORKSPACE_SCAN_ACTIVE_INTERVAL_MS: u64 = 2_000;
/// Bound idle polling for local edits. Unchanged files
/// reuse metadata and blob references; the five-second ceiling leaves time to apply.
const WORKSPACE_SCAN_IDLE_INTERVAL_MS: u64 = 5_000;
const WORKSPACE_CHANGED: &str = "workspace_changed";
const WORKSPACE_RETRY_POLL: &str = "workspace_retry_poll";

/// Only verified exchange boundaries may become a caller's scheduling baseline.
#[derive(Serialize, Deserialize)]
pub(crate) struct PeerSyncStatus {
    local: Option<String>,
    remote: Option<String>,
    pending: bool,
    streamWait: Option<(String, String)>,
    progress: Option<SpaceSyncProgress>,
}

/// Per-peer scheduling state behind the change-gated synchronization floor.
///
/// Direct pairings first probe their bounded, pairing-authorized snapshot header.
/// Only matching Space authority may proceed to the cheap `syncClockDigest`
/// RPC. Expensive exchanges (Space projection, control log,
/// business replication, blobs) run only when something actually changed for that
/// peer: the remote clock moved, the local synchronized-state summary moved
/// since the last completed pass, or a previous pass failed and its backoff
/// elapsed. Space records advance the journal clock, so every snapshot
/// ingredient is visible to the probe. Third-party control operations learned
/// by projection advance neither clock; the local summary counts them, so the
/// projecting device pushes relayed authority through its own next full pass.
/// Device preference changes have a separate revision and wake the same scheduler
/// without creating business operations.
#[derive(Clone, Default)]
struct PeerSyncGate {
    /// Serialize local and forwarded background passes for this peer.
    execution: Arc<tokio::sync::Mutex<()>>,
    /// The sender callback reports chunks to the current group, never to a later group.
    fileProgress: Weak<TransferProgress>,
    /// Keep independent receiver snapshots for interrupted SQL initializations.
    initializations: BTreeMap<String, consistency::InitializationTransfer>,
    /// Offers and direct pulls share the receiver's data-stream budget for this peer.
    downloadSlots: Option<Arc<Semaphore>>,
    /// A new authenticated route requires a fresh verified exchange even if both probes match.
    carrier: Option<(String, u32)>,
    /// Summarized remote clock observed at the last completed full pass.
    lastRemoteClockSummary: Option<String>,
    /// Local summary captured before the last verified empty-export boundary.
    lastLocalStateSummary: Option<String>,
    /// Consecutive failed full passes; drives the exponential retry delay.
    consecutiveFailures: u32,
    /// Earliest wall-clock time the next full pass may run after a failure.
    nextFullSyncAllowedAt: i64,
    /// Unfinished delivery and new writes can schedule another turn.
    pendingWork: bool,
    /// Defer a moving stream until either probe changes. Never use these inputs as receipts.
    streamWait: Option<(String, String)>,
    /// Inputs of the current or failed pass, separate from the verified clocks.
    attemptedState: Option<(String, String)>,
    /// The failure remains visible until a new pass succeeds.
    correctionError: Option<String>,
}

/// Coverage descriptors are inputs to discovery, separate from the file inventory.
#[derive(Clone, Copy, PartialEq)]
enum BlobPurpose { Coverage, Baseline, Files }

/// Bind stream callbacks to one transfer group, including parallel uploads and downloads.
pub(crate) struct TransferProgress {
    service: SpacePersistenceSyncService,
    peer: String,
    traffic: AtomicI64,
    reused: AtomicI64,
}

impl TransferProgress {
    /// Count accepted payload and already persisted prefixes separately.
    pub(crate) fn report(&self, bytes: i64, prefix: i64, flush: bool) {
        let traffic = self.traffic.fetch_add(bytes, Ordering::Relaxed) + bytes;
        let reused = self.reused.fetch_add(prefix, Ordering::Relaxed) + prefix;
        self.service.state.progress.fileOffset(&self.peer, traffic, reused, flush);
    }
}

impl PeerSyncGate {
    /// Drop connection-scoped trust while retaining unfinished transfers and their cursors.
    fn disconnect(&mut self) {
        self.carrier = None;
        self.lastRemoteClockSummary = None;
        self.lastLocalStateSummary = None;
        self.streamWait = None;
    }

    /// Admit a retry only after its transport backoff.
    fn backoffElapsed(&self, now: i64) -> bool {
        if self.consecutiveFailures == 0 {
            return true;
        }
        now >= self.nextFullSyncAllowedAt
    }
}

/// Computes the exponential retry delay for the given consecutive failure count.
fn peerFullSyncBackoffMs(consecutiveFailures: u32) -> i64 {
    let doubling = consecutiveFailures.saturating_sub(1).min(5);
    std::cmp::min(
        PEER_FULL_SYNC_BACKOFF_BASE_MS.saturating_mul(1_i64 << doubling),
        PEER_FULL_SYNC_BACKOFF_MAX_MS,
    )
}

static SPACE_SYNC_SERVICES: ArcSwapOption<BTreeMap<String, Weak<SpacePersistenceSyncState>>> =
    ArcSwapOption::const_empty();

/// Dropping one run cancels both receivers and detaches only its own subscription.
#[derive(Default)]
struct SyncRun {
    subscription: ArcSwapOption<SyncMutationSubscription>,
    peers: ArcSwapOption<tokio::sync::oneshot::Sender<()>>,
    scanner: ArcSwapOption<tokio::sync::oneshot::Sender<()>>,
}

#[derive(Default)]
struct SyncFailureContext {
    network: bool,
    link: Option<operit_link::CoreLinkError>,
}

tokio::task_local! { static SYNC_FAILURE: std::cell::RefCell<SyncFailureContext>; }

/// Keeps classification and structured diagnostics scoped to one attempt.
/// Box the operation before capturing it so large sync futures do not multiply
/// their stack footprint through task-local and caller state machines.
fn classifySync<T>(operation: impl std::future::Future<Output = Result<T, String>>)
    -> impl std::future::Future<Output = (Result<T, String>, bool, Option<operit_link::CoreLinkError>)> {
    let operation = Box::pin(operation);
    SYNC_FAILURE.scope(std::cell::RefCell::new(SyncFailureContext::default()), async move {
        let result = operation.await;
        let failure = SYNC_FAILURE.with(|failure| std::mem::take(&mut *failure.borrow_mut()));
        let link = failure.link.filter(|error| result.as_ref().err().is_some_and(|message| message.contains(&error.code)));
        (result, failure.network, link)
    })
}

/// Retains transport provenance before the existing application API formats the error.
fn syncLinkError(error: operit_link::CoreLinkError) -> String {
    recordSyncTransportError(&error);
    if crate::PeerProtocol::PeerProtocol::rejectsConnection(&error) {
        error.code
    } else {
        error.to_string()
    }
}

/// Marks transport failures before shared Space helpers format a routed response.
pub(crate) fn recordSyncTransportError(error: &operit_link::CoreLinkError) {
    let network = matches!(error.code.as_str(), "CORE_NODE_UNREACHABLE" | "PEER_LINK_CLOSED" | "PEER_RESPONSE_CLOSED"
        | "PEER_SEND_FAILED" | "PEER_CONNECTION_CLOSED" | "PEER_CONNECT_TIMEOUT" | "PEER_HEARTBEAT_TIMEOUT"
        | "PEER_SYNC_NETWORK_FAILED" | "PEER_SECURITY");
    let _ = SYNC_FAILURE.try_with(|failure| {
        let mut failure = failure.borrow_mut();
        failure.network |= network;
        failure.link = Some(error.clone());
    });
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WorkspaceDiscovery { Due, Full }

struct WorkspaceScanFlight {
    scope: WorkspaceDiscovery,
    result: tokio::sync::OnceCell<Result<usize, String>>,
}

/// Stores the runtime state owned by one CoreNode persistence worker.
struct SpacePersistenceSyncState {
    localRuntime: Arc<CoreNodeLocalRuntime>,
    nodeRouter: CoreNodeRouter,
    spaceStore: CoreSpaceStore,
    synchronizationScheduled: AtomicBool,
    active: ArcSwapOption<SyncRun>,
    synchronizationReasons: ArcSwap<BTreeSet<&'static str>>,
    workspaceScan: tokio::sync::Mutex<Weak<WorkspaceScanFlight>>,
    peerGates: ArcSwap<BTreeMap<String, PeerSyncGate>>,
    downloads: BlobDownloads,
    progress: SyncProgressTracker,
}

/// 通过 Router 与可达的 Space 成员同步持久化数据，不拥有配对、发现或传输。
#[derive(Clone)]
pub struct SpacePersistenceSyncService {
    state: Arc<SpacePersistenceSyncState>,
}

impl SpacePersistenceSyncService {
    /// Creates one persistence service over a concrete local CoreNode.
    pub fn new(
        localRuntime: Arc<CoreNodeLocalRuntime>,
        nodeRouter: CoreNodeRouter,
        spaceStore: CoreSpaceStore,
    ) -> Self {
        let nodeId = nodeRouter.localNodeId();
        let state = Arc::new(SpacePersistenceSyncState {
            localRuntime, nodeRouter, spaceStore,
            synchronizationScheduled: AtomicBool::new(false),
            active: Default::default(),
            synchronizationReasons: Default::default(),
            workspaceScan: tokio::sync::Mutex::new(Weak::new()),
            peerGates: Default::default(),
            downloads: Default::default(),
            progress: SyncProgressTracker::default(),
        });
        loop {
            let current = SPACE_SYNC_SERVICES.load_full();
            if let Some(existing) = current.as_ref().and_then(|map| map.get(&nodeId)).and_then(Weak::upgrade)
                .filter(|existing| existing.localRuntime.sharesApplicationWith(&state.localRuntime)) {
                return Self { state: existing };
            }
            let mut next = current.as_deref().cloned().unwrap_or_default();
            next.retain(|_, entry| entry.strong_count() != 0);
            next.insert(nodeId.clone(), Arc::downgrade(&state));
            let previous = SPACE_SYNC_SERVICES.compare_and_swap(&current, Some(Arc::new(next)));
            let installed = match (&*previous, &current) {
                (None, None) => true,
                (Some(old), Some(expected)) => Arc::ptr_eq(old, expected),
                _ => false,
            };
            if installed { return Self { state }; }
        }
    }

    /// Retries only pure updates and returns the value from the committed peer gate.
    fn updateGate<T>(&self, peer: &str, edit: impl Fn(&mut PeerSyncGate) -> T) -> T {
        let gates = &self.state.peerGates;
        loop {
            let current = gates.load_full();
            let mut next = (*current).clone();
            let result = edit(next.entry(peer.to_owned()).or_default());
            if Arc::ptr_eq(&current, &gates.compare_and_swap(&current, Arc::new(next))) { return result; }
        }
    }

    /// Only the coordinator owns a live byte counter for an authenticated peer.
    pub(crate) fn transferProgress(&self, peer: &str) -> Weak<TransferProgress> {
        self.state.peerGates.load().get(peer).map(|gate| gate.fileProgress.clone()).unwrap_or_default()
    }

    /// Returns the shared local progress without rebuilding topology projections.
    pub(crate) fn progressFlow(&self) -> StateFlow<Vec<SpaceSyncProgress>> {
        self.state.progress.flow()
    }

    /// Returns this peer's current visible coordinator session.
    pub(crate) fn peerProgress(&self, peer: &str) -> Option<SpaceSyncProgress> {
        self.state.progress.peer(peer)
    }

    /// Reads this endpoint's published progress for pairs that exclude the observer.
    pub(crate) fn observedProgress(&self, observer: &str) -> Result<Vec<SpaceSyncObservation>, String> {
        let space = self.state.spaceStore.space()?;
        let local = self.state.nodeRouter.localNodeId();
        Ok(self.state.progress.observations(&space.spaceId, &local, observer)
            .into_iter().filter(|item| space.members.contains(&item.progress.peerNodeId)).collect())
    }

    /// Starts the unique change-triggered persistence synchronizer for this CoreNode.
    pub async fn start(&self) -> Result<(), String> {
        let startedAt = currentTimeMillis();
        self.state.nodeRouter.nodeServices()?;
        self.state.spaceStore.initialize().await?;
        operit_util::AppLogger::AppLogger::v(
            "SpacePersistenceSyncService",
            &format!(
                "space store initialize done elapsedMs={}",
                currentTimeMillis() - startedAt
            ),
        );
        let run = Arc::new(SyncRun::default());
        if self.state.active.compare_and_swap(&None::<Arc<SyncRun>>, Some(run.clone())).is_some() {
            return Ok(());
        }
        let registrationStartedAt = currentTimeMillis();

        let weakState = Arc::downgrade(&self.state);
        let owner = Arc::downgrade(&run);
        let subscription = subscribeSyncMutations(move || {
            let Some(state) = weakState.upgrade() else {
                return;
            };
            if !state.active.load().as_ref().is_some_and(|active| Arc::as_ptr(active) == owner.as_ptr()) { return; }
            let service = SpacePersistenceSyncService { state };
            if let Err(error) = service.scheduleSynchronization("sync_mutation") {
                operit_util::AppLogger::AppLogger::e(
                    "SpacePersistenceSyncService",
                    &format!("Space persistence sync scheduling failed: {error}"),
                );
            }
        });
        run.subscription.store(Some(Arc::new(subscription)));

        for (context, result) in [
            ("workspace scanner", self.startWorkspaceScanner(&run)),
            ("peer change watcher", self.startPeerChangeWatcher(&run)),
        ] {
            if let Err(error) = result {
                operit_util::AppLogger::AppLogger::w("SpacePersistenceSyncService", &format!("{context}: {error}"));
            }
        }
        operit_util::AppLogger::AppLogger::v(
            "SpacePersistenceSyncService",
            &format!(
                "peer availability watcher started elapsedMs={}",
                currentTimeMillis() - registrationStartedAt
            ),
        );
        let synchronizationStartedAt = currentTimeMillis();

        if let Err(error) = self.scheduleSynchronization("service_start") {
            self.state.active.compare_and_swap(&Some(run), None);
            return Err(error);
        }
        operit_util::AppLogger::AppLogger::v(
            "SpacePersistenceSyncService",
            &format!(
                "space sync scheduling done elapsedMs={}",
                currentTimeMillis() - synchronizationStartedAt
            ),
        );
        Ok(())
    }

    /// Stops this CoreNode's persistence synchronizer and detaches its mutation listener.
    pub fn stop(&self) -> Result<(), String> {
        self.state.active.store(None);
        self.state.peerGates.rcu(|gates| {
            let mut next = (**gates).clone();
            for gate in next.values_mut() { gate.disconnect(); }
            next
        });
        self.state.progress.clear();
        Ok(())
    }

    /// Observe shell/editor changes even while peers are offline. Uses the Host scheduler
    /// so desktop, mobile and Web share one lifecycle and stop mechanism.
    fn startWorkspaceScanner(&self, run: &Arc<SyncRun>) -> Result<(), String> {
        let owner = Arc::downgrade(run);
        let weakState = Arc::downgrade(&self.state);
        let (sender, mut stopped) = tokio::sync::oneshot::channel();
        defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeBlockingAsyncTask(
            "core-node-workspace-file-scan",
            Box::new(move || Box::pin(async move {
                let mut intervalMs = WORKSPACE_SCAN_ACTIVE_INTERVAL_MS;
                let mut nextRetention = 0;
                loop {
                    tokio::select! {
                        _ = &mut stopped => break,
                        result = defaultHostRuntimeTaskSchedulerHost().waitForHostRuntimeDelay(intervalMs) => {
                            if result.is_err() { break; }
                        }
                    }
                    let Some(state) = weakState.upgrade() else { break; };
                    if !state.active.load().as_ref().is_some_and(|active| Arc::as_ptr(active) == owner.as_ptr()) { break; }
                    let service = SpacePersistenceSyncService { state };
                    let changes = match service.scanWorkspace(WorkspaceDiscovery::Due).await {
                        Ok(changes) => changes,
                        Err(error) => {
                            operit_util::AppLogger::AppLogger::w("SpacePersistenceSyncService",
                                &format!("Workspace scan failed; no missing-file deletions published: {error}"));
                            0
                        }
                    };
                    // A quiet or offline Space may never exchange clocks. Use the same local
                    // preparation and retention boundary without scheduling a peer exchange.
                    let now = currentTimeMillis();
                    if now >= nextRetention {
                        nextRetention = now.saturating_add(10 * 60_000);
                        if let Err(error) = service.callLocal::<Value>("syncClock", Value::Null).await {
                            operit_util::AppLogger::AppLogger::w("SpacePersistenceSyncService",
                                &format!("Transaction maintenance failed: {error}"));
                        }
                    }
                    // Reclamation belongs to background maintenance, never a file commit.
                    operit_store::SyncOperationStore::SyncOperationStore::new(
                        service.state.localRuntime.runtimeStorageHost(), RUNTIME_SYNC_DIR_PATH,
                    ).collectBlobs(None).await;
                    // A productive round pulls the scanner back to fast polling;
                    // quiet rounds double the interval up to the idle ceiling.
                    intervalMs = if changes > 0 {
                        WORKSPACE_SCAN_ACTIVE_INTERVAL_MS
                    } else {
                        (intervalMs * 2).min(WORKSPACE_SCAN_IDLE_INTERVAL_MS)
                    };
                    // Also retry interrupted transfers even when no new edits occur.
                    let _ = service.scheduleSynchronization(if changes > 0 { WORKSPACE_CHANGED } else { WORKSPACE_RETRY_POLL });
                }
            })),
        ).map_err(|e| e.to_string())?;
        run.scanner.store(Some(Arc::new(sender)));
        Ok(())
    }

    /// Share compatible scans. A forced request must not accept a partial inventory.
    async fn scanWorkspace(&self, scope: WorkspaceDiscovery) -> Result<usize, String> {
        loop {
            let flight = {
                let mut active = self.state.workspaceScan.lock().await;
                active.upgrade().unwrap_or_else(|| {
                    let next = Arc::new(WorkspaceScanFlight { scope, result: tokio::sync::OnceCell::new() });
                    *active = Arc::downgrade(&next);
                    next
                })
            };
            let result = flight.result.get_or_init(|| self.runWorkspaceScan(flight.scope)).await;
            if scope == WorkspaceDiscovery::Due || flight.scope == WorkspaceDiscovery::Full {
                return result.clone();
            }
            let mut active = self.state.workspaceScan.lock().await;
            if active.ptr_eq(&Arc::downgrade(&flight)) { *active = Weak::new(); }
        }
    }

    /// Move the cursor between finite Host file jobs. No executor poll waits for file IO.
    async fn runWorkspaceScan(&self, scope: WorkspaceDiscovery) -> Result<usize, String> {
        let store = self.workspaceFiles();
        let mut pending = None;
        loop {
            let (sender, receiver) = tokio::sync::oneshot::channel();
            let workspace = store.clone();
            defaultHostRuntimeTaskSchedulerHost().scheduleSynchronizationTask(
                "core-node-workspace-file-batch",
                Box::new(move || Box::pin(async move {
                    let reservation = workspace.reserveInventory().await;
                    let result = crate::fault_isolation::operation("workspace file batch", async {
                        let mut store = reservation.begin();
                        match scope {
                            WorkspaceDiscovery::Due => store.scanDueBatch(&mut pending).await,
                            WorkspaceDiscovery::Full => store.scanBatch(&mut pending).await,
                        }
                    }).await;
                    let _ = sender.send((pending, result));
                })),
            ).map_err(|error| error.to_string())?;
            let (nextPending, result) = receiver.await.map_err(|error| error.to_string())?;
            if let Some(changes) = result? { return Ok(changes); }
            pending = nextPending;
            tokio::task::yield_now().await;
        }
    }

    /// Open the inventory belonging to this runtime.
    pub(crate) fn workspaceFiles(&self) -> WorkspaceFileSyncStore {
        WorkspaceFileSyncStore::new(self.state.localRuntime.runtimeStorageHost(), RUNTIME_SYNC_DIR_PATH)
    }

    /// 只消费 runtime 的连接变化；不订阅发现端点，不读取或修改配对记录。
    fn startPeerChangeWatcher(&self, run: &Arc<SyncRun>) -> Result<(), String> {
        let owner = Arc::downgrade(run);
        let mut changes = self.state.nodeRouter.nodeServices()?.peers().subscribePeerChanges();
        let weakState = Arc::downgrade(&self.state);
        let (sender, mut stopped) = tokio::sync::oneshot::channel();
        defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeAsyncTask(
            "core-node-space-peer-changes",
            Box::new(move || Box::pin(async move {
                loop {
                    tokio::select! {
                        _ = &mut stopped => break,
                        event = changes.recv() => {
                            if matches!(event, Err(tokio::sync::broadcast::error::RecvError::Closed)) {
                                break;
                            }
                        }
                    }
                    let Some(state) = weakState.upgrade() else { break; };
                    if !state.active.load().as_ref().is_some_and(|active| Arc::as_ptr(active) == owner.as_ptr()) { break; }
                    if let Err(error) = (SpacePersistenceSyncService { state }).scheduleSynchronization("peer_connection_changed") {
                        operit_util::AppLogger::AppLogger::w(
                            "SpacePersistenceSyncService", &format!("Peer change sync scheduling failed: {error}"));
                    }
                }
            })),
        ).map_err(|error| error.to_string())?;
        run.peers.store(Some(Arc::new(sender)));
        Ok(())
    }

    /// Exchanges Space projections through direct pairings, then synchronizes every reachable member.
    pub async fn synchronizeOnce(&self) -> Result<(), String> {
        // A manual request can recheck storage repaired outside the journal.
        self.state.peerGates.rcu(|gates| {
            let mut next = (**gates).clone();
            for gate in next.values_mut() { gate.pendingWork |= gate.correctionError.is_some(); }
            Arc::new(next)
        });
        self.synchronizeCycle(Some(WorkspaceDiscovery::Full)).await
    }

    /// Discover local changes before exchange only when the trigger requests it.
    async fn synchronizeCycle(&self, scanWorkspace: Option<WorkspaceDiscovery>) -> Result<(), String> {
        let control = NetworkControlStore::new(self.state.localRuntime.runtimeStorageHost())?;
        control.initializeCurrentSpace().await?;
        let space = self.state.spaceStore.initialize().await?;
        self.state.progress.retain(&space.spaceId, &space.members);
        // A shared removal takes effect before any exchange: when the replayed
        // policy no longer admits this device it retires itself here, and a
        // duplicate delivery of the same command is a no-op.
        {
            let service = crate::RuntimeRemoteLinkService::RuntimeRemoteLinkService::newWithRouter(
                (*self.state.localRuntime).clone(), self.state.nodeRouter.clone());
            if let Err(error) = service.retireRemovedDevice().await {
                operit_util::AppLogger::AppLogger::w(
                    "SpacePersistenceSyncService",
                    &format!("Removed-device retirement check failed: {error}"),
                );
            }
        }
        let mut errors = Vec::new();
        if let Some(scope) = scanWorkspace {
            if let Err(error) = self.scanWorkspace(scope).await {
                errors.push(error);
            }
        }
        let services = self.state.nodeRouter.nodeServices()?;
        let activePeers = services.peers().activePeerNodeIds().map_err(|error| error.to_string())?;
        let localNodeId = self.state.nodeRouter.localNodeId();
        services.peers().publishConnectionState().await.map_err(|error| error.to_string())?;
        let service = crate::RuntimeRemoteLinkService::RuntimeRemoteLinkService::newWithRouter(
            (*self.state.localRuntime).clone(), self.state.nodeRouter.clone());
        if let Err(error) = crate::fault_isolation::operation("deliver Space departures",
            crate::NodeSpaceService::space_departure::synchronize(&service)).await { errors.push(error); }
        let localStateSummary = self.localStateSummary().await?;
        let mut cycleDecisions = BTreeMap::<String, bool>::new();
        let membershipBeforeExchange = self.state.spaceStore.space()?.members.into_iter().collect::<BTreeSet<_>>();
        // An authenticated carrier is duplex. The listener must reconcile its
        // inbound peers too before using the old member projection for routing.
        for peerNodeId in services.peers().pairedPeers().map_err(|error| error.to_string())?.into_iter().map(|peer| peer.nodeId) {
            if !activePeers.contains(&peerNodeId) { continue; }
            match control.nodeIsDisconnected(&peerNodeId) {
                Ok(false) => {},
                Ok(true) => continue,
                Err(error) => { errors.push(format!("Peer {peerNodeId} connection policy: {error}")); continue; }
            }
            let (projection, networkFailure, _) = classifySync(crate::fault_isolation::operation(&format!("Peer {peerNodeId} Space projection"),
                async {
                    if !self.pairedPeerPassRequired(&peerNodeId, &localStateSummary, &mut cycleDecisions).await? {
                        return Ok(None);
                    }
                    self.exchangePairedDeviceSpaceProjection(&peerNodeId).await.map(Some)
                })).await;
            let sameSpace = match projection {
                Ok(Some(sameSpace)) => sameSpace,
                Ok(None) => continue,
                Err(error) => {
                    self.recordPeerFailure(&peerNodeId, networkFailure, &error);
                    cycleDecisions.insert(peerNodeId.clone(), false);
                    errors.push(format!("CoreNode {peerNodeId} Space projection exchange: {error}"));
                    continue;
                }
            };
            // A paired peer outside the Space membership has no business
            // replication pass; the projection exchange was its whole pass.
            if !sameSpace || !membershipBeforeExchange.contains(&peerNodeId) {
                self.recordPeerPassCompleted(&peerNodeId, false).await?;
                cycleDecisions.insert(peerNodeId.clone(), false);
            }
        }
        let space = self.state.spaceStore.space()?;
        self.state.progress.retain(&space.spaceId, &space.members);
        for targetNodeId in space.members {
            if targetNodeId == localNodeId {
                continue;
            }
            let reachable = match self.state.nodeRouter.nodeIsReachable(&targetNodeId) {
                Ok(reachable) => reachable,
                Err(error) => { errors.push(format!("Peer {targetNodeId} reachability: {error}")); continue; }
            };
            if !reachable {
                if self.state.peerGates.load().get(&targetNodeId).is_some_and(|gate| gate.carrier.is_some()) {
                    self.updateGate(&targetNodeId, PeerSyncGate::disconnect);
                }
                self.state.progress.disconnected(&targetNodeId);
                continue;
            }
            match self.peerPassRequired(&targetNodeId, &localStateSummary, &mut cycleDecisions).await {
                Ok(true) => {}
                Ok(false) => continue,
                Err(error) => { errors.push(format!("Peer {targetNodeId} sync probe: {error}")); continue; }
            }
            if let Err(error) = self
                .synchronizeReachablePeerForReason(targetNodeId.clone(), MAX_SYNC_PAGE_OPERATIONS, "change_gate", false)
                .await
            {
                errors.push(format!(
                    "CoreNode {} reachable persistence sync: {error}",
                    targetNodeId
                ));
                continue;
            }
        }
        if !errors.is_empty() {
            return Err(errors.join(" | "));
        }
        Ok(())
    }

    /// Test entry point for an explicit peer pass.
    #[cfg(test)]
    pub(crate) async fn synchronizeReachablePeer(
        &self,
        targetNodeId: String,
        limit: usize,
    ) -> Result<(), String> {
        self.synchronizeReachablePeerForReason(targetNodeId, limit, "direct_request", true).await
    }

    /// Verify materialized content on the two executors, independently of the background peer queue.
    pub(crate) async fn prepareChatHandoff(&self, chatId: &str, owner: &str, target: &str) -> Result<(), String> {
        let local = self.state.nodeRouter.localNodeId();
        let args = json!({"chatId":chatId});
        let mut progress = true;
        for _ in 0..=MAX_SYNC_PAGES_PER_PASS {
            let (source, destination) = tokio::try_join!(
                self.callSide::<Option<String>>(owner, owner == local, PeerSyncMethod::SyncChatContext, args.clone()),
                self.callSide::<Option<String>>(target, target == local, PeerSyncMethod::SyncChatContext, args.clone()),
            )?;
            let expected = source.ok_or("Core switch aborted: source chat is missing")?;
            if destination.as_ref() == Some(&expected) { return Ok(()); }
            if !progress { break; }
            progress = false;
            // A third device issuing the change relays the previous owner's edits before the target's.
            for peer in [owner, target] {
                if peer == local { continue; }
                progress |= self.exchangeChatIncrements(peer, chatId).await?;
            }
        }
        Err("Core switch aborted: target chat context is incomplete".into())
    }

    /// Exchange only missing originals for this chat, preserving concurrent edits on either device.
    async fn exchangeChatIncrements(&self, peer: &str, chatId: &str) -> Result<bool, String> {
        if !self.storageReplicationAllowed(peer)? { return Err("Chat synchronization requires storage access".into()); }
        let (local, remote) = tokio::try_join!(
            self.callSide::<SyncReceipt>(peer, true, PeerSyncMethod::SyncChatReceipt, json!({})),
            self.callSide::<SyncReceipt>(peer, false, PeerSyncMethod::SyncChatReceipt, json!({})),
        )?;
        local.validate()?;
        remote.validate()?;
        let (outgoing, incoming) = tokio::try_join!(
            self.callSide::<Vec<SyncOperation>>(peer, true, PeerSyncMethod::SyncChatOperations, json!({"chatId":chatId,"clock":remote})),
            self.callSide::<Vec<SyncOperation>>(peer, false, PeerSyncMethod::SyncChatOperations, json!({"chatId":chatId,"clock":local})),
        )?;
        if outgoing.is_empty() && incoming.is_empty() { return Ok(false); }
        for (toLocal, page) in [(false, outgoing), (true, incoming)] {
            if page.is_empty() { continue; }
            if page.iter().any(|op| !op.addressesChat(chatId)) { return Err("Unexpected operation in chat handoff".into()); }
            let exported = if toLocal { BTreeSet::new() } else { exportedOperationIds(&page) };
            self.synchronizeRequiredBlobs(peer, &page, &exported).await?;
            let sizes = syncOperationWireSizes(&page)?;
            for chunk in syncPageChunks(&page, &sizes, self.state.nodeRouter.maxPeerMessageBytes())? {
                if !self.storageReplicationAllowed(peer)? { return Err("Chat synchronization requires storage access".into()); }
                self.callSide::<()>(peer, toLocal, PeerSyncMethod::SyncApplyChatOperations,
                    json!({"chatId":chatId,"operations":chunk})).await?;
            }
        }
        Ok(true)
    }

    /// Subscribe after ownership is installed. Workspace work cannot delay a chat or undo its binding.
    pub(crate) fn scheduleChatFiles(&self, chatId: String, target: String) {
        let sync = self.clone();
        let result = defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeAsyncTask("route-chat-files", Box::new(move || {
            Box::pin(async move {
                let local = target == sync.state.nodeRouter.localNodeId();
                if let Err(error) = sync.callSide::<()>(&target, local, PeerSyncMethod::SyncPrepareChatFiles,
                    json!({"chatId":chatId})).await {
                    operit_util::AppLogger::AppLogger::w("CoreRouteTrace", &format!("route_change.files_failed chatId={chatId} target={target} error={error}"));
                }
            })
        }));
        if let Err(error) = result {
            operit_util::AppLogger::AppLogger::w("CoreRouteTrace", &format!("route_change.files_schedule_failed error={error}"));
        }
    }

    /// Recheck the peer gate after acquiring its synchronization slot.
    async fn synchronizeReachablePeerForReason(
        &self,
        targetNodeId: String,
        limit: usize,
        trigger: &'static str,
        force: bool,
    ) -> Result<(), String> {
        if limit == 0 { return Err("sync limit must be greater than 0".into()); }
        if targetNodeId == self.state.nodeRouter.localNodeId() { return Ok(()); }
        let execution = self.updateGate(&targetNodeId, |gate| gate.execution.clone());
        let requestedAt = currentTimeMillis();
        let _guard = execution.lock().await;
        if force {
            self.connectionGate(&targetNodeId)?;
        } else if !self.peerPassRequired(
            &targetNodeId, &self.localStateSummary().await?, &mut BTreeMap::new()).await? {
            return Ok(());
        }
        let startedAt = currentTimeMillis();
        operit_util::AppLogger::AppLogger::i("SpacePersistenceSyncService", &format!(
            "sync_pass.start target={targetNodeId} trigger={trigger} limit={limit} queuedMs={}",
            startedAt - requestedAt));
        let space = self.state.spaceStore.space()?;
        self.state.progress.retain(&space.spaceId, &space.members);
        self.state.progress.begin(&targetNodeId, &space.spaceId);
        if self.state.peerGates.load().get(&targetNodeId).is_some_and(|gate|
            gate.lastRemoteClockSummary.is_none() && gate.attemptedState.is_some() && gate.correctionError.is_none()) {
            self.state.progress.connected(&targetNodeId);
        }
        let context = format!("Peer {targetNodeId} persistence synchronization");
        let pass = classifySync(crate::fault_isolation::operation(&context, self.synchronizePeer(&targetNodeId, limit, force)));
        tokio::pin!(pass);
        let (result, networkFailure, linkFailure) = if let Some(delayMs) = self.state.progress.revealDelayMs(&targetNodeId) {
            tokio::select! {
                biased;
                result = &mut pass => result,
                delay = defaultHostRuntimeTaskSchedulerHost().waitForHostRuntimeDelay(delayMs) => {
                    if delay.is_ok() { self.state.progress.reveal(&targetNodeId); }
                    pass.await
                }
            }
        } else { pass.await };
        match &result {
            Ok(allowed) => {
                self.recordPeerPassCompleted(&targetNodeId, *allowed).await?;
                let pending = self.state.peerGates.load()
                    .get(&targetNodeId).is_some_and(|gate| gate.pendingWork);
                operit_util::AppLogger::AppLogger::i("SpacePersistenceSyncService", &format!(
                    "sync_pass.done target={targetNodeId} trigger={trigger} businessReplication={allowed} pending={pending} elapsedMs={}",
                    currentTimeMillis() - startedAt));
                if *allowed && pending {
                    self.state.progress.finish(&targetNodeId, true, None, None, None);
                } else {
                    if *allowed { self.state.progress.finish(&targetNodeId, false, None, None, None); }
                    self.state.progress.remove(&targetNodeId);
                }
            }
            Err(error) => {
                self.recordPeerFailure(&targetNodeId, networkFailure, error);
                let retryAt = self.state.peerGates.load()
                    .get(&targetNodeId).filter(|gate| gate.consecutiveFailures > 0).map(|gate| gate.nextFullSyncAllowedAt);
                operit_util::AppLogger::AppLogger::w("SpacePersistenceSyncService", &format!(
                    "sync_pass.failed target={targetNodeId} trigger={trigger} retryAt={retryAt:?} elapsedMs={} error={error}",
                    currentTimeMillis() - startedAt));
                let details = linkFailure.and_then(|failure| failure.details)
                    .and_then(|details| operit_link::fromCoreValue(details).ok());
                self.state.progress.finish(&targetNodeId, false, retryAt, Some(error.clone()), details);
            }
        }
        // A pass can revoke membership or storage authority while it is running.
        let space = self.state.spaceStore.space()?;
        self.state.progress.retain(&space.spaceId, &space.members);
        result.map(|_| ())
    }

    /// Validate the peer protocol before exchanging persistent state.
    async fn checkPeerProtocol(&self, peer: &str) -> Result<(), String> {
        let protocol: crate::PeerProtocol::PeerProtocol = callRemote(&self.state.nodeRouter,
            peer, PeerSyncMethod::Protocol, Value::Null).await?;
        protocol.requireCompatible().map_err(syncLinkError)
    }

    /// Forward demand only; the coordinator owns all paging and application.
    async fn requestCoordinator(&self, targetNodeId: &str, limit: usize) -> Result<PeerSyncStatus, String> {
        let request = callRemote::<PeerSyncStatus>(&self.state.nodeRouter, targetNodeId,
            PeerSyncMethod::SyncRequest, json!(SyncRequest { limit }));
        tokio::pin!(request);
        let mut progress_interval_ms = if self.peerProgress(targetNodeId).is_some() { 500 } else { 3_000 };
        loop {
            tokio::select! { biased;
                result = &mut request => return result,
                delay = defaultHostRuntimeTaskSchedulerHost().waitForHostRuntimeDelay(progress_interval_ms) => {
                    delay.map_err(|e|e.to_string())?;
                    let progress = tokio::select! { biased;
                        result = &mut request => return result,
                        progress = callRemote::<Option<SpaceSyncProgress>>(&self.state.nodeRouter,
                            targetNodeId,PeerSyncMethod::SyncProgress,Value::Null) => progress?,
                    };
                    if let Some(progress) = progress {
                        // Hidden/short passes stay quiet; visible work gets responsive feedback.
                        progress_interval_ms = 500;
                        self.state.progress.mirror(targetNodeId,&progress);
                    }
                }
            }
        }
    }

    /// Exchanges preferences after the business receipts so those receipts cannot acknowledge unsent edits.
    async fn synchronizePeer(&self, targetNodeId: &str, limit: usize, force: bool) -> Result<bool, String> {
        if !self.state.nodeRouter.nodeIsReachable(targetNodeId)? {
            return Err(syncLinkError(operit_link::CoreLinkError::new("CORE_NODE_UNREACHABLE", format!(
                "synchronization target is not reachable in the current device space: {targetNodeId}"
            ))));
        }
        let storageReplicationAllowed = self.storageReplicationAllowed(targetNodeId)?;
        if storageReplicationAllowed { self.checkPeerProtocol(targetNodeId).await?; }
        if storageReplicationAllowed && self.state.nodeRouter.localNodeId().as_str() > targetNodeId {
            let status = self.requestCoordinator(targetNodeId, limit).await?;
            if let Some(progress) = status.progress { self.state.progress.mirror(targetNodeId,&progress); }
            self.updateGate(targetNodeId, |gate| {
                gate.lastLocalStateSummary = status.remote.clone();
                gate.lastRemoteClockSummary = status.local.clone();
                gate.pendingWork = status.pending;
                gate.streamWait = status.streamWait.as_ref().map(|(remote, local)| (local.clone(), remote.clone()));
            });
            return self.storageReplicationAllowed(targetNodeId);
        }
        // Authority updates must still reach non-storage members (including
        // grants/revocations); they do not advance business replication clocks.
        let protocol = projectionProtocol(&self.state.nodeRouter, targetNodeId).await?;
        let control = NetworkControlStore::new(self.state.localRuntime.runtimeStorageHost())?;
        if protocol.as_ref().is_some_and(|protocol| protocol.snapshotPaging) {
            // The endpoint already provides a bounded authority export. Use it
            // for reachable-member passes too; requesting the entire log again
            // forces a second full reply into its constrained heap. Projection
            // observation still validates all authority before preference sync.
            self.exchangePairedDeviceSpaceProjection(targetNodeId).await?;
        } else {
            let request = serviceCallRequest(&self.state.nodeRouter,
                crate::NodeSpaceService::NODE_SPACE_CONTROL_TARGET, "exchange",
                serde_json::to_value(control.currentSpaceOperations()?).map_err(|error| error.to_string())?)?;
            if let Some(protocol) = &protocol {
                crate::NodeSpaceService::space_projection::requireRoutedRequestFits(&request,
                    &self.state.spaceStore.space()?.spaceId, &self.state.nodeRouter.localNodeId(),
                    targetNodeId, 4, protocol.maxMessageBytes)?;
            }
            let response = self.state.nodeRouter.callNode(targetNodeId.to_string(), request).await;
            let remote = crate::NodeSpaceService::decodeControlExchange(response.result.map_err(|error| {
                syncLinkError(error.clone()); error
            }))?;
            control.projectPeerControlOperations(targetNodeId, &remote).await?;
            self.applyRemovedMemberEffects(&remote).await?;
        }
        // Business receipts include the preference mutation boundary. Capture
        // them before exchanging preferences: an edit counted by a receipt must
        // still reach the peer, while later edits reopen the existing gate.
        let businessReplication = if self.storageReplicationAllowed(targetNodeId)? {
            self.validateReachableDeviceSpace(targetNodeId).await?;
            self.synchronizeDomains(targetNodeId, limit, SPACE_SYNC_DOMAINS, force).await?
        } else { false };
        // Small device-owned preferences are available to every admitted member;
        // their clocks and payloads are separate from business replica clocks.
        if businessReplication && !self.state.peerGates.load().get(targetNodeId).is_some_and(|g| g.pendingWork) {
            self.state.progress.stage(targetNodeId, SpaceSyncStage::Preferences);
        }
        let preferenceStore = operit_store::DevicePreferencesStore::DevicePreferencesStore::new(self.state.localRuntime.runtimeStorageHost());
        let preferenceScope = self.state.spaceStore.space()?.spaceId;
        // Every member receives its own configuration. Storage providers also
        // exchange the local device's configuration as a backup; lightweight
        // endpoints must not accumulate other devices' preference files.
        let mut preferenceNodes = vec![targetNodeId.to_string()];
        if self.storageReplicationAllowed(targetNodeId)? {
            preferenceNodes.push(self.state.nodeRouter.localNodeId());
        }
        for preferenceNodeId in preferenceNodes {
            let preferences = preferenceStore.read(&preferenceScope, &preferenceNodeId)?;
            let request = serviceCallRequest(&self.state.nodeRouter,
                crate::NodeSpaceService::NODE_SPACE_CONTROL_TARGET, "exchangePreferences",
                serde_json::to_value(preferences).map_err(|e| e.to_string())?)?;
            let response = self.state.nodeRouter.callNode(targetNodeId.to_string(), request).await;
            let preferences: operit_store::DevicePreferencesStore::DevicePreferences = decodeCoreResponse(response.result.map_err(syncLinkError)?)?;
            if preferences.spaceId != preferenceScope || preferences.nodeId != preferenceNodeId
                || self.state.spaceStore.space()?.spaceId != preferenceScope
                || !control.currentState()?.memberNodeIds.iter().any(|node| node == targetNodeId)
                || control.nodeIsDisconnected(targetNodeId)? {
                return Err("Device preference response scope changed".into());
            }
            preferenceStore.merge(&preferences).await?;
        }
        Ok(businessReplication)
    }

    /// Applies the local effects of removals that just reached this device
    /// through any path: the member projection shrinks for devices the
    /// replayed policy still excludes, and each removal operation forgets the
    /// pairing credentials it revoked exactly once, whichever delivery
    /// carried it here.
    async fn applyRemovedMemberEffects(&self, operations: &[SyncOperation]) -> Result<(), String> {
        let service = crate::RuntimeRemoteLinkService::RuntimeRemoteLinkService::newWithRouter(
            (*self.state.localRuntime).clone(), self.state.nodeRouter.clone());
        crate::NodeSpaceService::space_join::applyRemovedMemberLocalEffects(&service, operations).await
    }

    /// Checks whether both endpoints are authorized storage providers.
    pub(crate) fn storageReplicationAllowed(&self, targetNodeId: &str) -> Result<bool, String> {
        match self.state.nodeRouter.requirePeerStorageProviders(
            &self.state.nodeRouter.localNodeId(), targetNodeId,
        ) {
            Ok(()) => Ok(true),
            Err(error) if error.code == "SPACE_STORAGE_PERMISSION_DENIED" => Ok(false),
            Err(error) => Err(error.to_string()),
        }
    }

    /// Publishes local outboxes before comparing the same boundary advertised to peers.
    async fn localStateSummary(&self) -> Result<String, String> {
        let store = operit_store::SyncOperationStore::SyncOperationStore::new(
            self.state.localRuntime.runtimeStorageHost(), RUNTIME_SYNC_DIR_PATH);
        store.publishPreferenceOutboxes().await.map_err(|e|e.to_string())?;
        let value: Value = self.callLocal("syncClockDigest", serde_json::json!({})).await?;
        let digest = value.get("digest").and_then(Value::as_str).ok_or("Local sync clock digest is missing")?;
        Ok(format!("digest:{digest}"))
    }

    /// Checks pairing-authorized authority metadata before any Space-scoped clock probe.
    async fn pairedPeerPassRequired(
        &self,
        peer: &str,
        localStateSummary: &str,
        cycleDecisions: &mut BTreeMap<String, bool>,
    ) -> Result<bool, String> {
        if self.state.peerGates.load()
            .get(peer).is_some_and(|gate| !gate.backoffElapsed(currentTimeMillis())) {
            cycleDecisions.insert(peer.to_owned(), false);
            return Ok(false);
        }
        let header: crate::NodeSpaceService::space_projection::SnapshotHeader = callRemoteService(
            &self.state.nodeRouter, peer, crate::NodeSpaceService::NODE_SPACE_TARGET,
            "snapshotHeader", Value::Null).await?;
        let local = self.state.spaceStore.space()?;
        let manifest = NetworkControlStore::new(self.state.localRuntime.runtimeStorageHost())?
            .spaceControlManifest(&local.spaceId).await?;
        if header.space != local || !header.departures.is_empty() || header.controlRevision != manifest.revision {
            // A changed authority boundary must be reconciled through the pairing.
            // A scoped clock RPC here would reject the very exit that repairs it.
            cycleDecisions.insert(peer.to_owned(), true);
            return Ok(true);
        }
        self.peerPassRequired(peer, localStateSummary, cycleDecisions).await
    }

    /// Bind both explicit passes and background probes to the current authenticated route.
    fn connectionGate(&self, targetNodeId: &str) -> Result<PeerSyncGate, String> {
        let mut gate = self.state.peerGates.load().get(targetNodeId).cloned().unwrap_or_default();
        if gate.backoffElapsed(currentTimeMillis()) {
            if let Some(route) = self.state.nodeRouter.nodeRoutePlan(targetNodeId)? {
                let hop = route.firstHop();
                let generation = self.state.nodeRouter.nodeServices()?.peers().watchGeneration(hop).map_err(|e|e.to_string())?;
                if !gate.carrier.as_ref().is_some_and(|(id, current)| id == hop && *current == generation) {
                    gate = self.updateGate(targetNodeId, |gate| {
                        gate.disconnect();
                        gate.carrier = Some((hop.into(), generation));
                        gate.clone()
                    });
                }
            }
        }
        Ok(gate)
    }

    /// Decides once per cycle whether this cycle must run a full synchronization
    /// pass with one peer, probing its clock when no cheaper signal decides.
    async fn peerPassRequired(
        &self,
        targetNodeId: &str,
        localStateSummary: &str,
        cycleDecisions: &mut BTreeMap<String, bool>,
    ) -> Result<bool, String> {
        if let Some(decision) = cycleDecisions.get(targetNodeId) {
            return Ok(*decision);
        }
        let gate = self.connectionGate(targetNodeId)?;
        let mut reasons = Vec::new();
        let decision = if !gate.backoffElapsed(currentTimeMillis()) {
            false
        } else if gate.pendingWork && gate.streamWait.is_none() {
            reasons.push("pending_work");
            true
        } else if gate.consecutiveFailures > 0 && gate.correctionError.is_none() {
            // Retry the failed exchange after the backoff has elapsed.
            reasons.push("failure_retry");
            true
        } else if !self.storageReplicationAllowed(targetNodeId)? {
            // Non-storage members never enter replication traffic: probing
            // them would only draw a denial, so keep exchanging directly.
            reasons.push("authority_only");
            true
        } else {
            let (probe, networkFailure, _) = classifySync(self.probeRemoteClockSummary(targetNodeId)).await;
            match probe {
                Ok(summary) => {
                    let inputs = (localStateSummary.to_owned(), summary);
                    if let Some(wait) = &gate.streamWait {
                        if wait != &inputs { reasons.push("stream_inputs_changed"); }
                    } else if gate.correctionError.is_some() {
                        if gate.attemptedState.as_ref().is_some_and(|previous| previous != &inputs) {
                            reasons.push("failed_inputs_changed");
                        }
                    } else {
                        if gate.lastRemoteClockSummary.is_none() { reasons.push("no_remote_baseline"); }
                        else if gate.lastRemoteClockSummary.as_ref() != Some(&inputs.1) { reasons.push("remote_clock_changed"); }
                        if gate.lastLocalStateSummary.is_none() { reasons.push("no_local_baseline"); }
                        else if gate.lastLocalStateSummary.as_deref() != Some(localStateSummary) { reasons.push("local_state_changed"); }
                    }
                    // A pass can fail before the first receipt, including on the requesting peer.
                    if !reasons.is_empty() || (gate.correctionError.is_some() && gate.attemptedState.is_none()) {
                        self.updateGate(targetNodeId, |gate| {
                            gate.attemptedState = Some(inputs.clone());
                            if gate.correctionError.is_some() && !reasons.is_empty() { gate.pendingWork = true; }
                        });
                    }
                    !reasons.is_empty()
                }
                Err(error) => {
                    if !networkFailure { return Err(error); }
                    self.recordPeerPassFailed(targetNodeId);
                    operit_util::AppLogger::AppLogger::w("SpacePersistenceSyncService", &format!(
                        "sync_gate.probe_failed target={targetNodeId} networkFailure={networkFailure} retryDelayMs={} error={error}",
                        peerFullSyncBackoffMs(gate.consecutiveFailures.saturating_add(1))));
                    false
                }
            }
        };
        if decision {
            operit_util::AppLogger::AppLogger::i("SpacePersistenceSyncService", &format!(
                "sync_gate.required target={targetNodeId} reasons={} failures={} pending={}",
                reasons.join(","), gate.consecutiveFailures, gate.pendingWork));
        }
        cycleDecisions.insert(targetNodeId.to_string(), decision);
        Ok(decision)
    }

    /// Reads the constant-size clock digest used by the peer change gate.
    async fn probeRemoteClockSummary(&self, targetNodeId: &str) -> Result<String, String> {
        let value: Value = callRemote(
            &self.state.nodeRouter,
            targetNodeId,
            PeerSyncMethod::SyncClockDigest,
            Value::Null,
        ).await?;
        value.get("digest")
            .and_then(Value::as_str)
            .filter(|digest| !digest.is_empty())
            .map(|digest| format!("digest:{digest}"))
            .ok_or_else(|| "remote synchronization clock digest is missing".to_string())
    }

    /// Resets retry state without promoting an unverified or pre-pass change probe.
    async fn recordPeerPassCompleted(&self, targetNodeId: &str, businessReplication: bool) -> Result<(), String> {
        self.updateGate(targetNodeId, |gate| {
            if !businessReplication || !gate.pendingWork { gate.initializations.clear(); }
            if !businessReplication { gate.disconnect(); }
            gate.consecutiveFailures = 0;
            gate.nextFullSyncAllowedAt = 0;
            gate.correctionError = None;
            gate.attemptedState = None;
        });
        Ok(())
    }

    /// Coalesces an authenticated peer's wakeup on the same pair coordinator and local gate.
    pub(crate) async fn synchronizeRequestedPeer(&self, target: String, limit: usize) -> Result<PeerSyncStatus, operit_link::CoreLinkError> {
        use operit_link::CoreLinkError;
        if self.state.nodeRouter.localNodeId() >= target { return Err(CoreLinkError::internal("Synchronization request targets the wrong coordinator")); }
        let result = self.synchronizeReachablePeerForReason(target.clone(), limit,
            "peer_request", false).await;
        let gates = self.state.peerGates.load();
        let gate = gates.get(&target).ok_or_else(||CoreLinkError::internal("Synchronization gate missing"))?;
        if let Err(error) = result { return Err(CoreLinkError::new(if gate.consecutiveFailures > 0 { "PEER_SYNC_NETWORK_FAILED" } else { "PEER_SYNC_CORRECTION_FAILED" }, error)); }
        if gate.consecutiveFailures > 0 { return Err(CoreLinkError::new("PEER_SYNC_NETWORK_FAILED", "Peer synchronization is waiting for connection")); }
        if let Some(error) = &gate.correctionError { return Err(CoreLinkError::new("PEER_SYNC_CORRECTION_FAILED", error.clone())); }
        Ok(PeerSyncStatus { local: gate.lastLocalStateSummary.clone(), remote: gate.lastRemoteClockSummary.clone(), pending: gate.pendingWork,
            streamWait: gate.streamWait.clone(), progress: self.peerProgress(&target) })
    }

    /// Records one failed full pass and arms the exponential retry backoff.
    fn recordPeerPassFailed(&self, targetNodeId: &str) {
        let now = currentTimeMillis();
        self.updateGate(targetNodeId, |gate| {
            gate.consecutiveFailures = gate.consecutiveFailures.saturating_add(1);
            gate.nextFullSyncAllowedAt = now + peerFullSyncBackoffMs(gate.consecutiveFailures);
        });
    }

    /// Only a transport failure arms a timer. A failed business pass needs changed inputs.
    fn recordPeerFailure(&self, target: &str, network: bool, error: &str) {
        if network { self.recordPeerPassFailed(target); return; }
        self.updateGate(target, |gate| {
            gate.correctionError = Some(error.to_owned());
            gate.streamWait = None;
            gate.pendingWork = false;
            gate.consecutiveFailures = 0;
            gate.nextFullSyncAllowedAt = 0;
        });
    }

    /// Test support: clears one peer's failure backoff so the retry path can
    /// be exercised without waiting out the real delay.
    #[cfg(test)]
    pub(crate) fn testExpirePeerSyncBackoff(&self, targetNodeId: &str) {
        self.updateGate(targetNodeId, |gate| gate.nextFullSyncAllowedAt = 0);
    }

    /// Keeps partially materialized work eligible without delaying healthy data behind it.
    fn recordPendingWork(&self, targetNodeId: &str, stage: &str, report: &Value) {
        let pending = report.get("pending").and_then(Value::as_u64).unwrap_or(0);
        let errors = report.get("errors").and_then(Value::as_array);
        let side = match stage {
            "local receipt" | "local apply" => "local",
            "remote receipt" | "remote apply" => "remote",
            _ => stage,
        };
        self.state.progress.report(targetNodeId, side,
            pendingOperationIds(report), if side == "local" || side == "remote" { pending } else { 0 },
            errors.into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect());
        if pending > 0 || errors.is_some_and(|errors| !errors.is_empty()) {
            self.updateGate(targetNodeId, |gate| gate.pendingWork = true);
            operit_util::AppLogger::AppLogger::w(
                "SpacePersistenceSyncService",
                &format!(
                    "sync_exchange.partial target={targetNodeId} stage={stage} pending={pending} errors={errors:?}"
                ),
            );
        }
    }

    /// Capture both durable clocks together; only these can become a gate baseline.
    async fn exchangeClocks(&self, peer: &str) -> Result<((Value, Value), (String, String)), String> {
        self.state.progress.checked(peer, SpaceSyncStage::Checking);
        self.state.progress.stage(peer, SpaceSyncStage::Receipts);
        let (remote, local) = tokio::join!(
            callRemote::<Value>(&self.state.nodeRouter, peer, PeerSyncMethod::SyncClock, Value::Null),
            self.callLocal::<Value>("syncClock", Value::Null),
        );
        let pair = (local?, remote?);
        for (side, clock) in [("local", &pair.0), ("remote", &pair.1)] {
            validateSyncReceipt(clock, side)?;
            self.recordPendingWork(peer, side, clock);
        }
        // Capture before export. A write during a failed pass must still reopen the gate.
        let inputs = (clockStateSummary(&pair.0)?, clockStateSummary(&pair.1)?);
        self.updateGate(peer, |gate| gate.attemptedState = Some(inputs.clone()));
        self.state.progress.checked(peer, SpaceSyncStage::Receipts);
        Ok((pair, inputs))
    }

    /// Request the pending bodies advertised by both peers.
    async fn syncPendingBodies(&self, peer: &str, local: &Value, remote: &Value) -> Result<bool, String> {
        let left: Vec<RuntimeFileSyncReference> = serde_json::from_value(local["pendingBlobs"].clone()).map_err(|e| e.to_string())?;
        let right: Vec<RuntimeFileSyncReference> = serde_json::from_value(remote["pendingBlobs"].clone()).map_err(|e| e.to_string())?;
        self.synchronizeRequestedBlobs(peer, left, right).await
    }

    /// Advances one independent group without acknowledging failures in another group.
    #[allow(non_snake_case)]
    async fn synchronizeDomains(
        &self,
        targetNodeId: &str,
        limit: usize,
        domains: &[&str],
        force: bool,
    ) -> Result<bool, String> {
        let mut seen = BTreeSet::new();
        let mut boundary = None;
        let mut failed = BTreeMap::<String, BTreeSet<String>>::new();
        let mut pendingBodies = false;
        let mut cleanClocks = false;
        let mut pages = 0;
        let mut drained = false;
        let mut firstInputs = None;
        let mut streamWait = None;
        loop {
            let mut cursor = None;
            let mut prefetched = None;
            let mut remaining = None;
            loop {
                if !self.storageReplicationAllowed(targetNodeId)? { return Ok(false); }
                pages += 1;
                let exchange: Result<PageStep, String> = async {
                    // Final verification must observe fresh durable state on both peers.
                    let fresh = cursor.is_none();
                    let (local, remote) = match cursor.take() {
                        Some(pair) => pair,
                        None => {
                            let (pair, inputs) = self.exchangeClocks(targetNodeId).await?;
                            cleanClocks = pair.0["errors"] == json!([]) && pair.1["errors"] == json!([]);
                            pendingBodies = self.syncPendingBodies(targetNodeId, &pair.0, &pair.1).await?;
                            // A normal edit after the first inventory must still reopen the gate.
                            if pages == 1 { firstInputs = Some(inputs.clone()); }
                            streamWait = (firstInputs.as_ref() == Some(&inputs) && !pendingBodies && cleanClocks
                                && pair.0["pending"] == 0 && pair.1["pending"] == 0
                                && (pair.0["streamingCheckpoint"] == true || pair.1["streamingCheckpoint"] == true))
                                .then_some(inputs);
                            boundary = Some(pair.clone());
                            pair
                        }
                    };
                    self.state.progress.stage(targetNodeId, SpaceSyncStage::Inventory);
                    let progress = pages == 1;
                    let localQuery = exportClock(&local, progress);
                    let remoteQuery = exportClock(&remote, progress);
                    let (remotePage, localPage) = tokio::join!(
                        callRemote::<SyncOperationPage>(&self.state.nodeRouter, targetNodeId, PeerSyncMethod::SyncOperationsSince,
                            json!({"clock":localQuery,"domains":domains,"limit":limit})),
                        async {
                            match prefetched.take() {
                                Some(page) => page,
                                None => self.callLocal::<SyncOperationPage>("syncOperationsSince",
                                    json!({"clock":remoteQuery,"domains":domains,"limit":limit})).await,
                            }
                        },
                    );
                    let (localPage, remotePage) = (localPage.inspect_err(|_| boundary = None)?,
                        remotePage.inspect_err(|_| boundary = None)?);
                    if progress {
                        let backlog = localPage.report["remaining"].as_u64().zip(remotePage.report["remaining"].as_u64())
                            .map(|(a,b)|a.saturating_add(b));
                        self.state.progress.backlog(targetNodeId, backlog, 0);
                        self.state.progress.checked(targetNodeId, SpaceSyncStage::Inventory);
                        remaining = backlog;
                    }
                    self.recordPendingWork(targetNodeId, "local export", &localPage.report);
                    self.recordPendingWork(targetNodeId, "remote export", &remotePage.report);
                    let mut errors = Vec::new();
                    for (side, report) in [("local receipt", &local), ("remote receipt", &remote),
                        ("local export", &localPage.report), ("remote export", &remotePage.report)] {
                        for key in ["errors", "progressErrors"] {
                            errors.extend(report[key].as_array().into_iter().flatten().filter_map(Value::as_str)
                                .map(|error| format!("{side}: {error}")));
                        }
                    }
                    // A partial inventory may deliver healthy records once, never seal a boundary.
                    if !errors.is_empty() { boundary = None; }
                    let mut owners = BTreeMap::<String, String>::new();
                    for report in [&localPage.report, &remotePage.report] {
                        if let Some(routes) = report.get("owners") { owners.extend(serde_json::from_value::<BTreeMap<String,String>>(routes.clone()).map_err(|e|e.to_string())?); }
                    }
                    let localExported = exportedOperationIds(&localPage.operations);
                    let remoteExported = exportedOperationIds(&remotePage.operations);
                    let operations = mergeSyncOperations(localPage.operations, remotePage.operations)?;
                    let empty = operations.is_empty();
                    if empty && !errors.is_empty() { return Err(errors.join("; ")); }
                    if errors.is_empty() && !empty && !pageAddsNewOperations(&mut seen, &operations) {
                        return Ok(if fresh { PageStep::Verify } else { PageStep::Continue });
                    }
                    if empty && !fresh {
                        drained = !force;
                        return Ok(PageStep::Continue);
                    }

                    // A fresh nonempty export after draining the batch is new work, not
                    // evidence of drift. Never repair or advance a gate on that boundary.
                    if drained && fresh && !empty && errors.is_empty() && failed.is_empty() {
                        return Ok(PageStep::Pending);
                    }
                    let sizes = syncOperationWireSizes(&operations)?;
                    // A page missing its original bytes cannot authorize repair or acknowledgement.
                    self.synchronizeRequiredBlobs(targetNodeId, &operations, &localExported)
                        .await.inspect_err(|_| boundary = None)?;
                    // Receiving edits on this page does not prevent staging immutable bodies for
                    // the next one. Only a confirmed page can advance the temporary export cursor.
                    let nextRemaining = remaining.map(|count| count.saturating_sub(operations.len() as u64));
                    let readAhead = errors.is_empty() && !force && pages < MAX_SYNC_PAGES_PER_PASS
                        && failed.is_empty() && !localExported.is_empty()
                        && nextRemaining.is_some_and(|count| count > 0);
                    let (applied, next) = tokio::join!(biased;
                        self.applySynchronizedOperationBatch(targetNodeId, &operations, &sizes,
                            &owners, &localExported, &remoteExported, &mut failed),
                        async {
                            if !readAhead || !self.storageReplicationAllowed(targetNodeId)? {
                                return Ok::<_, String>(None);
                            }
                            let receipt = pageCursor(&remote, &operations)?;
                            let query = exportClock(&receipt, false);
                            let page = self.callLocal::<SyncOperationPage>("syncOperationsSince",
                                json!({"clock":query,"domains":domains,"limit":limit})).await;
                            if let Ok(candidate) = &page {
                                if candidate.report["errors"] == json!([]) && !candidate.operations.is_empty()
                                    && !candidate.operations.iter().any(SyncOperation::isSqlInitialization)
                                    && self.storageReplicationAllowed(targetNodeId)? {
                                    // Presence is checked again on the merged page. A dropped cursor
                                    // leaves only independently verified content-addressed bytes.
                                    self.synchronizeRequiredBlobs(targetNodeId, &candidate.operations, &BTreeSet::new()).await?;
                                }
                            }
                            Ok(Some((receipt, page)))
                        },
                    );
                    if !errors.is_empty() {
                        if let Err(error) = applied { errors.push(error); }
                        return Err(errors.join("; "));
                    }
                    let confirmed = applied? && failed.is_empty();
                    let next = next.inspect_err(|_| boundary = None)?;
                    if empty { return Ok(PageStep::Verify); }

                    boundary = None;
                    remaining = nextRemaining;
                    // Counts only bound the turn. Completion still requires a fresh empty
                    // export and matching consistency reports on both endpoints.
                    // Unknown progress cannot authorize an unbounded series of fresh exports.
                    drained = confirmed && remaining.is_none_or(|count| count == 0) && !force;
                    let more = remaining.is_some_and(|count| count > 0) || localExported.len() >= limit || remoteExported.len() >= limit;
                    if confirmed && more && !drained {
                        let remoteCursor = match next {
                            Some((receipt, page)) => {
                                prefetched = Some(page);
                                receipt
                            }
                            None => pageCursor(&remote, &operations)?,
                        };
                        cursor = Some((pageCursor(&local, &operations)?, remoteCursor));
                    }
                    Ok(PageStep::Continue)
                }.await;
                // A capped pass must resume before advancing the verified boundary.
                match exchange {
                    Ok(PageStep::Continue) if pages < MAX_SYNC_PAGES_PER_PASS => continue,
                    Ok(PageStep::Verify) => break,
                    Ok(PageStep::Pending) => return self.deferSynchronization(targetNodeId, streamWait),
                    Ok(PageStep::Continue) => return self.deferSynchronization(targetNodeId, None),
                    Err(error) => {
                        // Neither a cursor nor an incomplete transfer provides a repair boundary.
                        let abort = SYNC_FAILURE.try_with(|failure| {
                            let failure = failure.borrow();
                            failure.network || failure.link.as_ref().is_some_and(|e| e.code == "PEER_SYNC_RECEIPT_INVALID")
                        }).unwrap_or(false);
                        // Only identified, rejected originals have an owner that can be repaired.
                        if abort || boundary.is_none() || failed.is_empty() { return Err(error); }
                        self.recordPendingWork(targetNodeId, "incremental exchange", &json!({"errors":[error]}));
                        break;
                    }
                }
            }
            // Only a durable exchange boundary can authorize a consistency decision.
            if !self.storageReplicationAllowed(targetNodeId)? { return Ok(false); }
            let (local, remote) = boundary.take().ok_or("Missing durable synchronization boundary")?;
            self.state.progress.stage(targetNodeId, SpaceSyncStage::Verifying);
            let outcome = self.synchronizeConsistency(targetNodeId, (&local, &remote), &mut failed).await?;
            if outcome.canDefer(force, cleanClocks && failed.is_empty()) {
                return self.deferSynchronization(targetNodeId, streamWait);
            }
            if outcome != consistency::Consistency::Complete {
                if pages >= MAX_SYNC_PAGES_PER_PASS {
                    return Err(format!("Peer {targetNodeId} did not reach a stable exchange boundary in {pages} pages"));
                }
                seen.clear();
                continue;
            }
            let localSummary = clockStateSummary(&local)?;
            let remoteSummary = clockStateSummary(&remote)?;
            self.updateGate(targetNodeId, |gate| {
                gate.pendingWork = pendingBodies;
                gate.streamWait = None;
                gate.lastLocalStateSummary = Some(localSummary.clone());
                gate.lastRemoteClockSummary = Some(remoteSummary.clone());
            });
            return Ok(true);
        }
    }

    /// Keep unfinished work pending without scheduling a tight loop on live checkpoints.
    fn deferSynchronization(&self, targetNodeId: &str, streamWait: Option<(String, String)>) -> Result<bool, String> {
        if !self.storageReplicationAllowed(targetNodeId)? { return Ok(false); }
        self.updateGate(targetNodeId, |gate| {
            gate.pendingWork = true;
            gate.streamWait = streamWait.clone();
        });
        if streamWait.is_none() { self.scheduleSynchronization("pending_work")?; }
        Ok(true)
    }

    /// Applies one transport page on both peers, split into messages that fit
    /// the connection ceiling, preserving every original operation boundary.
    #[allow(non_snake_case)]
    async fn applySynchronizedOperationBatch(
        &self,
        targetNodeId: &str,
        operations: &[SyncOperation],
        sizes: &[usize],
        owners: &BTreeMap<String, String>,
        localExported: &BTreeSet<String>,
        remoteExported: &BTreeSet<String>,
        failed: &mut BTreeMap<String, BTreeSet<String>>,
    ) -> Result<bool, String> {
        let mut applied = true;
        if !self.storageReplicationAllowed(targetNodeId)? { return Ok(false); }
        if !operations.is_empty() { self.state.progress.records(targetNodeId, 0); }
        let chunks = if operations.is_empty() { vec![operations] }
            else { syncPageChunks(operations, sizes, self.state.nodeRouter.maxPeerMessageBytes())? };
        for chunk in chunks {
            let toRemote = exportedOperations(chunk, localExported);
            let toLocal = exportedOperations(chunk, remoteExported);
            // Empty calls still replay each side's existing pending journal.
            let (remote, local) = tokio::join!(
                callRemote::<Value>(&self.state.nodeRouter, targetNodeId, PeerSyncMethod::SyncApplyOperations, SyncOperationBatch { operations: &toRemote }),
                self.callLocal::<Value>("syncApplyOperations", SyncOperationBatch { operations: &toLocal }),
            );
            if !self.storageReplicationAllowed(targetNodeId)? { return Ok(false); }
            let mut errors = Vec::new();
            let mut pending = BTreeSet::new();
            for (side, result, delivered) in [("remote", remote, &toRemote), ("local", local, &toLocal)] {
                let failedIds = match result {
                    Ok(report) => {
                        self.recordPendingWork(targetNodeId, &format!("{side} apply"), &report);
                        applied &= report["pending"] == 0 && report["applied"] == delivered.len() as u64
                            && !report["skipped"].as_u64().is_some_and(|count| count > 0);
                        pending.extend(pendingOperationIds(&report));
                        errors.extend(report["errors"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned));
                        report["failedOperationIds"].as_array().into_iter().flatten().filter_map(Value::as_str).map(str::to_owned).collect::<Vec<_>>()
                    }
                    Err(error) => {
                        if SYNC_FAILURE.try_with(|failure| failure.borrow().network).unwrap_or(false) { return Err(error); }
                        errors.push(format!("{side} apply: {error}"));
                        delivered.iter().map(|op|op.opId.clone()).collect()
                    },
                };
                for id in failedIds {
                    let owner = owners.get(&id).ok_or_else(||format!("Failed transaction has no correction owner: {id}"))?;
                    failed.entry(owner.clone()).or_default().insert(id);
                }
            }
            if !errors.is_empty() { return Err(errors.join("; ")); }
            let confirmed = chunk.iter().map(|operation| operation.opId.as_str())
                .filter(|id| !pending.contains(*id)).map(str::to_owned).collect::<Vec<_>>();
            if !chunk.is_empty() { self.state.progress.records(targetNodeId, confirmed.len()); }
            self.state.progress.confirmRecords(targetNodeId, &confirmed);
        }
        Ok(applied)
    }

    /// Exchanges authenticated Device Space projections and reports whether business sync is allowed.
    #[allow(non_snake_case)]
    pub(crate) async fn exchangePairedDeviceSpaceProjection(
        &self,
        peerNodeId: &str,
    ) -> Result<bool, String> {
        let protocol = projectionProtocol(&self.state.nodeRouter, peerNodeId).await?;
        let service = crate::RuntimeRemoteLinkService::RuntimeRemoteLinkService::newWithRouter(
            (*self.state.localRuntime).clone(), self.state.nodeRouter.clone());
        let mut referenceRevision = None;
        let remote = if protocol.as_ref().is_some_and(|protocol| protocol.snapshotPaging) {
            let (revision, snapshot) = crate::NodeSpaceService::space_projection::readSnapshot(&service, peerNodeId).await?;
            referenceRevision = Some(revision);
            snapshot
        } else {
            callRemoteService(&self.state.nodeRouter, peerNodeId,
                crate::NodeSpaceService::NODE_SPACE_TARGET, "snapshot", Value::Null).await?
        };
        let remoteSpaceId = remote.space.spaceId.clone();
        let remoteHasDepartures = !remote.departures.is_empty();
        let snapshotControlOperations = remote.controlOperations.clone();
        service.observePeerSpaceSnapshot(peerNodeId, remote).await?;
        self.applyRemovedMemberEffects(&snapshotControlOperations).await?;
        let local = crate::NodeSpaceService::peerSpaceSnapshotForPeer(&service, peerNodeId).await?;
        let useReference = protocol.as_ref().is_some_and(|protocol| protocol.projectionReference)
            && referenceRevision.is_some() && local.space.spaceId == remoteSpaceId
            && !remoteHasDepartures && local.departures.is_empty()
            && crate::NodeSpaceService::space_projection::sameControlOperations(
                &local.controlOperations, &snapshotControlOperations);
        drop(snapshotControlOperations);
        let (method, arguments) = if useReference {
            use crate::NodeSpaceService::space_projection::ProjectionObservation;
            let observation = ProjectionObservation { controlRevision: referenceRevision.unwrap(),
                space: local.space, deviceProfiles: local.deviceProfiles, topology: local.topology };
            ("observeSpaceProjection", serde_json::to_value(observation))
        } else {
            ("observeSpaceSnapshot", serde_json::to_value(local))
        };
        let request = serviceCallRequest(&self.state.nodeRouter,
            crate::NodeSpaceService::NODE_SPACE_TARGET, method,
            arguments.map_err(|error| error.to_string())?)?;
        if let Some(protocol) = &protocol {
            crate::NodeSpaceService::space_projection::requireRoutedRequestFits(&request,
                &self.state.spaceStore.space()?.spaceId, &self.state.nodeRouter.localNodeId(),
                peerNodeId, 0, protocol.maxMessageBytes)?;
        }
        let response = self.state.nodeRouter.callNode(peerNodeId.to_owned(), request).await;
        let remoteSpace: CoreSpace = decodeCoreResponse(response.result.map_err(syncLinkError)?)?;
        Ok(self.state.spaceStore.space()?.spaceId == remoteSpace.spaceId)
    }

    /// Validates that one reachable CoreNode belongs to the same synchronized Device Space.
    #[allow(non_snake_case)]
    async fn validateReachableDeviceSpace(&self, targetNodeId: &str) -> Result<(), String> {
        let localSpace = self.state.spaceStore.initialize().await?;
        let remoteSpace: CoreSpace = callRemote(
            &self.state.nodeRouter,
            targetNodeId,
            PeerSyncMethod::DeviceSpace,
            Value::Null,
        )
        .await?;
        if !remoteSpace
            .members
            .iter()
            .any(|member| member == targetNodeId)
        {
            return Err(
                "route synchronization target is not present in its announced device space"
                    .to_string(),
            );
        }
        if !remoteSpace
            .members
            .iter()
            .any(|member| member == &self.state.nodeRouter.localNodeId())
        {
            return Err(
                "route synchronization source is not present in the target device space"
                    .to_string(),
            );
        }
        if localSpace.spaceId != remoteSpace.spaceId {
            return Err(format!(
                "route synchronization space mismatch: local={}, target={}",
                localSpace.spaceId, remoteSpace.spaceId
            ));
        }
        Ok(())
    }

    /// Transfers every content-addressed blob required by a synchronization page.
    async fn synchronizeRequiredBlobs(
        &self,
        targetNodeId: &str,
        operations: &[SyncOperation],
        localExported: &BTreeSet<String>,
    ) -> Result<(), String> {
        let mut references = Vec::new();
        let mut sources = BTreeMap::<String, Vec<String>>::new();
        let mut baseline = false;
        for value in operations {
            // Managed files first exchange metadata. Each receiving device's
            // syncClock requests only subscribed, policy-eligible bodies.
            if WorkspaceFileSyncStore::owns(value) && value.payload.get("transactionBlob").is_none() { continue; }
            if let Some(blocks) = RuntimeFileSyncStore::chatBlockReferences(value)? {
                baseline = true;
                for block in blocks {
                    sources.entry(block.contentHash.clone()).or_default().push(value.opId.clone());
                    references.push(block);
                }
                continue;
            }
            let Some(reference) = RuntimeFileSyncStore::requiredBlob(value)? else { continue };
            if value.isSqlInitialization() {
                // Reuse the sealed V1 chat blob across peers and retries. New edits travel as
                // separate operations, so no per-peer frozen database or delta is needed.
                let chat = value.domain == "chat";
                if !(chat && value.schemaVersion == 1) && !self.prepareInitialization(
                    targetNodeId, localExported.contains(&value.opId), value, &reference).await? {
                    continue;
                }
                baseline |= chat;
            }
            let ids = sources.entry(reference.contentHash.clone()).or_default();
            if ids.len() < 2 { ids.push(value.opId.clone()); }
            references.push(reference);
        }
        self.synchronizeBlobReferences(targetNodeId, references, &sources,
            if baseline { BlobPurpose::Baseline } else { BlobPurpose::Files }).await
    }

    /// Overlaps independent blob transfers on the existing multiplexed channel with bounded buffers.
    /// The attribution map names the operations requiring each hash so a full
    /// transfer logs which original or correction snapshot demanded it.
    async fn synchronizeBlobReferences(
        &self,
        targetNodeId: &str,
        references: Vec<RuntimeFileSyncReference>,
        attribution: &BTreeMap<String, Vec<String>>,
        purpose: BlobPurpose,
    ) -> Result<(), String> {
        let references = references.into_iter()
            .map(|reference|((reference.contentHash.clone(),reference.size),reference))
            .collect::<BTreeMap<_,_>>().into_values().collect::<Vec<_>>();
        if references.is_empty() { return Ok(()); }
        let probe = if purpose == BlobPurpose::Baseline { SpaceSyncStage::ChatHistory } else { SpaceSyncStage::FileList };
        self.state.progress.stage(targetNodeId, probe.clone());
        let (remote,local) = tokio::join!(biased;
            self.blobPresence(targetNodeId,&references,false), self.blobPresence(targetNodeId,&references,true));
        let mut errors = Vec::new();
        let mut pending = Vec::new();
        let mut present = BTreeSet::new();
        for ((reference,local),remote) in references.iter().zip(local?).zip(remote?) {
            match local.and_then(|local| remote.map(|remote| (local, remote))) {
                Ok((true,true)) => { present.insert(reference.contentHash.as_str()); },
                Ok((false,false)) => errors.push(format!("blob {} is missing from both direct peers",reference.contentHash)),
                Ok((local,_)) => {
                    let ops = attribution.get(&reference.contentHash)
                        .map(|ids| ids.join(",")).unwrap_or_else(|| "receipt".to_string());
                    operit_util::AppLogger::AppLogger::i("CoreSyncTrace", &format!(
                        "sync_blobs.required target={targetNodeId} hash={} bytes={} holder={} ops={}",
                        reference.contentHash.get(..12).unwrap_or(&reference.contentHash), reference.size, if local {"local"} else {"remote"}, ops));
                    pending.push((reference,local));
                },
                Err(error) => errors.push(error),
            }
        }
        self.state.progress.verifiedFiles(targetNodeId, &present);
        if errors.is_empty() { self.state.progress.checked(targetNodeId, probe); }
        errors.extend(self.transferBlobs(targetNodeId, pending, purpose).await?);
        if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
    }

    /// Downloads only requested bodies offered by this peer; metadata relays need not hold them.
    async fn synchronizeRequestedBlobs(
        &self, target: &str, local: Vec<RuntimeFileSyncReference>, remote: Vec<RuntimeFileSyncReference>,
    ) -> Result<bool, String> {
        if local.is_empty() && remote.is_empty() { return Ok(false); }
        self.state.progress.stage(target, SpaceSyncStage::FileList);
        let (localSources, remoteSources) = tokio::join!(biased;
            self.blobPresence(target, &remote, true), self.blobPresence(target, &local, false));
        let mut transfers = BTreeMap::new();
        for (requests, sources, localSource) in [(local, remoteSources?, false), (remote, localSources?, true)] {
            for (reference, available) in requests.into_iter().zip(sources) {
                if available? { transfers.insert((reference.contentHash.clone(), localSource), reference); }
            }
        }
        let transferred = !transfers.is_empty();
        let pending = transfers.iter().map(|((_, source), reference)| (reference, *source)).collect();
        self.state.progress.checked(target, SpaceSyncStage::FileList);
        let errors = self.transferBlobs(target, pending, BlobPurpose::Files).await?;
        if !errors.is_empty() { return Err(errors.join("; ")); }
        Ok(transferred)
    }

    /// Sends selected carriers through the same bounded, verified transfer path.
    async fn transferBlobs(&self, target: &str, pending: Vec<(&RuntimeFileSyncReference, bool)>, purpose: BlobPurpose) -> Result<Vec<String>, String> {
        if pending.is_empty() { return Ok(Vec::new()); }
        let size = pending.iter().try_fold(0i64, |size, (reference,_)|
            size.checked_add(reference.size).ok_or("Synchronization blob batch size overflow"))?;
        let batch = pending.iter().map(|(r, local)| ((r.contentHash.clone(), *local), r.size)).collect();
        let (mut to_remote, mut to_local) = (Vec::new(), Vec::new());
        for (reference, local) in pending {
            if local { to_remote.push(reference); } else { to_local.push(reference); }
        }
        let progress = Arc::new(TransferProgress {
            service: self.clone(), peer: target.to_owned(), traffic: AtomicI64::new(0), reused: AtomicI64::new(0),
        });
        if purpose != BlobPurpose::Coverage {
            self.updateGate(target, |gate| gate.fileProgress = Arc::downgrade(&progress));
            self.state.progress.beginFile(target, batch, size, purpose == BlobPurpose::Baseline);
        }
        // Offers carry metadata only. The receiver schedules actual streams after deduplication.
        let groups = to_remote.chunks(512).map(|batch| (batch, true))
            .chain(to_local.chunks(512).map(|batch| (batch, false)));
        let mut errors = groups.map(|(batch, source)| self.transferBlobBatch(target, batch, source))
            .collect::<stream::FuturesUnordered<_>>()
            .filter_map(|result| async move { result.err() }).collect::<Vec<_>>().await;
        // Flush even if the following presence probe fails during a disconnect.
        if purpose != BlobPurpose::Coverage && progress.traffic.load(Ordering::Relaxed) > 0 { progress.report(0, 0, true); }
        let (remote, local) = tokio::join!(
            self.blobPresence(target, &to_remote, false),
            self.blobPresence(target, &to_local, true));
        let mut present = BTreeSet::new();
        for (references, presence) in [(&to_remote, remote?), (&to_local, local?)] {
            for (reference, persisted) in references.iter().zip(presence) {
                match persisted {
                    Ok(true) => { present.insert(reference.contentHash.as_str()); },
                    Ok(false) => errors.push(format!("CoreNode did not persist synchronization blob {}", reference.contentHash)),
                    Err(error) => errors.push(error),
                }
            }
        }
        if purpose != BlobPurpose::Coverage {
            self.state.progress.verifiedFiles(target, &present);
        }
        Ok(errors)
    }

    /// Checks one page in one dispatch per endpoint, retaining individual blob failures.
    async fn blobPresence(&self, target: &str, references: &[impl Serialize], local: bool) -> Result<Vec<Result<bool,String>>,String> {
        if references.is_empty() { return Ok(Vec::new()); }
        let presence: Vec<Result<bool, String>> = self.callSide(target, local, PeerSyncMethod::SyncBlobExists,
            json!({"references":references})).await?;
        if presence.len() != references.len() { return Err("Blob presence response length differs".into()); }
        Ok(presence)
    }

    /// Both directions go through the receiver before the sender reads any file contents.
    async fn transferBlobBatch(&self, peer: &str, batch: &[&RuntimeFileSyncReference], localSource: bool) -> Result<(), String> {
        self.state.nodeRouter.requirePeerStorageProviders(&self.state.nodeRouter.localNodeId(), peer)
            .map_err(|error| error.to_string())?;
        let size = batch.iter().map(|reference| reference.size).sum::<i64>();
        let transferred = if localSource {
            callRemote::<i64>(&self.state.nodeRouter, peer, PeerSyncMethod::SyncOfferBlobs,
                json!({"references": batch})).await?
        } else {
            self.requestBlobsFrom(peer, batch).await?
        };
        if !(0..=size).contains(&transferred) { return Err("Invalid synchronization transfer size".into()); }
        Ok(())
    }

    /// Dispatch ready batches independently of batches that only subscribe to other peers.
    pub(crate) async fn requestBlobsFrom(&self, peer: &str, batch: &[&RuntimeFileSyncReference]) -> Result<i64, String> {
        let files = RuntimeFileSyncStore::new(self.state.localRuntime.runtimeStorageHost(), RUNTIME_SYNC_DIR_PATH);
        let slots = self.updateGate(peer, |gate| gate.downloadSlots
            .get_or_insert_with(|| Arc::new(Semaphore::new(SYNC_BLOB_TRANSFER_CONCURRENCY))).clone());
        let mut references = batch.to_vec();
        let mut requests = blobBatches(&mut references)
            .map(|group| self.requestBlobBatch(peer, &files, &slots, group))
            .collect::<stream::FuturesUnordered<_>>();
        let mut received = 0i64;
        let mut errors = Vec::new();
        while let Some(result) = requests.next().await {
            match result {
                Ok(bytes) => received = received.checked_add(bytes).ok_or("Synchronization blob batch size overflow")?,
                Err(error) => errors.push(error),
            }
        }
        if errors.is_empty() { Ok(received) } else { Err(errors.join("; ")) }
    }

    /// Recheck shared files after the current owner finishes or cancels.
    async fn requestBlobBatch(&self, peer: &str, files: &RuntimeFileSyncStore, slots: &Semaphore,
        batch: &[&RuntimeFileSyncReference]) -> Result<i64, String> {
        let mut pending = batch.to_vec();
        let mut received = 0i64;
        while !pending.is_empty() {
            let request = self.state.downloads.plan(files, slots, &pending).await?;
            if !request.manifest.is_empty() {
                self.state.nodeRouter.requirePeerStorageProviders(&self.state.nodeRouter.localNodeId(), peer)
                    .map_err(|e| e.to_string())?;
                let prefix = request.manifest.iter().map(|item| item.offset).sum::<i64>();
                if let Some(group) = self.transferProgress(peer).upgrade() {
                    group.report(0, prefix, true);
                }
                callRemote::<()>(&self.state.nodeRouter, peer, PeerSyncMethod::SyncSendBlobs,
                    json!({"references": request.manifest})).await?;
                received = received.checked_add(request.bytes).ok_or("Synchronization blob batch size overflow")?;
            }
            pending = request.remaining().await;
        }
        Ok(received)
    }

    /// Pin and stream only the verified receiver's missing ranges.
    pub(crate) async fn sendBlobsTo(&self, targetNodeId: &str, manifest: &[BlobTransfer]) -> Result<(), String> {
        let localFiles = RuntimeFileSyncStore::new(self.state.localRuntime.runtimeStorageHost(), RUNTIME_SYNC_DIR_PATH);
        let references = manifest.iter().map(|item| &item.reference).collect::<Vec<_>>();
        localFiles.prepareBlobReads(&references).await?;
        let progress = self.transferProgress(targetNodeId);
        let prefix = manifest.iter().map(|item| item.offset).sum::<i64>();
        if let Some(group) = progress.upgrade() { group.report(0, prefix, true); }
        let report = |bytes| {
            if let Some(group) = progress.upgrade() { group.report(bytes, 0, false); }
        };
        let request = CorePushRequest::new(operit_link::nextCoreRouteRequestId("space-persistence-blob"), NODE_SYNC_TARGET, "syncReceiveBlobs")
            .withArgs(toCoreValue(json!({"references":manifest})).map_err(|error| error.to_string())?);
        let mut push = self.state.nodeRouter.openPushNode(targetNodeId.to_string(), request).await
            .map_err(syncLinkError)?;
        let mut buffer = Vec::with_capacity(SYNC_BLOB_CHUNK_BYTES);
        for transfer in manifest {
            let reference = &transfer.reference;
            let path = localFiles.blobStoragePath(reference).await?;
            let mut offset = transfer.offset;
            if offset > 0 {
                operit_util::AppLogger::AppLogger::i("CoreSyncTrace", &format!(
                    "sync_blobs.resume target={targetNodeId} hash={} offset={offset} remaining={}", reference.contentHash, reference.size - offset));
            }
            while offset < reference.size {
                let chunk = self.state.localRuntime.runtimeStorageHost()
                    .readBytesRange(&path, offset as u64,
                        (reference.size - offset).min((SYNC_BLOB_CHUNK_BYTES - buffer.len()) as i64) as usize)
                    .map_err(|error| error.to_string())?;
                let length = i64::try_from(chunk.len()).map_err(|error| error.to_string())?;
                if length == 0 || length > reference.size - offset {
                    return Err(format!("Invalid synchronization blob chunk: hash={} offset={offset} length={length} size={}", reference.contentHash, reference.size));
                }
                buffer.extend_from_slice(&chunk);
                offset += length;
                if buffer.len() == SYNC_BLOB_CHUNK_BYTES {
                    self.state.nodeRouter.requirePeerStorageProviders(&self.state.nodeRouter.localNodeId(), targetNodeId)
                        .map_err(|error| error.to_string())?;
                    push.send(CoreValue::Bytes(std::mem::take(&mut buffer).into())).await.map_err(syncLinkError)?;
                    report(SYNC_BLOB_CHUNK_BYTES as i64);
                }
            }
        }
        self.state.nodeRouter.requirePeerStorageProviders(&self.state.nodeRouter.localNodeId(), targetNodeId)
            .map_err(|error| error.to_string())?;
        if !buffer.is_empty() {
            let length = buffer.len() as i64;
            push.send(CoreValue::Bytes(buffer.into())).await.map_err(syncLinkError)?;
            report(length);
        }
        push.close().await.map_err(syncLinkError)?;
        Ok(())
    }

    /// Coalesces join, storage and connectivity changes into the existing worker.
    pub(crate) fn scheduleSynchronization(&self, reason: &'static str) -> Result<(), String> {
        let Some(run) = self.state.active.load_full() else { return Ok(()); };
        self.state.synchronizationReasons.rcu(|current| {
            let mut next = (**current).clone();
            next.insert(reason);
            next
        });
        if self
            .state
            .synchronizationScheduled
            .swap(true, Ordering::AcqRel)
        {
            return Ok(());
        }
        let service = self.clone();
        // The sync pass performs synchronous storage work between its remote awaits.
        let scheduleResult = defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeBlockingAsyncTask(
            "core-node-space-persistence-sync",
            Box::new(move || {
                Box::pin(async move {
                    if service.state.active.load().is_none() {
                        service
                            .state
                            .synchronizationScheduled
                            .store(false, Ordering::Release);
                        return;
                    }
                    let reasons = service.state.synchronizationReasons.swap(Arc::default());
                    // Discovery runs on its own timer. Network changes and journal notifications
                    // exchange committed operations without repeating a filesystem walk.
                    let scanWorkspace = if reasons.contains("space_joined") {
                        Some(WorkspaceDiscovery::Full)
                    } else if reasons.contains("service_start") {
                        Some(WorkspaceDiscovery::Due)
                    } else { None };
                    let reasons = reasons.iter().copied().collect::<Vec<_>>().join(",");
                    let synchronizedRevision = syncMutationRevision();
                    let syncStartedAt = currentTimeMillis();
                    let localNodeId = service.state.nodeRouter.localNodeId();
                    operit_util::AppLogger::AppLogger::v_with_level(
                        "SpacePersistenceSyncService",
                        &format!(
                            "sync_cycle.start local={} revision={} triggers={}",
                            localNodeId, synchronizedRevision, reasons
                        ),
                        operit_util::AppLogger::VERBOSE_LEVEL_5,
                    );
                    match crate::fault_isolation::operation("Space synchronization pass", service.synchronizeCycle(scanWorkspace)).await {
                        Ok(()) => {
                            operit_util::AppLogger::AppLogger::v_with_level(
                                "SpacePersistenceSyncService",
                                &format!(
                                    "sync_cycle.done local={} revision={} elapsedMs={}",
                                    localNodeId,
                                    synchronizedRevision,
                                    currentTimeMillis() - syncStartedAt
                                ),
                                operit_util::AppLogger::VERBOSE_LEVEL_5,
                            );
                        }
                        Err(error) => {
                            operit_util::AppLogger::AppLogger::w(
                                "SpacePersistenceSyncService",
                                &format!(
                                    "sync_cycle.failed local={} revision={} elapsedMs={} error={}",
                                    localNodeId,
                                    synchronizedRevision,
                                    currentTimeMillis() - syncStartedAt,
                                    error
                                ),
                            );
                        }
                    }
                    service
                        .state
                        .synchronizationScheduled
                        .store(false, Ordering::Release);
                    if service.state.active.load().is_some()
                        && (!service.state.synchronizationReasons.load().is_empty()
                            || syncMutationRevision() != synchronizedRevision)
                    {
                        if let Err(error) = service.scheduleSynchronization("changes_during_pass") {
                            operit_util::AppLogger::AppLogger::e(
                                "SpacePersistenceSyncService",
                                &format!("Space persistence sync rescheduling failed: {error}"),
                            );
                        }
                    }
                })
            }),
        );
        if let Err(error) = scheduleResult {
            self.state
                .synchronizationScheduled
                .store(false, Ordering::Release);
            self.state.active.compare_and_swap(&Some(run), None);
            return Err(error.to_string());
        }
        Ok(())
    }

    /// Call the same application method on the selected side of the exchange.
    async fn callSide<T: DeserializeOwned>(&self, target: &str, local: bool, method: PeerSyncMethod, args: Value) -> Result<T, String> {
        if local { self.callLocal(&method.name(), args).await }
        else { callRemote(&self.state.nodeRouter, target, method, args).await }
    }

    /// Invokes one local application method through the active in-process Core.
    async fn callLocal<T>(&self, methodName: &str, args: impl Serialize) -> Result<T, String>
    where
        T: DeserializeOwned,
    {
        let request = serviceCallRequest(&self.state.nodeRouter, "application", methodName, args)?;
        let startedAt = currentTimeMillis();
        let response = self.state.localRuntime.callApplication(request).await;
        recordSlowSyncCall("local", methodName, startedAt);
        decodeCoreResponse(response.result.map_err(|error| format!("local {methodName}: {error}"))?)
    }
}

/// Serializes directly into Link values without a second owned JSON operation page.
#[derive(Serialize)]
struct SyncOperationBatch<'a, T = Value> {
    operations: &'a [T],
}


/// Request progress on the first page and retain the peer message bases.
fn exportClock(clock: &Value, progress: bool) -> Value {
    let mut query = json!({"ranges": clock["ranges"], "includeProgress": progress});
    if let Some(bases) = clock.get("chatMessageBases") { query["chatMessageBases"] = bases.clone(); }
    query
}

/// After both sides confirm a complete page, each owns its originals and the received ones.
/// Never persist this export cursor or advertise a stale message base.
fn pageCursor(clock: &Value, operations: &[SyncOperation]) -> Result<Value, String> {
    let mut receipt: SyncReceipt = SyncReceipt::deserialize(clock).map_err(|e| e.to_string())?;
    for op in operations { receipt.observe(&op.originDeviceId, op.sequence); }
    serde_json::to_value(receipt).map_err(|e| e.to_string())
}

/// Validates receipt intervals after the unified peer protocol has been admitted.
#[allow(non_snake_case)]
fn validateSyncReceipt(clock: &Value, side: &str) -> Result<(), String> {
    let receipt = SyncReceipt::deserialize(clock)
            .map_err(|error| format!("{side} synchronization receipt: {error}"))?;
    receipt
        .validate()
        .map_err(|error| format!("{side} synchronization receipt: {error}"))
}

/// Refuses a scheduling acknowledgement that is not tied to the verified exchange.
fn clockStateSummary(clock: &Value) -> Result<String, String> {
    clock.get("stateSummary").and_then(Value::as_str).filter(|summary| !summary.is_empty())
        .map(str::to_owned).ok_or_else(|| "Synchronization state summary missing".into())
}

/// Invokes one application method through the Router.
async fn callRemote<T>(
    nodeRouter: &CoreNodeRouter,
    targetNodeId: &str,
    method: PeerSyncMethod,
    args: impl Serialize,
) -> Result<T, String>
where
    T: DeserializeOwned,
{
    let request = method.request(
        operit_link::nextCoreRouteRequestId("space-persistence"),
        toCoreValue(args).map_err(|error| error.to_string())?,
    );
    let methodName = request.methodName.clone();
    let startedAt = currentTimeMillis();
    let response = nodeRouter.callNode(targetNodeId.to_string(), request).await;
    recordSlowSyncCall(targetNodeId, &methodName, startedAt);
    decodeCoreResponse(response.result.map_err(syncLinkError)?)
}

/// Negotiates bounded transport with direct authenticated peers; relayed Core routes use their existing contract.
async fn projectionProtocol(
    router: &CoreNodeRouter, peer: &str,
) -> Result<Option<crate::NodeSpaceService::space_projection::ProjectionProtocol>, String> {
    let peers = router.nodeServices()?.peers();
    // Endpoint negotiation belongs to a direct authenticated neighbor. Ordinary
    // Core control/business synchronization must still work across relay hops.
    if !peers.activePeerNodeIds().map_err(|error| error.to_string())?.contains(peer)
        || !peers.hasAuthenticatedSpacePeer(peer).map_err(|error| error.to_string())? {
        return Ok(None);
    }
    let request = serviceCallRequest(router, crate::NodeSpaceService::NODE_SPACE_TARGET,
        "projectionProtocol", json!({"version": crate::NodeSpaceService::space_projection::VERSION}))?;
    let response = router.callNode(peer.to_owned(), request).await;
    let mut protocol = crate::NodeSpaceService::space_projection::decodeProtocolResponse(peer, response.result).map_err(syncLinkError)?;
    protocol.maxMessageBytes = protocol.maxMessageBytes.min(peers.maxMessageBytes());
    Ok(Some(protocol))
}

/// Invokes one generated service method through the Router.
#[allow(non_snake_case)]
async fn callRemoteService<T>(
    nodeRouter: &CoreNodeRouter,
    targetNodeId: &str,
    targetPath: &str,
    methodName: &str,
    args: Value,
) -> Result<T, String>
where
    T: DeserializeOwned,
{
    let request = serviceCallRequest(nodeRouter, targetPath, methodName, args)?;
    let startedAt = currentTimeMillis();
    let response = nodeRouter.callNode(targetNodeId.to_string(), request).await;
    recordSlowSyncCall(targetNodeId, methodName, startedAt);
    decodeCoreResponse(response.result.map_err(syncLinkError)?)
}

/// Reads exact unapplied identities from the existing receipt and application reports.
fn pendingOperationIds(report: &Value) -> BTreeSet<String> {
    report.get("pendingOperationIds").and_then(Value::as_array).into_iter().flatten()
        .filter_map(Value::as_str).map(str::to_owned).collect()
}

/// Reports slow synchronization steps without logging business payloads or adding another dispatch path.
fn recordSlowSyncCall(target: &str, method: &str, startedAt: i64) {
    let elapsedMs = currentTimeMillis() - startedAt;
    if elapsedMs >= 250 {
        operit_util::AppLogger::AppLogger::trace("CoreSyncTrace", &format!(
            "sync_call.slow target={target} method={method} elapsedMs={elapsedMs}"
        ));
    }
}

/// Builds one Link request for a generated service operation.
#[allow(non_snake_case)]
fn serviceCallRequest(
    nodeRouter: &CoreNodeRouter,
    targetPath: &str,
    methodName: &str,
    args: impl Serialize,
) -> Result<CoreCallRequest, String> {
    let target = if targetPath == crate::RuntimeRemoteLinkService::NODE_SPACE_TARGET
        || targetPath == crate::NodeSpaceService::NODE_SPACE_CONTROL_TARGET {
        targetPath
    } else {
        nodeRouter.targetForSchema(targetPath)
            .ok_or_else(|| format!("unknown Core schema key: {targetPath}"))?
    };
    Ok(CoreCallRequest::new(
        operit_link::nextCoreRouteRequestId(&format!("space-persistence-{methodName}")),
        target,
        methodName,
        toCoreValue(args).map_err(|error| error.to_string())?,
    ))
}

/// Decodes one successful Link response into its declared transport type.
#[allow(non_snake_case)]
fn decodeCoreResponse<T>(value: CoreValue) -> Result<T, String>
where
    T: DeserializeOwned,
{
    fromCoreValue(value).map_err(|error| error.to_string())
}

/// Decide whether to read another page, verify the exchange or yield.
enum PageStep {
    Continue,
    Verify,
    Pending,
}

/// Decode originals directly; only small reporting fields use the generic JSON map.
#[derive(Deserialize)]
struct SyncOperationPage {
    operations: Vec<SyncOperation>,
    #[serde(flatten)]
    report: Value,
}

/// All peers on this receiver share one claim per content hash.
#[derive(Default)]
struct BlobDownloads {
    active: InFlight,
}

struct BlobRequest<'a, 'b> {
    manifest: Vec<BlobTransfer>,
    bytes: i64,
    _slot: SemaphorePermit<'b>,
    _owners: Vec<Claim<'b>>,
    shared: Vec<(&'a RuntimeFileSyncReference, tokio::sync::watch::Receiver<()>)>,
}

impl BlobDownloads {
    /// A queued batch cannot reserve hashes before it has room to start a transfer.
    async fn plan<'a, 'b>(&'b self, files: &RuntimeFileSyncStore, slots: &'b Semaphore,
        batch: &[&'a RuntimeFileSyncReference]) -> Result<BlobRequest<'a, 'b>, String> {
        let slot = slots.acquire().await.map_err(|e| e.to_string())?;
        let mut unique = BTreeMap::new();
        for &reference in batch {
            if unique.insert(&reference.contentHash, reference).is_some_and(|other| other.size != reference.size) {
                return Err("Conflicting synchronization blob sizes".into());
            }
        }
        let mut selected = Vec::new();
        let mut owners = Vec::new();
        let mut shared = Vec::new();
        for reference in unique.into_values() {
            match self.active.claim(&reference.contentHash) {
                Ok(owner) => {
                    owners.push(owner);
                    selected.push(reference.clone());
                }
                Err(signal) => shared.push((reference, signal)),
            }
        }
        let mut manifest = Vec::new();
        let mut bytes = 0i64;
        if !selected.is_empty() {
            let presence = files.blobPresence(&selected).await?;
            for (reference, present) in selected.into_iter().zip(presence) {
                if present? { continue; }
                let offset = files.blobResumeOffset(&reference)?;
                bytes = bytes.checked_add(reference.size - offset).ok_or("Synchronization blob batch size overflow")?;
                manifest.push(BlobTransfer { reference, offset });
            }
        }
        Ok(BlobRequest { manifest, bytes, _slot: slot, _owners: owners, shared })
    }
}

impl<'a> BlobRequest<'a, '_> {
    /// Release our slot and hashes before awaiting any other owner, including on mixed batches.
    async fn remaining(mut self) -> Vec<&'a RuntimeFileSyncReference> {
        let shared = std::mem::take(&mut self.shared);
        drop(self);
        let (pending, signals): (Vec<_>, Vec<_>) = shared.into_iter().unzip();
        let mut events = signals.into_iter().map(|mut signal| async move { signal.changed().await })
            .collect::<stream::FuturesUnordered<_>>();
        let _ = events.next().await;
        pending
    }
}

/// Start long resumable streams first. Keep small files off their critical path and
/// distribute them across the same bounded set of concurrent Link streams.
fn blobBatches<'a, 'b>(files: &'a mut [&'b RuntimeFileSyncReference])
    -> impl Iterator<Item = &'a [&'b RuntimeFileSyncReference]> {
    files.sort_by_key(|file| std::cmp::Reverse(file.size));
    let split = files.partition_point(|file| file.size > SYNC_BLOB_CHUNK_BYTES as i64);
    let (large, small) = files.split_at(split);
    let width = small.len().div_ceil(SYNC_BLOB_TRANSFER_CONCURRENCY).clamp(1, 32);
    large.chunks(1).chain(small.chunks(width))
}

/// An exporter already durably owns its page; only the opposite side receives it.
fn exportedOperationIds(page: &[SyncOperation]) -> BTreeSet<String> {
    page.iter().map(|op| op.opId.clone()).collect()
}

fn exportedOperations<'a>(operations: &'a [SyncOperation], exported: &BTreeSet<String>) -> Vec<&'a SyncOperation> {
    operations.iter().filter(|op| exported.contains(&op.opId)).collect()
}

/// Merge once in the same delivery order used for owner replay.
fn mergeSyncOperations(left: Vec<SyncOperation>, right: Vec<SyncOperation>) -> Result<Vec<SyncOperation>, String> {
    operit_store::SyncOperationStore::orderForDelivery(left.into_iter().chain(right))
}

/// Encoded MessagePack size of every operation, measured once per page.
/// The same sizes drive the chunking decision and the batch trace.
#[allow(non_snake_case)]
fn syncOperationWireSizes(operations: &[SyncOperation]) -> Result<Vec<usize>, String> {
    operations
        .iter()
        .map(|operation| {
            operit_link::encodedLinkSize(operation)
                .map_err(|error| error.to_string())
        })
        .collect()
}

/// Largest single encoded operation the Link can carry with its request envelope.
fn syncOperationCeiling(maxMessageBytes: usize) -> usize {
    maxMessageBytes.saturating_sub(SYNC_PAGE_ENVELOPE_BYTES)
}

/// Wire budget for one synchronization page message under a connection ceiling.
/// Operation sizes already include the MessagePack field names and values.
/// Reserve the envelope and container headroom once for the complete batch.
fn syncPageBudget(maxMessageBytes: usize) -> usize {
    maxMessageBytes.saturating_sub(SYNC_PAGE_HEADROOM_BYTES)
}



/// Splits one ordered, deduplicated page into contiguous slices that each fit
/// the Link ceiling. Operations stay whole, so a transaction is never divided.
/// A single operation wider than the page budget still travels alone; one wider
/// than the ceiling itself is reported here instead of failing at the socket.
#[allow(non_snake_case)]
fn syncPageChunks<'a>(
    operations: &'a [SyncOperation],
    sizes: &[usize],
    maxMessageBytes: usize,
) -> Result<Vec<&'a [SyncOperation]>, String> {
    if operations.len() != sizes.len() {
        return Err("synchronization page size table is incomplete".into());
    }
    let ceiling = syncOperationCeiling(maxMessageBytes);
    let budget = syncPageBudget(maxMessageBytes);
    let mut chunks = Vec::new();
    let mut start = 0usize;
    let mut bytes = 0usize;
    for (index, size) in sizes.iter().copied().enumerate() {
        if size > ceiling {
            let opId = &operations[index].opId;
            let domain = &operations[index].domain;
            return Err(format!(
                "SYNC_OPERATION_TOO_LARGE opId={opId} domain={domain} bytes={size} limit={ceiling}"
            ));
        }
        if index > start && bytes.saturating_add(size) > budget {
            chunks.push(&operations[start..index]);
            start = index;
            bytes = 0;
        }
        bytes = bytes.saturating_add(size);
    }
    if start < operations.len() {
        chunks.push(&operations[start..]);
    }
    Ok(chunks)
}

/// Records one page's operation ids and reports whether it added a new identity.
///
/// Malformed operation envelopes are rejected while decoding the page.
#[allow(non_snake_case)]
fn pageAddsNewOperations(
    seenOperationIds: &mut BTreeSet<String>,
    operations: &[SyncOperation],
) -> bool {
    let pageOperationIds = operations
        .iter()
        .map(|operation| operation.opId.clone())
        .collect::<BTreeSet<_>>();
    if pageOperationIds.len() == operations.len()
        && pageOperationIds
            .iter()
            .all(|opId| seenOperationIds.contains(opId))
    {
        return false;
    }
    seenOperationIds.extend(pageOperationIds);
    true
}

#[cfg(test)]
mod page_budget_tests {
    use super::*;

    /// Overlapping peers share one download; cancellation releases the hash for a resumed request.
    #[tokio::test]
    async fn blob_requests_share_downloads_across_peers() {
        use operit_host_api::RuntimeStorageHost;
        use operit_host_native_storage::NativeRuntimeStorageHost;
        use sha2::{Digest, Sha256};
        let root = std::env::temp_dir().join(format!("sync-reserve-{}", uuid::Uuid::new_v4()));
        let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
        let files = RuntimeFileSyncStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
        let other = RuntimeFileSyncStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
        let data = vec![7; SYNC_BLOB_CHUNK_BYTES + 3];
        let shared = RuntimeFileSyncReference { contentHash: format!("{:x}", Sha256::digest(&data)), size: data.len() as i64 };
        let unique = RuntimeFileSyncReference { contentHash: "a".repeat(64), size: 4 };
        let downloads = BlobDownloads::default();
        let slots = Semaphore::new(1);
        let other_slots = Semaphore::new(1);
        let first = downloads.plan(&files, &slots, &[&shared]).await.unwrap();
        assert_eq!(first.bytes, shared.size);
        let second = downloads.plan(&other, &other_slots, &[&unique, &shared, &shared]).await.unwrap();
        assert_eq!(second.bytes, unique.size);
        assert_eq!(second.manifest.len(), 1);
        assert_eq!(second.manifest[0].reference.contentHash, unique.contentHash);
        let mut waiting = Box::pin(second.remaining());
        assert!(futures_util::poll!(&mut waiting).is_pending());
        assert_eq!(slots.available_permits(), 0);
        assert_eq!(other_slots.available_permits(), 1);
        assert!(!downloads.active.contains(&unique.contentHash));
        let prefix = format!("{}/first.part", files.partialBlobDirectory(&shared).unwrap());
        host.writeBytes(&prefix, &data[..SYNC_BLOB_CHUNK_BYTES]).unwrap();
        drop(first);
        let resumed = downloads.plan(&other, &other_slots, &waiting.await).await.unwrap();
        assert_eq!(resumed.bytes, 3);
        assert_eq!(resumed.manifest.len(), 1);
        let args = toCoreValue(json!({"references": resumed.manifest})).unwrap();
        let wire = PeerSyncMethod::SyncSendBlobs.request("test".into(), args.clone());
        assert_eq!(PeerSyncMethod::fromRequest(&wire).unwrap(), PeerSyncMethod::SyncSendBlobs);
        let invalid = PeerSyncMethod::SyncOfferBlobs.request("offer".into(), args);
        assert!(PeerSyncMethod::fromRequest(&invalid).is_err());
        let duplicate = downloads.plan(&files, &slots, &[&shared]).await.unwrap();
        assert!(duplicate.manifest.is_empty());
        let mut pending = Box::pin(duplicate.remaining());
        assert!(futures_util::poll!(&mut pending).is_pending());
        other.writeBlob(&shared, data.clone()).await.unwrap();
        assert!(resumed.remaining().await.is_empty());
        assert!(downloads.plan(&files, &slots, &pending.await).await.unwrap().manifest.is_empty());
        drop((files, other, host));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn borrowed_application_batch_preserves_wire_arguments() {
        let operations = vec![json!({"opId":"peer:1","payload":{"unicode":"配置","bytes":[0,255],"null":null}})];
        assert_eq!(toCoreValue(SyncOperationBatch { operations: &operations }).unwrap(),
            toCoreValue(json!({"operations":operations})).unwrap());
        assert_eq!(toCoreValue(SyncOperationBatch::<Value> { operations: &[] }).unwrap(),
            toCoreValue(json!({"operations":[]})).unwrap());
    }

    #[test]
    fn typed_export_page_preserves_originals_and_reporting_fields() {
        let operations = vec![operation("device:1", 4096)];
        let report = json!({"operations":operations, "remaining":3, "pending":1,
            "pendingOperationIds":["retry:1"], "owners":{"device:1":"runtime/data/test.json"},
            "errors":["retry file"], "pendingBlobs":[{"contentHash":"abc","size":4096}]});
        let page: SyncOperationPage = fromCoreValue(toCoreValue(&report).unwrap()).unwrap();
        assert_eq!(page.operations, operations);
        let mut expected = report;
        expected.as_object_mut().unwrap().remove("operations");
        assert_eq!(page.report, expected);
    }

    #[test]
    fn directional_pages_keep_order_overlap_and_empty_replay() {
        let operations = vec![operation("left:1", 0), operation("both:1", 0), operation("right:1", 0)];
        let left = exportedOperationIds(&[operations[0].clone(), operations[1].clone()]);
        let right = exportedOperationIds(&[operations[2].clone(), operations[1].clone()]);
        let to_remote = exportedOperations(&operations, &left);
        let to_local = exportedOperations(&operations, &right);
        assert_eq!(to_remote.iter().map(|op|op.opId.as_str()).collect::<Vec<_>>(), vec!["left:1","both:1"]);
        assert_eq!(to_local.iter().map(|op|op.opId.as_str()).collect::<Vec<_>>(), vec!["both:1","right:1"]);
        assert!(exportedOperations(&operations, &BTreeSet::new()).is_empty());
        assert_eq!(toCoreValue(SyncOperationBatch { operations: &to_remote }).unwrap(),
            toCoreValue(json!({"operations":[operations[0], operations[1]]})).unwrap());
    }

    /// Identical messages cannot turn application corruption into a connection retry.
    #[tokio::test]
    async fn retry_classification_uses_transport_codes() {
        for (code, expected) in [("PEER_SEND_FAILED",true), ("PEER_RESPONSE_CLOSED",true), ("PEER_CONNECTION_CLOSED",true),
            ("PEER_SYNC_NETWORK_FAILED",true), ("PEER_SECURITY",true), ("INTERNAL_ERROR",false), ("PEER_SYNC_CORRECTION_FAILED",false)] {
            let (_, network, _) = classifySync(async {
                Err::<(),_>(syncLinkError(operit_link::CoreLinkError::new(code,"database is corrupt")))
            }).await;
            assert_eq!(network,expected,"{code}");
        }
    }

    #[tokio::test]
    async fn string_sync_boundaries_retain_protocol_details_in_the_progress_snapshot() {
        let (result, network, failure) = classifySync(async {
            let error = crate::PeerProtocol::PeerProtocol { version: crate::PeerProtocol::VERSION + 1 }
                .requireCompatible().unwrap_err();
            Err::<(), _>(syncLinkError(error))
        }).await;
        assert!(!network);
        let details: serde_json::Value = operit_link::fromCoreValue(failure.unwrap().details.unwrap()).unwrap();
        let progress = SyncProgressTracker::default();
        progress.begin("peer", "space");
        progress.reveal("peer");
        progress.finish("peer", false, None, Some(result.unwrap_err()), Some(details));
        let snapshot = progress.flow().value().remove(0);
        let wire = serde_json::to_value(snapshot).unwrap();
        assert_eq!(wire["error"], crate::PeerProtocol::PeerProtocol::MISMATCH);
        assert_eq!(wire["errorDetails"]["localProtocol"], crate::PeerProtocol::VERSION);
        assert_eq!(wire["errorDetails"]["remoteProtocol"], crate::PeerProtocol::VERSION + 1);
        progress.begin("peer", "space");
        assert!(progress.flow().value()[0].errorDetails.is_none());
    }

    #[tokio::test]
    async fn recovered_link_errors_do_not_attach_details_to_an_unrelated_failure() {
        let (_, _, failure) = classifySync(async {
            let _recovered = syncLinkError(crate::PeerProtocol::PeerProtocol {
                version: crate::PeerProtocol::VERSION + 1,
            }.requireCompatible().unwrap_err());
            Err::<(), _>("local storage failure".to_owned())
        }).await;
        assert!(failure.is_none());
    }

    /// Keeps core clocks usable while a plugin clock is explicitly unavailable.
    #[test]
    fn plugin_clock_failures_are_isolated_from_core_domains() {
        let clock = json!({
            "ranges": {"core": [[1,7]]},
            "errors": ["invalid plugin catalog"],
        });
        assert!(validateSyncReceipt(&clock, "local").is_ok());
        let durable: operit_store::SyncOperationStore::SyncReceipt = serde_json::from_value(clock).unwrap();
        assert_eq!(durable.ranges["core"], vec![[1,7]]);
    }

    /// Clears a plugin clock error only when the actual clock can be read again.
    #[test]
    fn recovered_plugin_clock_can_synchronize_again() {
        let clock = json!({"ranges": {"plugin": [[1,2]]}, "errors": []});
        assert!(validateSyncReceipt(&clock, "local").is_ok());
    }



    /// Constructs one transport-sized plugin operation for page budget tests.
    fn operation(opId: &str, payloadBytes: usize) -> SyncOperation {
        serde_json::from_value(json!({
            "opId": opId, "originDeviceId":"device", "sequence":1,
            "domain": "plugin_storage", "entityType":"test", "entityId":"entity",
            "operation":"set", "semantics":"transaction", "createdAt":1, "schemaVersion":1,
            "payload": "x".repeat(payloadBytes),
        })).unwrap()
    }

    /// Extracts operation identities from one planned message chunk.
    fn ids(chunk: &[SyncOperation]) -> Vec<String> {
        chunk
            .iter()
            .map(|value| value.opId.clone())
            .collect()
    }

    fn mergeValues(left: Value, right: Value) -> Result<Vec<SyncOperation>, String> {
        super::mergeSyncOperations(serde_json::from_value(left).map_err(|e| e.to_string())?,
            serde_json::from_value(right).map_err(|e| e.to_string())?)
    }

    /// Transport rejects a changed original regardless of arrival direction.
    #[test]
    fn merge_pages_rejects_changed_immutable_chat_original_in_both_orders() {
        let old = json!({
            "opId":"device:1", "originDeviceId":"device", "sequence":1,
            "domain":"chat", "entityType":"message", "entityId":"chat:1",
            "operation":"upsert", "semantics":"entity_state",
            "payload":{"text":"old"}, "createdAt":1, "schemaVersion":7,
        });
        let mut new = old.clone();
        new["schemaVersion"] = json!(8);
        new["payload"] = json!({"text":"new"});
        for (left, right) in [(old.clone(), new.clone()), (new.clone(), old.clone())] {
            assert!(mergeValues(json!([left]), json!([right])).is_err());
        }
        let mut control = old.clone(); control["domain"] = json!("network_control");
        let mut conflict = control.clone(); conflict["payload"] = json!({"permission":"admin"});
        assert!(mergeValues(json!([control]), json!([conflict])).is_err());
    }

    #[test]
    fn page_chunks_stay_within_the_budget_and_keep_order() {
        let operations = (0..5)
            .map(|index| operation(&format!("op-{index}"), 50_000))
            .collect::<Vec<_>>();
        let sizes = syncOperationWireSizes(&operations).unwrap();
        let ceiling = 256 * 1024;
        let chunks = syncPageChunks(&operations, &sizes, ceiling).unwrap();
        assert!(chunks.len() > 1);
        let ordered = chunks
            .iter()
            .flat_map(|chunk| ids(chunk))
            .collect::<Vec<_>>();
        assert_eq!(
            ordered,
            vec!["op-0", "op-1", "op-2", "op-3", "op-4"]
        );
        for chunk in &chunks {
            let bytes: usize = syncOperationWireSizes(chunk).unwrap().iter().sum();
            // A chunk either holds several operations inside the page budget,
            // or exactly one operation wider than the budget itself.
            assert!(bytes <= syncPageBudget(ceiling) || chunk.len() == 1);
        }
    }

    #[test]
    fn single_operation_wider_than_the_budget_travels_alone() {
        let operations = vec![
            operation("small", 10_000),
            operation("wide", 200_000),
            operation("tail", 10_000),
        ];
        let sizes = syncOperationWireSizes(&operations).unwrap();
        let chunks = syncPageChunks(&operations, &sizes, 256 * 1024).unwrap();
        assert_eq!(
            chunks
                .iter()
                .map(|chunk| ids(chunk))
                .collect::<Vec<_>>(),
            vec![
                vec!["small".to_string()],
                vec!["wide".to_string()],
                vec!["tail".to_string()],
            ]
        );
    }

    #[test]
    fn operation_above_the_ceiling_is_reported_not_sent() {
        let operations = vec![operation("huge", 5_000)];
        let sizes = syncOperationWireSizes(&operations).unwrap();
        let error = syncPageChunks(&operations, &sizes, 8 * 1024).unwrap_err();
        assert!(error.starts_with("SYNC_OPERATION_TOO_LARGE"), "{error}");
        assert!(error.contains("opId=huge"), "{error}");
        assert!(error.contains("domain=plugin_storage"), "{error}");
    }



    #[test]
    fn an_empty_page_has_no_chunks() {
        assert!(syncPageChunks(&[], &[], 4 * 1024 * 1024).unwrap().is_empty());
        assert!(syncOperationWireSizes(&[]).unwrap().is_empty());
    }

    #[test]
    fn page_union_uses_the_common_business_order_and_rejects_invalid_originals() {
        let mut first = operation("device:1", 4096);
        first.createdAt = 20;
        let mut second = first.clone();
        second.opId = "device:2".into(); second.sequence = 2; second.createdAt = 10;
        assert_eq!(mergeValues(json!([second.clone(), first.clone()]), json!([first.clone()])).unwrap(), vec![first,second]);
        assert!(mergeValues(json!([{"opId":"device:7"}]), json!([])).is_err());
    }

    #[test]
    fn repeated_page_without_new_ids_ends_the_pass() {
        let mut seen = BTreeSet::new();
        let page = vec![operation("op-a", 1), operation("op-b", 1)];
        assert!(pageAddsNewOperations(&mut seen, &page));
        assert!(!pageAddsNewOperations(&mut seen, &page));
        let progressed = vec![operation("op-b", 1), operation("op-c", 1)];
        assert!(pageAddsNewOperations(&mut seen, &progressed));
        assert!(!pageAddsNewOperations(&mut seen, &progressed));
        // A page without complete identities must never stop a pass.
        assert!(fromCoreValue::<SyncOperationPage>(toCoreValue(json!({"operations":[{"domain":"chat"}]})).unwrap()).is_err());
    }
    #[test]
    fn blob_chunks_use_existing_binary_wire_and_decode_as_legacy_byte_vectors() {
        let chunk = (0..65536).map(|index| (index % 256) as u8).collect::<Vec<_>>();
        let encoded = operit_link::encodeLink(operit_link::CoreValue::Bytes(chunk.clone().into())).unwrap();
        assert!(encoded.len() < chunk.len()+16);
        let wire: operit_link::CoreValue = operit_link::decodeLink(&encoded).unwrap();
        assert_eq!(operit_link::fromCoreValue::<Vec<u8>>(wire).unwrap(), chunk);
        let legacy = operit_link::toCoreValue(&chunk).unwrap();
        assert_eq!(operit_link::fromCoreValue::<Vec<u8>>(legacy).unwrap(), chunk);
    }

}
