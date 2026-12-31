use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use futures_util::{stream, StreamExt};
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_link::protocol::LinkDeviceInfo;
use operit_link::{fromCoreValue, toCoreValue, CoreCallRequest, CoreLinkError, CoreValue, CORE_INTERNAL_TARGET};
use operit_store::CoreNodeBindingStore::CoreNodeBindingStore;
use operit_store::CoreSpaceStore::{CoreSpace, CoreSpaceDeviceConnection, CoreSpaceDeviceProfile, CoreSpaceRoutePlan, CoreSpaceStore};
use operit_store::NetworkControlStore::{
    NetworkControlAuditRecord, NetworkControlIdentityAssignment, NetworkControlRole,
    NetworkControlState, NetworkControlStore,
};
use operit_store::PreferencesDataStore::StateFlow;
use operit_store::SyncOperationStore::subscribeSyncMutations;
use operit_tools::runtime_support::CoreRouteResumeContext;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use tokio::sync::oneshot;

use crate::{
    CoreNodeRouter::{BindingRouteStatus, CoreNodeLocalRuntime, CoreNodeRouter},
    GeneratedRouteLifecycle,
    NodeServices::NodeServices,
    PeerSync::PeerSyncMethod,
    PeerProtocol::PeerProtocol,
    SpacePersistenceSyncService::SpacePersistenceSyncService,
    SpaceSyncProgress::SpaceSyncObservation,
};

// The same admission state machine is used by full Core and lightweight Edge.
pub use crate::NodeSpaceService::{SpaceJoinRequest, SpaceJoinStatus};
pub(crate) use crate::NodeSpaceService::PeerSpaceSnapshot;
pub(crate) use crate::NodeSpaceService::{
    NODE_SPACE_TARGET, NODE_SPACE_APPROVAL_TARGET, NODE_SPACE_CONTROL_TARGET,
};
use crate::NodeSpaceService::space_join;

/// A local workspace operation, independent of the peer currently selected in the menu.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceSyncActivity {
    pub path: String,
    pub applying: bool,
}

/// One delivery attempt per removal notice; the removal never blocks on it.
const REMOVAL_NOTICE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);
/// Total budget for the whole notice phase; partial delivery stays best-effort.
const REMOVAL_NOTICES_BUDGET: std::time::Duration = std::time::Duration::from_secs(8);
/// Bounds the sync exchange and subscription before committing ownership.
const CORE_ROUTE_SYNC_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// 已配对设备的展示投影；不暴露底层会话、端点或传输选择。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimePairedDevice {
    pub deviceId: String,
    pub deviceInfo: LinkDeviceInfo,
    pub inbound: bool,
    pub outbound: bool,
}

/// Reports whether one persisted pairing is usable by the current Space.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuntimePairedDeviceStatus {
    Online,
    Offline,
    Invalid,
    RemovedFromSpace,
}

/// Describes one device in the UI-facing device-space topology projection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeDeviceSpaceDevice {
    pub deviceId: String,
    pub userName: String,
    pub deviceName: String,
    pub platform: String,
    pub model: String,
    pub coreVersion: Option<String>,
    #[serde(default)]
    pub protocolVersion: Option<u32>,
    pub online: bool,
    /// Peer Links one routed request traverses; reported only for multi-hop members.
    #[serde(default)]
    pub relayHops: Option<u32>,
    /// Hop node ids from the first hop through the member; reported only for multi-hop members.
    #[serde(default)]
    pub relayPath: Option<Vec<String>>,
    pub currentIdentity: Option<RuntimeDeviceSpaceIdentity>,
}

/// Describes the identity and effective capabilities currently assigned to one device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeDeviceSpaceIdentity {
    pub displayName: String,
    pub capabilities: Vec<String>,
}

/// Describes the current health state of one direct device-space connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum RuntimeDeviceSpaceConnectionStatus {
    Online,
    Connecting,
    Offline,
    VersionMismatch,
    /// Announced by its owning device; the local device cannot observe the link directly.
    Announced,
    Unknown,
}

/// Describes one undirected connection in the UI-facing device-space topology projection.
/// Endpoints are ordered by device ID so both owners' announcements form one connection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeDeviceSpaceConnection {
    pub firstDeviceId: String,
    pub secondDeviceId: String,
    pub status: RuntimeDeviceSpaceConnectionStatus,
    /// Stable reason identifier; clients supply localized presentation.
    pub reason: String,
    pub paired: bool,
    pub automatic: bool,
    pub roundTripMs: Option<u64>,
    /// Negotiation details take precedence over potentially stale device profiles.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasonDetails: Option<serde_json::Value>,
}

/// Describes the current device and all visible device-space connections.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeDeviceSpaceTopology {
    pub currentDeviceId: String,
    pub devices: Vec<RuntimeDeviceSpaceDevice>,
    pub connections: Vec<RuntimeDeviceSpaceConnection>,
}

/// Keeps the overview membership and topology in one observable UI snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeDeviceSpaceSnapshot {
    pub space: CoreSpace,
    pub topology: RuntimeDeviceSpaceTopology,
}

/// 类型化 Proxy 的本机管理适配入口，以及 Space/network-control 业务服务。
/// 配对、发现和监听只委托同一个 RuntimePeerService；不在这里实现第二套流程。
/// It does not own sockets, pairing sessions, discovery clients, or transport managers.
#[derive(Clone)]
pub struct RuntimeRemoteLinkService {
    localRuntime: Arc<CoreNodeLocalRuntime>,
    nodeRouter: CoreNodeRouter,
    spaceStore: CoreSpaceStore,
    networkControlStore: NetworkControlStore,
    persistenceSync: SpacePersistenceSyncService,
}

impl RuntimeRemoteLinkService {
    /// Creates the Space business facade. Connectivity is injected separately.
    pub async fn new(localRuntime: CoreNodeLocalRuntime) -> Result<Self, String> {
        let nodeRouter = CoreNodeRouter::new(localRuntime.clone()).await?;
        Ok(Self::newWithRouter(localRuntime, nodeRouter))
    }

    /// Creates the facade using the router owned by the application tree.
    #[allow(non_snake_case)]
    pub fn newWithRouter(localRuntime: CoreNodeLocalRuntime, nodeRouter: CoreNodeRouter) -> Self {
        let localRuntime = Arc::new(localRuntime);
        let spaceStore = CoreSpaceStore::new(localRuntime.runtimeStorageHost());
        let networkControlStore = NetworkControlStore::withLocalNodeId(localRuntime.runtimeStorageHost(), nodeRouter.localNodeId());
        let persistenceSync = SpacePersistenceSyncService::new(
            localRuntime.clone(),
            nodeRouter.clone(),
            spaceStore.clone(),
        );
        Self {
            localRuntime,
            nodeRouter,
            spaceStore,
            networkControlStore,
            persistenceSync,
        }
    }

    fn nodeServices(&self) -> Result<&NodeServices, String> {
        self.nodeRouter.nodeServices()
    }

    /// Exposes the Core's unpaired discovery candidates uniformly through generated application proxies.
    pub async fn discoverPeers(&self, timeoutMs: u64) -> Result<Vec<crate::NodeServices::DiscoveredPeer>, String> {
        self.nodeServices()?.peers().discoverPeers(timeoutMs).await.map_err(|error| error.to_string())
    }
    /// Exports a short-lived pairing invitation for the current Space and live listeners.
    pub async fn peerConnectionCode(&self) -> Result<String, CoreLinkError> {
        let peers = self.nodeServices().map_err(CoreLinkError::internal)?.peers();
        let addresses = peers.pairingAddresses().await?;
        let info = crate::NodeServices::PeerConnectionInfo {
            version: if peers.relayServer()?.is_empty() {
                crate::PeerConnectionCode::VERSION
            } else { crate::PeerConnectionCode::RELAY_VERSION },
            nodeId: self.nodeRouter.localNodeId(),
            displayName: self.spaceStore.deviceProfiles().ok()
                .and_then(|profiles| profiles.get(&self.nodeRouter.localNodeId()).cloned())
                .map(|profile| profile.displayName).unwrap_or_default(),
            addresses,
        };
        let (invitationId, secret) = peers.pairingInvitation(&self.spaceStore.initialize().await.map_err(CoreLinkError::internal)?.spaceId).await?;
        crate::PeerConnectionCode::encode(&crate::PeerConnectionCode::ConnectionInvitation { info, invitationId, secret })
    }

    /// Parses untrusted input without opening a connection or changing local state.
    pub fn inspectPeerConnectionCode(&self, code: String) -> Result<crate::NodeServices::PeerConnectionInfo, CoreLinkError> {
        if let Some(result) = crate::HostRuntimePeerService::ice_qr::inspect(&code, &self.nodeRouter.localNodeId()) {
            return result;
        }
        crate::PeerConnectionCode::decode(&code, &self.nodeRouter.localNodeId()).map(|invitation| invitation.info)
    }

    /// Creates a cross-network offer, or answers an accepted offer from another device.
    pub async fn preparePeerIceCode(&self, offer: Option<String>) -> Result<String, CoreLinkError> {
        let space = self.spaceStore.initialize().await.map_err(CoreLinkError::internal)?;
        self.nodeServices().map_err(CoreLinkError::internal)?.peers().prepareIceQr(offer, &space.spaceId).await
    }

    /// Applies a scanned answer or waits for this device's answer to be scanned.
    pub async fn completePeerIceCode(&self, answer: String) -> Result<Option<crate::NodeServices::PairedPeer>, CoreLinkError> {
        self.nodeServices().map_err(CoreLinkError::internal)?.peers().completeIceQr(answer).await
    }

    /// Cancels signaling owned by the closing connection-code dialog.
    pub async fn cancelPeerIceCode(&self, code: String) -> Result<(), CoreLinkError> {
        self.nodeServices().map_err(CoreLinkError::internal)?.peers().cancelIceQr(code).await
    }

    /// Returns the saved relay origin without exporting deployment credentials.
    pub fn relayServer(&self) -> Result<String, String> {
        self.nodeServices()?.peers().relayServer().map_err(|error| error.to_string())
    }

    /// Returns the user-chosen discovery token for editing in the single relay settings form.
    pub fn relayDiscoveryToken(&self) -> Result<String, String> {
        self.nodeServices()?.peers().relayDiscoveryToken().map_err(|error| error.to_string())
    }

    /// Configures server access and a user-selected group; an empty access token keeps the saved credential.
    pub async fn configureRelay(&self, server: String, accessToken: String, discoveryToken: String) -> Result<(), String> {
        self.nodeServices()?.peers().configureRelay(&server, &accessToken, &discoveryToken).await.map_err(|error| error.to_string())
    }

    /// Completes identity-bound QR pairing using the invitation secret without manual code entry.
    pub async fn startPairingFromCode(&self, code: String) -> Result<crate::NodeServices::PairedPeer, CoreLinkError> {
        let invitation = crate::PeerConnectionCode::decode(&code, &self.nodeRouter.localNodeId())?;
        let info = &invitation.info;
        let peers = self.nodeServices().map_err(CoreLinkError::internal)?.peers();
        let mut errors = Vec::new();
        for address in &info.addresses {
            let transport = crate::PeerConnectionCode::endpointTransport(address)?;
            let attempt = peers.startQrPairing(crate::NodeServices::PeerEndpoint {
                nodeId: info.nodeId.clone(), address: address.clone(),
            }, transport, &invitation.invitationId);
            let result = crate::fault_isolation::link("QR pairing address", async {
                crate::host_time::timeout(std::time::Duration::from_secs(if transport == operit_peer_link::PeerTransport::Relay { 30 } else { 4 }), attempt).await
                    .map_err(|_| operit_link::CoreLinkError::new("PAIRING_TIMEOUT", "Connection timed out"))?
            }).await;
            match result {
                Ok(pairing) => {
                    let result = peers.finishPairing(&pairing.pairingId, &invitation.secret).await;
                    if result.is_err() { peers.cancelPairing(&pairing.pairingId).await?; }
                    return result;
                },
                Err(error) => {
                    operit_util::AppLogger::AppLogger::w("RuntimePeerService", &format!("pairing.address_failed address={address} error={error}"));
                    errors.push((address.clone(), error));
                },
            }
        }
        if let Some((_, error)) = errors.iter().find(|(_, error)| PeerProtocol::rejectsConnection(error)) { return Err(error.clone()); }
        let code = qrPairingFailureCode(errors.iter().map(|(_, error)| error.code.as_str()));
        let message = errors.iter().map(|(address, error)| format!("{address}: {error}")).collect::<Vec<_>>().join("\n");
        Err(CoreLinkError::withDetails(code, format!("No address in the connection code could be paired:\n{message}"),
            toCoreValue(errors).map_err(|error| CoreLinkError::internal(error.to_string()))?))
    }

    /// Updates the local outbound pairing endpoint and probes the device through its sole channel.
    #[allow(non_snake_case)]
    pub async fn updatePairedDeviceEndpoint(
        &self,
        deviceId: String,
        endpoint: String,
        transport: Option<operit_peer_link::PeerTransport>,
    ) -> Result<(), operit_link::CoreLinkError> {
        self.nodeServices().map_err(operit_link::CoreLinkError::internal)?.peers().updatePeerEndpoint(&deviceId, &endpoint, transport)
            .await
    }
    /// Creates pending pairing for subsequent code confirmation.
    pub async fn startPairing(&self, nodeId: String, address: String,
        transport: Option<operit_peer_link::PeerTransport>,
    ) -> Result<crate::NodeServices::PendingPairing, CoreLinkError> {
        self.nodeServices().map_err(CoreLinkError::internal)?.peers().startPairing(crate::NodeServices::PeerEndpoint { nodeId, address },
            transport).await
    }
    /// Confirms pairing while preserving the peer's structured failure.
    pub async fn finishPairing(&self, pairingId: String, confirmationCode: String)
        -> Result<crate::NodeServices::PairedPeer, CoreLinkError> {
        self.nodeServices().map_err(CoreLinkError::internal)?.peers().finishPairing(&pairingId, &confirmationCode).await
    }
    /// Cancels pending pairing without flattening its error metadata.
    pub async fn cancelPairing(&self, pairingId: String) -> Result<(), CoreLinkError> {
        self.nodeServices().map_err(CoreLinkError::internal)?.peers().cancelPairing(&pairingId).await
    }
    pub fn pairingPrompts(&self) -> Result<Vec<crate::NodeServices::PairingPrompt>, String> {
        self.nodeServices()?.peers().pairingPrompts().map_err(|error| error.to_string())
    }
    /// 仅本机 UI 观察待确认配对；使用共享节点状态通知，不建立第二套事件通道。
    pub fn pairingPromptsFlow(&self) -> Result<StateFlow<Vec<crate::NodeServices::PairingPrompt>>, String> {
        self.observePeerState(Self::pairingPrompts)
    }
    /// Exposes independent listener capabilities from the injected node peer service.
    pub fn listenerCapabilities(&self) -> Result<operit_peer_link::PeerListenerCapabilities, String> {
        Ok(self.nodeServices()?.peers().listenerCapabilities())
    }

    /// Opens only explicitly requested transports after runtime capability validation.
    pub async fn startListening(&self, transports: Vec<operit_peer_link::PeerTransport>) -> Result<(), String> {
        self.initializeDeviceSpaceControl().await?;
        self.nodeServices()?.peers().startListening(&transports).await.map_err(|error| error.to_string())
    }
    pub async fn stopListening(&self) -> Result<(), String> {
        self.nodeServices()?.peers().stop().await.map_err(|error| error.to_string())
    }
    /// Reads node-local listener preferences from their existing storage path.
    pub fn localHostConfig(&self) -> Result<Option<crate::PeerStateStore::PeerHostConfig>, String> {
        crate::PeerStateStore::PeerStateStore::new(self.localRuntime.runtimeStorageHost()).hostConfig()
    }
    pub async fn saveLocalHostConfig(&self, config: crate::PeerStateStore::PeerHostConfig) -> Result<(), String> {
        crate::PeerStateStore::PeerStateStore::new(self.localRuntime.runtimeStorageHost()).saveHostConfig(&config).await
    }
    /// Initializes device presentation and the creator’s Space policy.
    pub async fn initializeDeviceInfo(&self, supplied: LinkDeviceInfo) -> Result<LinkDeviceInfo, String> {
        let info = self.initializeDeviceProfile(supplied).await?;
        self.initializeDeviceSpaceControl().await?;
        Ok(info)
    }

    /// Publishes local device presentation independently of the control writer.
    pub async fn initializeDeviceProfile(&self, supplied: LinkDeviceInfo) -> Result<LinkDeviceInfo, String> {
        let info = crate::PeerStateStore::PeerStateStore::new(self.localRuntime.runtimeStorageHost())
            .deviceInfo(supplied, false).await?;
        self.writeDeviceProfile(&info).await?;
        Ok(info)
    }

    /// Installs the creator policy before asynchronous Space work starts.
    pub async fn initializeDeviceSpaceControl(&self) -> Result<(), String> {
        self.networkControlStore.initializeCurrentSpace().await.map(|_| ())
    }

    pub async fn updateDeviceInfo(&self, supplied: LinkDeviceInfo) -> Result<LinkDeviceInfo, String> {
        let info = crate::PeerStateStore::PeerStateStore::new(self.localRuntime.runtimeStorageHost())
            .deviceInfo(supplied, true).await?;
        self.writeDeviceProfile(&info).await?;
        Ok(info)
    }

    /// Renames only this device, retaining hardware metadata and pairing identity.
    pub async fn renameCurrentDevice(&self, name: String) -> Result<String, String> {
        let profile = self.spaceStore.deviceProfile(&self.nodeRouter.localNodeId())?
            .ok_or("Current device profile is not initialized")?;
        let info = self.updateDeviceInfo(LinkDeviceInfo {
            platform: profile.platform,
            model: profile.model,
            customName: Some(name.trim().to_owned()),
            pairingIncarnation: profile.pairingIncarnation,
        }).await?;
        Ok(info.displayName())
    }

    /// Publishes the host metadata and effective device name to the Space.
    async fn writeDeviceProfile(&self, info: &LinkDeviceInfo) -> Result<(), String> {
        self.spaceStore.writeLocalDeviceProfile(info.displayName(), info.platform.clone(),
            info.model.clone(), operit_runtime::CORE_VERSION.to_string(),
            info.pairingIncarnation.clone()).await?;
        self.spaceStore.writeLocalProtocol(crate::PeerProtocol::VERSION).await
    }

    /// Returns the converged Space membership owned by this CoreNode.
    #[allow(non_snake_case)]
    pub fn deviceSpace(&self) -> Result<CoreSpace, String> {
        self.spaceStore.space()
    }

    /// Reads a complete overview, retrying if membership changes during the read.
    pub fn deviceSpaceSnapshot(&self) -> Result<RuntimeDeviceSpaceSnapshot, String> {
        for _ in 0..3 {
            let space = self.deviceSpace()?;
            let topology = self.deviceSpaceTopology()?;
            if space == self.deviceSpace()?
                && space.members.iter().collect::<BTreeSet<_>>()
                    == topology
                        .devices
                        .iter()
                        .map(|device| &device.deviceId)
                        .collect()
            {
                return Ok(RuntimeDeviceSpaceSnapshot { space, topology });
            }
        }
        Err("Device space changed while reading its overview".to_string())
    }

    /// Observes local synchronization execution separately from topology changes.
    pub fn spaceSyncProgressFlow(&self) -> StateFlow<Vec<crate::SpaceSyncProgress::SpaceSyncProgress>> {
        self.persistenceSyncService().progressFlow()
    }

    /// Expose the current local file only to clients watching this Core.
    pub fn workspaceSyncActivityFlow(&self) -> StateFlow<Option<WorkspaceSyncActivity>> {
        use operit_store::WorkspaceFileSyncStore::WorkspaceFileActivity;
        self.persistenceSyncService().workspaceFiles().fileActivityFlow().map(|activity| {
            activity.map(|work| match work {
                WorkspaceFileActivity::Scanning(path) => WorkspaceSyncActivity { path, applying: false },
                WorkspaceFileActivity::Applying(path) => WorkspaceSyncActivity { path, applying: true },
            })
        })
    }

    /// Reads progress between other reachable Space members on demand.
    pub async fn observeSpaceSyncProgress(&self) -> Result<Vec<SpaceSyncObservation>, String> {
        let space = self.deviceSpace()?;
        let topology = self.deviceSpaceTopology()?;
        let local = &topology.currentDeviceId;
        let peers = topology.devices.iter().filter(|device| device.online && device.deviceId != *local
            && device.coreVersion.is_some() && space.members.contains(&device.deviceId));
        let responses = stream::iter(peers.map(|device| async {
            let peer = &device.deviceId;
            let request = PeerSyncMethod::ObservedSyncProgress.request(
                operit_link::nextCoreRouteRequestId("observe-space-sync"), CoreValue::Null);
            let router = &self.nodeRouter;
            let received = tokio::select! {
                response = router.callNode(peer.clone(), request) => response.result
                    .and_then(|value| fromCoreValue::<Vec<SpaceSyncObservation>>(value)
                        .map_err(|error| CoreLinkError::internal(error.to_string()))),
                _ = defaultHostRuntimeTaskSchedulerHost().waitForHostRuntimeDelay(2_000) =>
                    Err(CoreLinkError::new("SPACE_SYNC_OBSERVATION_TIMEOUT", "Peer progress query timed out")),
            };
            (peer, received)
        })).buffer_unordered(8).collect::<Vec<_>>().await;
        let current = self.deviceSpace()?;
        if current.spaceId != space.spaceId {
            return Err("Space changed while observing synchronization".to_string());
        }
        let mut pairs = BTreeMap::<(String, String), SpaceSyncObservation>::new();
        for (peer, response) in responses {
            let Ok(observations) = response else { continue; };
            if !current.members.contains(peer) { continue; }
            for mut observation in observations {
                let progress = &mut observation.progress;
                let other = &progress.peerNodeId;
                if progress.spaceId != current.spaceId || other == local || other == peer
                    || !current.members.contains(other) { continue; }
                progress.error = None;
                observation.deviceId.clone_from(peer);
                let key = if peer < other { (peer.clone(), other.clone()) } else { (other.clone(), peer.clone()) };
                let pair = pairs.entry(key).or_insert_with(|| observation.clone());
                if observation.progress.updatedAt > pair.progress.updatedAt
                    || (observation.progress.updatedAt == pair.progress.updatedAt && observation.deviceId < pair.deviceId) {
                    *pair = observation;
                }
            }
        }
        Ok(pairs.into_values().collect())
    }

    /// Observes persistent Space changes and live Peer Links through the shared Host scheduler.
    pub fn deviceSpaceSnapshotFlow(&self) -> Result<StateFlow<RuntimeDeviceSpaceSnapshot>, String> {
        let (changes, mut changed) = tokio::sync::mpsc::channel(1);
        let mutationSubscription = subscribeSyncMutations(move || {
            let _ = changes.try_send(());
        });
        let mut peers = self.nodeServices()?.peers().subscribePeerChanges();
        let state = StateFlow::new(self.deviceSpaceSnapshot()?);
        let service = self.clone();
        let (stop, mut stopped) = oneshot::channel::<()>();
        let overview = spaceOverviewSubscription(&state, stop);
        defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeAsyncTask(
            "device-space-overview-watch",
            Box::new(move || Box::pin(async move {
                let _subscription = mutationSubscription;
                loop {
                    tokio::select! {
                        _ = &mut stopped => break,
                        event = changed.recv() => { if event.is_none() { break; } },
                        event = peers.recv() => {
                            if matches!(event, Err(tokio::sync::broadcast::error::RecvError::Closed)) { break; }
                        },
                    }
                    // Join writes several records. Coalesce the burst and let writers
                    // release their datastore locks before reading the projection.
                    tokio::select! {
                        _ = &mut stopped => break,
                        result = defaultHostRuntimeTaskSchedulerHost().waitForHostRuntimeDelay(25) => {
                            if let Err(error) = result {
                                operit_util::AppLogger::AppLogger::w(
                                    "RuntimeRemoteLinkService", &format!("Space overview delay failed: {error}"));
                                break;
                            }
                        },
                    }
                    match crate::fault_isolation::run("refresh Space overview", || service.deviceSpaceSnapshot()) {
                        Ok(snapshot) => state.set_value(snapshot),
                        Err(error) => { operit_util::AppLogger::AppLogger::w(
                            "RuntimeRemoteLinkService", &format!("Space overview refresh failed: {error}")); },
                    }
                }
            })),
        ).map_err(|error| error.to_string())?;
        Ok(overview)
    }

    /// Reads only this device's bounded configuration, never a business replica.
    pub fn devicePreferences(&self, nodeId: String) -> Result<BTreeMap<String, serde_json::Value>, String> {
        let space = self.spaceStore.space()?;
        if !space.members.contains(&nodeId) { return Err("Device is not a Space member".into()); }
        operit_store::DevicePreferencesStore::DevicePreferencesStore::new(self.localRuntime.runtimeStorageHost())
            .read(&space.spaceId, &nodeId).map(|state| state.values())
    }

    /// Local configuration editors can configure a member without granting storage.
    pub async fn setDevicePreference(&self, nodeId: String, key: String, value: Option<serde_json::Value>) -> Result<(), String> {
        let space = self.spaceStore.space()?;
        if !space.members.contains(&nodeId) || self.networkControlStore.nodeIsDisconnected(&nodeId)? {
            return Err("Device is not an active Space member".into());
        }
        operit_store::DevicePreferencesStore::DevicePreferencesStore::new(self.localRuntime.runtimeStorageHost())
            .set(&space.spaceId, &nodeId, &self.nodeRouter.localNodeId(), &key, value).await.map(|_| ())
    }

    /// Creates the initial administrator policy for this device's new single-device Space.
    #[allow(non_snake_case)]
    pub async fn bootstrapDeviceSpaceControl(&self) -> Result<NetworkControlState, String> {
        self.networkControlStore.bootstrapCurrentSpace().await
    }

    /// Returns current identity definitions, device assignments, and removal state.
    #[allow(non_snake_case)]
    pub fn deviceSpaceControl(&self) -> Result<NetworkControlState, String> {
        self.networkControlStore.currentState()
    }

    /// Returns accepted and rejected authorization commands for the current Space.
    #[allow(non_snake_case)]
    pub fn deviceSpaceControlAudit(&self) -> Result<Vec<NetworkControlAuditRecord>, String> {
        let localNodeId = self.nodeRouter.localNodeId();
        if !self
            .networkControlStore
            .nodeHasCapability(&localNodeId, "network.audit.read", None)?
        {
            return Err("current device cannot read the Space control audit".to_string());
        }
        self.networkControlStore.audit()
    }

    /// Defines one custom role from named capabilities.
    #[allow(non_snake_case)]
    pub async fn defineDeviceSpaceRole(&self, role: NetworkControlRole) -> Result<(), String> {
        self.networkControlStore.defineRole(role).await.map(|_| ())
    }

    /// Updates one existing custom role from named capabilities.
    #[allow(non_snake_case)]
    pub async fn updateDeviceSpaceRole(&self, role: NetworkControlRole) -> Result<(), String> {
        self.networkControlStore.updateRole(role).await.map(|_| ())
    }

    /// Removes one custom role; devices holding it fall back to the default user identity.
    #[allow(non_snake_case)]
    pub async fn removeDeviceSpaceRole(&self, roleId: String) -> Result<(), String> {
        self.networkControlStore.removeRole(roleId).await.map(|_| ())
    }

    /// Sets one existing identity as the device's current identity.
    #[allow(non_snake_case)]
    pub async fn setDeviceSpaceIdentity(
        &self,
        assignment: NetworkControlIdentityAssignment,
    ) -> Result<(), String> {
        self.networkControlStore.setIdentity(assignment).await.map(|_| ())
    }

    /// Resets one device's identity to the default user identity. Members
    /// keep an identity at all times, so a reset never strips the basic
    /// capabilities the device's own UI depends on.
    #[allow(non_snake_case)]
    pub async fn clearDeviceSpaceIdentity(&self, nodeId: String) -> Result<(), String> {
        self.networkControlStore.clearIdentity(nodeId).await.map(|_| ())
    }

    /// Updates one named Space policy setting under the current administrator policy.
    #[allow(non_snake_case)]
    pub async fn updateDeviceSpacePolicy(&self, policyId: String, value: String) -> Result<(), String> {
        self.networkControlStore
            .updatePolicy(policyId, value).await
            .map(|_| ())
    }

    /// Restores an existing Space member to ordinary membership before it reconnects or rejoins.
    #[allow(non_snake_case)]
    pub async fn admitDeviceSpaceMember(&self, deviceId: String) -> Result<(), String> {
        self.networkControlStore.admitMember(deviceId).await.map(|_| ())
    }

    /// Forgets a device completely: the Space policy drops every record for it,
    /// the Space membership ejects it, its join-request history is deleted, and
    /// every local pairing credential is removed while its live Peer Link ends.
    /// The device returns to stranger state — reconnecting requires a fresh
    /// pairing plus a new join approval.
    ///
    /// Before the local erase completes, one best-effort removal notice goes to
    /// the removed device and to every device this removal cuts off, so a
    /// bridge's far side learns the removal instead of staying in a stale view.
    #[allow(non_snake_case)]
    pub async fn removeDeviceSpaceMember(&self, deviceId: String) -> Result<(), String> {
        // Links and routes are captured before the policy change: removing one
        // device can cut devices that were only reachable through it, and the
        // notice needs the first hop that still reaches them.
        let notices = self.captureRemovalNotices()?;
        self.networkControlStore.removeMember(deviceId.clone()).await?;
        if crate::host_time::timeout(
            REMOVAL_NOTICES_BUDGET,
            self.deliverRemovalNotices(&deviceId, notices),
        )
        .await
        .is_err()
        {
            operit_util::AppLogger::AppLogger::w(
                "RuntimeRemoteLinkService",
                &format!("Removal notice phase exhausted its budget removed={deviceId}"),
            );
        }
        self.spaceStore.removeRemoteMember(deviceId.clone()).await?;
        space_join::purgeDevice(self, &deviceId).await?;
        self.nodeServices()?.peers().removePairedPeer(&deviceId).await
            .map_err(|error| error.to_string())
    }

    /// Captures the first hop that currently reaches every other member.
    fn captureRemovalNotices(&self) -> Result<Vec<(String, String)>, String> {
        let mut notices = Vec::new();
        for nodeId in self.spaceStore.space()?.members {
            if nodeId == self.nodeRouter.localNodeId() { continue; }
            if let Some(plan) = self.nodeRouter.nodeRoutePlan(&nodeId)? {
                notices.push((nodeId, plan.firstHop().to_string()));
            }
        }
        Ok(notices)
    }

    /// Delivers one best-effort control exchange along the captured route. The
    /// notice carries the ordinary control log, so the receiving side
    /// replay-validates it exactly like a normal synchronization and never
    /// acts on a bare claim. Failures never block the removal.
    async fn deliverRemovalNotices(&self, removedNodeId: &str, notices: Vec<(String, String)>) {
        let operations = match self.networkControlStore.currentSpaceOperations() {
            Ok(operations) => operations,
            Err(error) => {
                operit_util::AppLogger::AppLogger::w(
                    "RuntimeRemoteLinkService",
                    &format!("Removal notice skipped removed={removedNodeId} error={error}"),
                );
                return;
            }
        };
        let args = match toCoreValue(operations) {
            Ok(args) => args,
            Err(error) => {
                operit_util::AppLogger::AppLogger::w(
                    "RuntimeRemoteLinkService",
                    &format!("Removal notice encoding failed removed={removedNodeId} error={error}"),
                );
                return;
            }
        };
        for (nodeId, firstHop) in &notices {
            // Members that stay reachable keep learning through the normal
            // synchronization loop; only the cut-off devices need this push.
            if nodeId != removedNodeId
                && self.nodeRouter.nodeIsReachable(nodeId).unwrap_or(false)
            {
                continue;
            }
            // The removed device is notified last: its own notice retires it,
            // and a retired bridge would reject the exchange it must still
            // forward for the far side.
            if nodeId == removedNodeId { continue; }
            self.deliverRemovalNotice(nodeId, firstHop, &args).await;
        }
        if let Some((nodeId, firstHop)) = notices
            .iter()
            .find(|(nodeId, _)| nodeId == removedNodeId)
            .cloned()
        {
            self.deliverRemovalNotice(&nodeId, &firstHop, &args).await;
        }
    }

    /// Delivers one removal notice along the captured first hop.
    async fn deliverRemovalNotice(&self, nodeId: &str, firstHop: &str, args: &CoreValue) {
        let request = CoreCallRequest::new(
            operit_link::nextCoreRouteRequestId("space-removal-notice"),
            NODE_SPACE_CONTROL_TARGET,
            "exchange",
            args.clone(),
        );
        let delivery = self
            .nodeRouter
            .sendSpaceEnvelopeAlongHop(firstHop, nodeId, request);
        match crate::host_time::timeout(REMOVAL_NOTICE_TIMEOUT, delivery).await {
            Ok(response) if response.result.is_ok() => {}
            Ok(response) => {
                operit_util::AppLogger::AppLogger::w(
                    "RuntimeRemoteLinkService",
                    &format!(
                        "Removal notice rejected target={nodeId} hop={firstHop} error={:?}",
                        response.result.err()
                    ),
                );
            }
            Err(_) => {
                operit_util::AppLogger::AppLogger::w(
                    "RuntimeRemoteLinkService",
                    &format!("Removal notice timed out target={nodeId} hop={firstHop}"),
                );
            }
        }
    }

    /// Retires this device once the shared policy removed it, dropping every
    /// pairing it held at that moment. The removal forgets immediately: a
    /// deferred delete cannot tell those pairings from ones created later by
    /// pairing again for re-admission.
    pub(crate) async fn retireRemovedDevice(&self) -> Result<bool, String> {
        Ok(space_join::retireRemovedLocalDevice(self, None).await?.is_some())
    }

    /// Prohibits one device from direct connection and route transit immediately.
    #[allow(non_snake_case)]
    pub async fn disconnectDeviceSpaceNode(&self, deviceId: String) -> Result<(), String> {
        self.networkControlStore.disconnectNode(deviceId.clone()).await?;
        self.nodeServices()?.peers().disconnectPeer(&deviceId).await
            .map_err(|error| error.to_string())
    }

    /// Returns the synchronized device metadata and direct-connection graph.
    #[allow(non_snake_case)]
    pub fn deviceSpaceTopology(&self) -> Result<RuntimeDeviceSpaceTopology, String> {
        let space = self.spaceStore.space()?;
        let controlState = match self.networkControlStore.currentState() {
            Ok(state) => Some(state),
            Err(error) => {
                operit_util::AppLogger::AppLogger::w("RuntimeRemoteLinkService", &format!("Space {} overview identity labels: {error}", space.spaceId));
                None
            }
        };
        let profiles = self.spaceStore.deviceProfiles()?;
        let currentDeviceId = self.nodeRouter.localNodeId();
        let peers = self.nodeServices()?.peers();
        let activePeers = peers.activePeerNodeIds().map_err(|error| error.to_string())?;
        let pairedPeers = peers.pairedPeers().map_err(|error| error.to_string())?.into_iter()
            .map(|peer| peer.nodeId).collect::<BTreeSet<_>>();
        let automaticPeers = peers.automaticPeerNodeIds();
        let connectingPeers = peers.connectingPeerNodeIds();
        let roundTrips = peers.peerRoundTripTimes();
        let mut protocolFailures = peers.peerProtocolFailures();
        let devices = space
            .members
            .iter().cloned()
            .map(|deviceId| {
                let fallback = CoreSpaceDeviceProfile {
                    protocolVersion: None,
                    nodeId: deviceId.clone(), displayName: deviceId.clone(), userName: String::new(),
                    platform: String::new(), model: String::new(), coreVersion: None,
                    pairingIncarnation: None, updatedAt: 1,
                };
                let profile = profiles.get(&deviceId).unwrap_or(&fallback);
                let routePlan = if deviceId == currentDeviceId {
                    None
                } else {
                    self.nodeRouter.nodeRoutePlan(&deviceId).unwrap_or_else(|error| {
                        operit_util::AppLogger::AppLogger::w("RuntimeRemoteLinkService", &format!("Space {} device {deviceId} route: {error}", space.spaceId));
                        None
                    })
                };
                let online = deviceId == currentDeviceId || routePlan.is_some();
                let mut device = runtimeDeviceSpaceDevice(
                    profile,
                    online,
                    routePlan.as_ref(),
                    controlState.as_ref().and_then(|state| runtimeDeviceSpaceIdentity(state, &deviceId)),
                );
                // A live direct channel has already authenticated the current protocol.
                if deviceId == currentDeviceId || activePeers.contains(&deviceId) {
                    device.protocolVersion = Some(crate::PeerProtocol::VERSION);
                }
                device
            })
            .collect::<Vec<_>>();
        let devicesById = devices
            .iter()
            .map(|device| (device.deviceId.clone(), device))
            .collect::<BTreeMap<_, _>>();
        protocolFailures.retain(|peer, _| devicesById.contains_key(peer) && !activePeers.contains(peer));
        let announcedAutomatic = self.spaceStore.topologyRecords()?.into_iter().flat_map(|(owner, record)| {
            record.automaticPeerNodeIds().iter().map(|peer| {
                if owner < *peer { (owner.clone(), peer.clone()) } else { (peer.clone(), owner.clone()) }
            }).collect::<Vec<_>>()
        }).collect::<BTreeSet<_>>();
        let connections = self
            .spaceStore
            .deviceConnectionsForSpace(&space)?
            .into_iter()
            .filter(|connection| connection.firstDeviceId != currentDeviceId && connection.secondDeviceId != currentDeviceId)
            .chain(activePeers.iter().chain(&pairedPeers).chain(&connectingPeers)
                .filter(|peer| devicesById.contains_key(*peer)).map(|peer| CoreSpaceDeviceConnection {
                    firstDeviceId: currentDeviceId.clone(), secondDeviceId: peer.clone(),
                }))
            .chain(protocolFailures.keys().map(|peer| CoreSpaceDeviceConnection {
                firstDeviceId: currentDeviceId.clone(), secondDeviceId: peer.clone(),
            }))
            .map(|mut connection| {
                // Routing announcements are directed and independently owned. The
                // overview shows device pairs, so merge A -> B and B -> A here
                // without discarding either owner's routing/quality record.
                if connection.firstDeviceId > connection.secondDeviceId {
                    std::mem::swap(
                        &mut connection.firstDeviceId,
                        &mut connection.secondDeviceId,
                    );
                }
                connection
            })
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|connection| {
                let first = devicesById.get(&connection.firstDeviceId).ok_or_else(|| {
                    format!(
                        "Device profile is missing for connection endpoint: {}",
                        connection.firstDeviceId
                    )
                })?;
                let second = devicesById.get(&connection.secondDeviceId).ok_or_else(|| {
                    format!(
                        "Device profile is missing for connection endpoint: {}",
                        connection.secondDeviceId
                    )
                })?;
                let directPeer = if connection.firstDeviceId == currentDeviceId {
                    Some(&connection.secondDeviceId)
                } else if connection.secondDeviceId == currentDeviceId {
                    Some(&connection.firstDeviceId)
                } else {
                    None
                };
                let directlyOnline = directPeer.map(|peer| activePeers.contains(peer));
                let failure = directPeer.and_then(|peer| protocolFailures.get(peer));
                let (status, reason) = match failure {
                    Some(failure) => (RuntimeDeviceSpaceConnectionStatus::VersionMismatch, failure.code.clone()),
                    None if directPeer.is_some_and(|peer| connectingPeers.contains(peer)) && directlyOnline != Some(true) =>
                        (RuntimeDeviceSpaceConnectionStatus::Connecting, "Negotiating an authenticated Space connection".into()),
                    None => runtimeDeviceSpaceConnectionState(first, second, directlyOnline),
                };
                let automatic = match directPeer {
                    Some(peer) => automaticPeers.contains(peer) || connectingPeers.contains(peer),
                    None => announcedAutomatic.contains(&(connection.firstDeviceId.clone(), connection.secondDeviceId.clone())),
                };
                let paired = match directPeer {
                    Some(peer) => pairedPeers.contains(peer),
                    None => !automatic,
                };
                let roundTripMs = directPeer.and_then(|peer| roundTrips.get(peer)).copied();
                Ok(RuntimeDeviceSpaceConnection {
                    firstDeviceId: connection.firstDeviceId,
                    secondDeviceId: connection.secondDeviceId,
                    status,
                    reason,
                    paired,
                    automatic,
                    roundTripMs,
                    reasonDetails: failure.and_then(|failure| failure.details.clone())
                        .and_then(|details| fromCoreValue(details).ok()),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(RuntimeDeviceSpaceTopology {
            currentDeviceId,
            devices,
            connections,
        })
    }

    /// Publishes the active user identity name as synchronized device metadata.
    #[allow(non_snake_case)]
    pub async fn updateCurrentDeviceUserName(
        &self,
        userName: String,
    ) -> Result<RuntimeDeviceSpaceDevice, String> {
        let profile = self.spaceStore.writeLocalDeviceUserName(userName).await?;
        let controlState = self.networkControlStore.currentState()?;
        Ok(runtimeDeviceSpaceDevice(
            &profile,
            true,
            None,
            runtimeDeviceSpaceIdentity(&controlState, &profile.nodeId),
        ))
    }

    /// Adopts Space membership received through an explicit authenticated join.
    #[allow(non_snake_case)]
    pub async fn adoptDeviceSpace(&self, space: CoreSpace) -> Result<CoreSpace, String> {
        self.spaceStore.adopt(space).await
    }

    /// Records one directly paired device's current Space projection.
    #[allow(non_snake_case)]
    pub async fn observePairedDeviceSpace(
        &self,
        deviceId: String,
        space: CoreSpace,
    ) -> Result<CoreSpace, String> {
        if !self.pairedDevicesSnapshot()?.contains_key(&deviceId) {
            return Err(format!("paired device does not exist: {deviceId}"));
        }
        self.spaceStore.observePairedDeviceSpace(deviceId, space).await
    }

    /// Renames the current Space and returns its new synchronized identity.
    #[allow(non_snake_case)]
    pub async fn renameDeviceSpace(&self, spaceName: String) -> Result<CoreSpace, String> {
        self.spaceStore.rename(spaceName).await
    }

    /// Leaves the current device space while preserving all direct pairing records.
    #[allow(non_snake_case)]
    pub async fn leaveDeviceSpace(&self) -> Result<CoreSpace, String> {
        space_join::leave(self).await
    }

    /// 加入直接配对节点的 Space。地址、会话与鉴权由同一个节点通信服务处理。
    pub async fn joinPairedDeviceSpace(&self, deviceId: String) -> Result<CoreSpace, String> {
        // Compatibility entry point: never admit a member without local approval.
        let request = self.requestDeviceSpaceJoin(deviceId).await?;
        let status = self.refreshDeviceSpaceJoin(request.requestId).await?;
        if status.status != SpaceJoinStatus::Joined {
            return Err("SPACE_JOIN_PENDING: Waiting for the target device to approve the join request".into());
        }
        self.spaceStore.space()
    }

    pub async fn requestDeviceSpaceJoin(&self, deviceId: String) -> Result<SpaceJoinRequest, String> {
        space_join::request(self, deviceId).await
    }

    pub async fn outgoingDeviceSpaceJoins(&self) -> Result<Vec<SpaceJoinRequest>, String> {
        space_join::outgoing(self).await
    }

    pub async fn incomingDeviceSpaceJoins(&self) -> Result<Vec<SpaceJoinRequest>, String> {
        space_join::incoming(self).await
    }

    pub async fn refreshDeviceSpaceJoin(&self, requestId: String) -> Result<SpaceJoinRequest, String> {
        space_join::refresh(self, requestId).await
    }

    pub async fn decideDeviceSpaceJoin(&self, requestId: String, assignmentVersion: u64, approve: bool) -> Result<SpaceJoinRequest, String> {
        space_join::decide(self, requestId, assignmentVersion, approve).await
    }

    pub async fn cancelDeviceSpaceJoin(&self, requestId: String) -> Result<SpaceJoinRequest, String> {
        space_join::cancel(self, requestId).await
    }

    /// Captures member profiles and control history for direct Space propagation.
    pub(crate) fn peerSpaceSnapshot(&self) -> Result<PeerSpaceSnapshot, String> {
        crate::NodeSpaceService::peerSpaceSnapshot(self)
    }

    /// Applies a complete peer projection, following only an approved cross-Space merge.
    pub(crate) async fn observePeerSpaceSnapshot(&self, peerNodeId: &str, snapshot: PeerSpaceSnapshot) -> Result<CoreSpace, String> {
        crate::NodeSpaceService::observePeerSpaceSnapshot(self, peerNodeId, snapshot).await
    }

    /// 仅 Router 验证直接入站授权后调用；身份来自已鉴权连接，不从 args 取身份。
    pub(crate) async fn acceptPeerSpaceCall(
        &self, peerNodeId: &str, request: CoreCallRequest,
    ) -> Result<CoreValue, String> {
        crate::NodeSpaceService::dispatchPeerSpaceCall(self, peerNodeId, request).await
    }

    pub(crate) async fn acceptSpaceApprovalCall(&self, origin: &str, request: CoreCallRequest) -> Result<CoreValue, String> {
        space_join::receiveApproval(self, origin, request).await
    }

    /// Returns one device-indexed projection from the preserved state files, without exposing sessions.
    #[allow(non_snake_case)]
    pub fn pairedDevicesSnapshot(&self) -> Result<BTreeMap<String, RuntimePairedDevice>, String> {
        let peers = self
            .nodeServices()?.peers()
            .pairedPeers()
            .map_err(|error| error.to_string())?;
        Ok(peers
            .into_iter()
            .map(|peer| {
                (
                    peer.nodeId.clone(),
                    RuntimePairedDevice {
                        deviceId: peer.nodeId,
                        deviceInfo: LinkDeviceInfo {
                            platform: String::new(),
                            model: peer.displayName.clone(),
                            customName: None,
                            pairingIncarnation: peer.pairingIncarnation.clone(),
                        },
                        inbound: peer.inbound,
                        outbound: peer.outbound,
                    },
                )
            })
            .collect())
    }

    /// Connectivity and pairing state are exposed by the shared NodeServices instance.
    #[allow(non_snake_case)]
    pub fn pairedDevicesFlow(
        &self,
    ) -> Result<StateFlow<BTreeMap<String, RuntimePairedDevice>>, String> {
        self.observePeerState(|service| service.pairedDevicesSnapshot())
    }

    #[allow(non_snake_case)]
    pub fn pairedDeviceStatusesFlow(
        &self,
    ) -> Result<StateFlow<BTreeMap<String, RuntimePairedDeviceStatus>>, String> {
        self.observePeerState(|service| {
            Ok(pairedDeviceStatusesFromState(
                service.pairedDevicesSnapshot()?,
                service.nodeServices()?.peers().activePeerNodeIds()
                    .map_err(|error| error.to_string())?,
            ))
        })
    }

    /// 先订阅再取快照；断线、配对和撤销都更新观察值，最后一个订阅释放时退出。
    fn observePeerState<T>(
        &self,
        snapshot: fn(&Self) -> Result<T, String>,
    ) -> Result<StateFlow<T>, String>
    where
        T: Clone + PartialEq + Send + Sync + 'static,
    {
        let mut changes = self.nodeServices()?.peers().subscribePeerChanges();
        let state = StateFlow::new(snapshot(self)?);
        let (stop, mut stopped) = oneshot::channel();
        let watch = spaceOverviewSubscription(&state, stop);
        let service = self.clone();
        defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeAsyncTask(
            "node-peer-state-watch",
            Box::new(move || Box::pin(async move {
                loop {
                    tokio::select! {
                        _ = &mut stopped => break,
                        event = changes.recv() => {
                            if matches!(event, Err(tokio::sync::broadcast::error::RecvError::Closed)) {
                                break;
                            }
                        },
                    }
                    match snapshot(&service) {
                        Ok(value) => state.set_value(value),
                        Err(error) => {
                            operit_util::AppLogger::AppLogger::w(
                                "RuntimeRemoteLinkService", &format!("Peer state refresh failed: {error}"));
                        },
                    }
                }
            })),
        ).map_err(|error| error.to_string())?;
        Ok(watch)
    }

    /// Returns whether one paired device currently has an active Peer Link.
    #[allow(non_snake_case)]
    pub fn pairedDeviceOnline(&self, deviceId: String) -> Result<bool, String> {
        if !self.pairedDevicesSnapshot()?.contains_key(&deviceId) {
            return Err(format!("paired device does not exist: {deviceId}"));
        }
        Ok(self.nodeServices()?.peers().activePeerNodeIds()
            .map_err(|error| error.to_string())?.contains(&deviceId))
    }

    /// Moves one chat whose route metadata cannot be presented onto this device.
    ///
    /// This only rewrites the Binding. It does not resume an in-progress turn.
    #[allow(non_snake_case)]
    pub async fn claimMissingBindingLocal(&self, chatId: String) -> Result<(), String> {
        if chatId.trim().is_empty() {
            return Err("route claim chat id must not be empty".to_string());
        }
        if self.nodeRouter.bindingRouteStatus(chatId.clone()).is_ok() {
            return Err("binding owner is already known".to_string());
        }
        let localNodeId = self.nodeRouter.localNodeId();
        let bindingStore = CoreNodeBindingStore::new(self.localRuntime.runtimeStorageHost()).await?;
        match bindingStore.bindingOptional(&chatId)? {
            Some(binding) if binding.nodeId == localNodeId => {
                Err("current device profile is still missing for this chat binding".to_string())
            }
            Some(binding) => {
                bindingStore.compareAndSet(&chatId, &binding.nodeId, &localNodeId).await?;
                Ok(())
            }
            None => {
                bindingStore.createLocal(&chatId).await?;
                Ok(())
            }
        }
    }

    /// Commits a chat Binding change, installs it on the target Core, and resumes there.
    #[allow(non_snake_case)]
    pub async fn requestChangeRoute(
        &self,
        chatId: String,
        targetNodeId: String,
        resumeContext: CoreRouteResumeContext,
    ) -> Result<(), String> {
        self.changeRoute(chatId, targetNodeId, Some(resumeContext)).await
    }

    /// Selects the Core for subsequent execution, taking ownership from an offline owner
    /// using existing replicas without waiting for its lifecycle or unsynchronized files.
    #[allow(non_snake_case)]
    pub async fn changeChatExecutionDevice(
        &self,
        chatId: String,
        targetNodeId: String,
    ) -> Result<BindingRouteStatus, String> {
        self.changeRoute(chatId.clone(), targetNodeId, None).await?;
        self.nodeRouter.bindingRouteStatus(chatId)
    }

    /// Shares route validation, synchronization and binding installation with turn handoff.
    #[allow(non_snake_case)]
    async fn changeRoute(
        &self,
        chatId: String,
        targetNodeId: String,
        resumeContext: Option<CoreRouteResumeContext>,
    ) -> Result<(), String> {
        let routeChangeStartedAt = currentTimeMillis();
        if chatId.trim().is_empty() {
            return Err("route change chat id must not be empty".to_string());
        }
        if targetNodeId.trim().is_empty() {
            return Err("route change target node id must not be empty".to_string());
        }
        let space = self.spaceStore.initialize().await?;
        if !space.members.iter().any(|member| member == &targetNodeId) {
            return Err(format!(
                "route change target is not a member of the current device space: {targetNodeId}"
            ));
        }
        if !self.spaceStore.deviceProfiles()?.get(&targetNodeId)
            .is_some_and(|profile| profile.coreVersion.is_some())
            || !self.networkControlStore.nodeHasCapability(&targetNodeId, "runtime.execute", None)?
        {
            return Err(format!(
                "route change target cannot host Core execution: {targetNodeId}"
            ));
        }
        let localNodeId = self.nodeRouter.localNodeId();
        if targetNodeId != localNodeId && !self.nodeRouter.nodeIsReachable(&targetNodeId)? {
            return Err(format!(
                "route change target is not reachable in the current device space: {targetNodeId}"
            ));
        }
        let bindingStore = CoreNodeBindingStore::new(self.localRuntime.runtimeStorageHost()).await?;
        let currentBinding = bindingStore.binding(&chatId)?;
        let offlineTakeover = resumeContext.is_none()
            && currentBinding.nodeId != localNodeId
            && !self.nodeRouter.nodeIsReachable(&currentBinding.nodeId)?;
        if !offlineTakeover {
            self.callChatCoreLifecycle(
                &currentBinding.nodeId,
                GeneratedRouteLifecycle::BeforeChangeRoute,
                chatId.clone(),
                None,
            )
            .await?;
        }

        let preparedAt = currentTimeMillis();
        operit_util::AppLogger::AppLogger::v_with_level(
            "CoreRouteTrace",
            &format!(
                "route_change.binding_observed chatId={} local={} currentOwner={} currentGeneration={} target={} elapsedMs={}",
                chatId,
                localNodeId,
                currentBinding.nodeId,
                currentBinding.generation,
                targetNodeId,
                currentTimeMillis() - routeChangeStartedAt
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        if currentBinding.nodeId == targetNodeId {
            operit_util::AppLogger::AppLogger::v_with_level(
                "CoreRouteTrace",
                &format!(
                    "route_change.noop chatId={} owner={} generation={} elapsedMs={}",
                    chatId,
                    currentBinding.nodeId,
                    currentBinding.generation,
                    currentTimeMillis() - routeChangeStartedAt
                ),
                operit_util::AppLogger::VERBOSE_LEVEL_2,
            );
        }

        if offlineTakeover {
            operit_util::AppLogger::AppLogger::i("CoreRouteTrace", &format!(
                "route_change.offline_takeover chatId={chatId} previousOwner={} target={targetNodeId} generation={}",
                currentBinding.nodeId, currentBinding.generation));
        } else {
            crate::host_time::timeout(CORE_ROUTE_SYNC_TIMEOUT,
                Box::pin(self.prepareRouteMetadata(&chatId, &currentBinding.nodeId, &targetNodeId)))
                .await.map_err(|error| format!(
                    "Core switch aborted before changing chat ownership: route synchronization timed out after {} seconds ({error}).", CORE_ROUTE_SYNC_TIMEOUT.as_secs()))??;
        }

        let metadataReadyAt = currentTimeMillis();
        let commit = bindingStore.compareAndSet(&chatId, &currentBinding.nodeId, &targetNodeId).await?;
        if commit.binding.nodeId != targetNodeId {
            return Err(format!(
                "route change committed to an unexpected target: {}",
                commit.binding.nodeId
            ));
        }
        operit_util::AppLogger::AppLogger::v_with_level(
            "CoreRouteTrace",
            &format!(
                "route_change.binding_committed chatId={} fromOwner={} target={} generation={} elapsedMs={}",
                chatId,
                currentBinding.nodeId,
                commit.binding.nodeId,
                commit.binding.generation,
                currentTimeMillis() - routeChangeStartedAt
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );

        self.installRouteBindingOnTarget(&targetNodeId, commit.operation.clone())
            .await?;

        let installedAt = currentTimeMillis();
        operit_util::AppLogger::AppLogger::i("CoreRouteTrace", &format!(
            "route_change.installed chatId={chatId} target={targetNodeId} prepareMs={} metadataMs={} bindingMs={} elapsedMs={}",
            preparedAt - routeChangeStartedAt, metadataReadyAt - preparedAt,
            installedAt - metadataReadyAt, installedAt - routeChangeStartedAt));

        let Some(resumeContext) = resumeContext else {
            return Ok(());
        };

        operit_util::AppLogger::AppLogger::v_with_level(
            "CoreRouteTrace",
            &format!(
                "route_change.lifecycle.after.start chatId={} target={} generation={} elapsedMs={}",
                chatId,
                targetNodeId,
                commit.binding.generation,
                currentTimeMillis() - routeChangeStartedAt
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        let lifecycleResult = self
            .callChatCoreLifecycle(
                &targetNodeId,
                GeneratedRouteLifecycle::AfterChangeRoute,
                chatId,
                Some(resumeContext),
            )
            .await;
        operit_util::AppLogger::AppLogger::v_with_level(
            "CoreRouteTrace",
            &format!(
                "route_change.lifecycle.after.done target={} generation={} elapsedMs={} result={}",
                targetNodeId,
                commit.binding.generation,
                currentTimeMillis() - routeChangeStartedAt,
                if lifecycleResult.is_ok() {
                    "ok"
                } else {
                    "error"
                }
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        lifecycleResult
    }

    /// Require the chat's file metadata, leaving body transfers to the target's subscription.
    #[allow(non_snake_case)]
    async fn prepareRouteMetadata(&self, chatId: &str, owner: &str, target: &str) -> Result<(), String> {
        let local = self.nodeRouter.localNodeId();
        let args = serde_json::json!({"chatId":chatId});
        let mut required: operit_store::SyncOperationStore::SyncReceipt = self.callRouteFileSync(
            &local, PeerSyncMethod::SyncChatFileBoundary, args.clone()).await?;
        // Receive the owner's edits before forwarding them to a remote target.
        let sync = self.persistenceSyncService();
        let mut peers = vec![owner, target];
        peers.dedup();
        for peer in peers {
            if peer == local || !self.networkControlStore.nodeHasCapability(peer, "storage.provide", None)? { continue; }
            if peer == owner {
                required.merge(self.callRouteFileSync(owner, PeerSyncMethod::SyncChatFileBoundary, args.clone()).await?);
            }
            Box::pin(sync.synchronizeForHandoff(peer)).await?;
        }
        let pending: usize = self.callRouteFileSync(target, PeerSyncMethod::SyncPrepareChatFiles, args).await?;
        if !self.routeSyncClock(target).await?.includes(&required) {
            return Err("Core switch aborted: target is missing chat file metadata".into());
        }
        if pending > 0 {
            operit_util::AppLogger::AppLogger::trace("CoreRouteTrace", &format!(
                "route_change.files_deferred chatId={chatId} target={target} count={pending}"));
        }
        Ok(())
    }

    #[allow(non_snake_case)]
    async fn routeSyncClock(&self, node: &str) -> Result<operit_store::SyncOperationStore::SyncReceipt, String> {
        let clock: serde_json::Value = self.callRouteFileSync(node, PeerSyncMethod::SyncClock,
            serde_json::Value::Null).await?;
        if let Some(errors) = clock.get("errors").and_then(serde_json::Value::as_array).filter(|errors| !errors.is_empty()) {
            return Err(format!("Core switch aborted: file synchronization on {node} reported {errors:?}"));
        }
        let receipt: operit_store::SyncOperationStore::SyncReceipt = serde_json::from_value(clock).map_err(|e|e.to_string())?;
        receipt.validate()?;
        Ok(receipt)
    }

    /// Uses the typed authenticated peer surface and the generated local
    /// application dispatcher, sharing the same method names and argument shape.
    #[allow(non_snake_case)]
    async fn callRouteFileSync<T: serde::de::DeserializeOwned>(&self, node: &str,
        method: PeerSyncMethod, args: serde_json::Value) -> Result<T, String> {
        let mut request = method.request(operit_link::nextCoreRouteRequestId("core-route-files"),
            toCoreValue(args).map_err(|e|e.to_string())?);
        let response = if node == self.nodeRouter.localNodeId() {
            request.target = self.nodeRouter.targetForSchema("application").ok_or("Application schema missing")?.into();
            self.localRuntime.callApplication(request).await
        } else {
            self.nodeRouter.callNode(node.to_string(), request).await
        };
        fromCoreValue(response.result.map_err(|e|e.to_string())?).map_err(|e|e.to_string())
    }

    /// Installs one committed Binding operation on the target without advancing sync clocks.
    #[allow(non_snake_case)]
    pub(super) async fn installRouteBindingOnTarget(
        &self,
        targetNodeId: &str,
        operation: operit_store::SyncOperationStore::SyncOperation,
    ) -> Result<(), String> {
        if targetNodeId == self.nodeRouter.localNodeId() {
            return Ok(());
        }
        let request = PeerSyncMethod::SyncApplyImmediateBindingOperation.request(
            operit_link::nextCoreRouteRequestId("core-route-binding-install"),
            toCoreValue(serde_json::json!({ "operation": operation }))
                .map_err(|error| error.to_string())?,
        );
        let response = self
            .nodeRouter
            .callNode(targetNodeId.to_string(), request)
            .await;
        let value = response.result.map_err(|error| error.to_string())?;
        let _: serde_json::Value = fromCoreValue(value).map_err(|error| error.to_string())?;
        Ok(())
    }

    /// Invokes one route lifecycle callback on an explicit CoreNode target.
    #[allow(non_snake_case)]
    async fn callChatCoreLifecycle(
        &self,
        targetNodeId: &str,
        lifecycle: GeneratedRouteLifecycle,
        chatId: String,
        resumeContext: Option<CoreRouteResumeContext>,
    ) -> Result<(), String> {
        let route = crate::generated_space_lifecycle_route(lifecycle)
            .ok_or_else(|| format!("route lifecycle hook is not registered: {lifecycle:?}"))?;
        let mut args = BTreeMap::new();
        args.insert(route.bindingArgument.to_string(), CoreValue::String(chatId));
        if let Some(resumeContext) = resumeContext {
            args.insert(
                "resumeContext".to_string(),
                toCoreValue(resumeContext).map_err(|error| error.to_string())?,
            );
        }
        let request = CoreCallRequest::new(
            format!("core-route-lifecycle-{}", currentTimeMillis()),
            CORE_INTERNAL_TARGET,
            route.methodName,
            CoreValue::Map(args),
        );
        let response = if targetNodeId == self.nodeRouter.localNodeId() {
            self.localRuntime.callSpace(request).await
        } else {
            self.nodeRouter
                .callNodeSpace(targetNodeId.to_string(), request)
                .await
        };
        let value = response.result.map_err(|error| error.to_string())?;
        fromCoreValue::<()>(value).map_err(|error| error.to_string())
    }

    /// 配对状态来自统一节点服务，不再发送旧 sessionInfo 请求。
    pub async fn pairedDeviceStatus(
        &self,
        deviceId: String,
    ) -> Result<RuntimePairedDeviceStatus, String> {
        if !self.pairedDevicesSnapshot()?.contains_key(&deviceId) {
            return Ok(RuntimePairedDeviceStatus::Invalid);
        }
        if !self.spaceStore.contains(deviceId.clone())? {
            return Ok(RuntimePairedDeviceStatus::RemovedFromSpace);
        }
        Ok(if self.pairedDeviceOnline(deviceId)? {
            RuntimePairedDeviceStatus::Online
        } else {
            RuntimePairedDeviceStatus::Offline
        })
    }

    /// Disconnects one directly adjacent device while preserving pairing records.
    #[allow(non_snake_case)]
    pub async fn disconnectDeviceSpaceConnection(&self, deviceId: String) -> Result<(), String> {
        let localDeviceId = self.nodeRouter.localNodeId();
        let space = self.spaceStore.initialize().await?;
        if !space.members.iter().any(|member| member == &deviceId) {
            return Err(format!(
                "device is not a member of the current device space: {deviceId}"
            ));
        }
        if deviceId == localDeviceId {
            return Err("current device cannot disconnect itself".to_string());
        }
        let peers = self.nodeServices()?.peers();
        peers.blockAutomaticConnection(&deviceId).await.map_err(|error| error.to_string())?;
        peers.disconnectPeer(&deviceId).await
            .map_err(|error| error.to_string())
    }

    /// 按设备撤销两个方向及全部渠道；不再自行编辑旧 session 文件。
    pub async fn removePairedDevice(&self, deviceId: String) -> Result<(), String> {
        self.nodeServices()?.peers().removePairedPeer(&deviceId).await
            .map_err(|error| error.to_string())
    }

    pub async fn startSpaceSync(&self) -> Result<(), String> {
        self.persistenceSyncService().start().await
    }
    pub fn stopSpaceSync(&self) -> Result<(), String> {
        self.persistenceSyncService().stop()
    }

    /// Builds the persistent synchronization service owned by this runtime facade.
    #[allow(non_snake_case)]
    fn persistenceSyncService(&self) -> SpacePersistenceSyncService {
        self.persistenceSync.clone()
    }
}

/// Converts one synchronized Store profile into the runtime-facing device model.
#[allow(non_snake_case)]
fn runtimeDeviceSpaceDevice(
    profile: &CoreSpaceDeviceProfile,
    online: bool,
    routePlan: Option<&CoreSpaceRoutePlan>,
    currentIdentity: Option<RuntimeDeviceSpaceIdentity>,
) -> RuntimeDeviceSpaceDevice {
    // Only a plan with more than one hop reports a relay: a single-hop plan is the
    // direct Peer Link the local device already observes itself.
    let (relayHops, relayPath) = match routePlan {
        Some(plan) if plan.hops() > 1 => (Some(plan.hops()), Some(plan.path.clone())),
        _ => (None, None),
    };
    RuntimeDeviceSpaceDevice {
        deviceId: profile.nodeId.clone(),
        userName: profile.userName.clone(),
        deviceName: profile.displayName.clone(),
        platform: profile.platform.clone(),
        model: profile.model.clone(),
        coreVersion: profile.coreVersion.clone(),
        protocolVersion: profile.protocolVersion,

        online,
        relayHops,
        relayPath,
        currentIdentity,
    }
}

/// Projects the one active identity assigned to a device into the runtime topology.
#[allow(non_snake_case)]
fn runtimeDeviceSpaceIdentity(
    state: &NetworkControlState,
    nodeId: &str,
) -> Option<RuntimeDeviceSpaceIdentity> {
    let identityId = state.deviceIdentityIds.get(nodeId)?;
    let role = state.roles.get(identityId)?;
    let mut capabilities = role.capabilities.iter().cloned().collect::<Vec<_>>();
    capabilities.sort();
    Some(RuntimeDeviceSpaceIdentity {
        displayName: role.displayName.clone(),
        capabilities,
    })
}

/// Computes one connection status from both endpoint reachability and versions.
fn runtimeDeviceSpaceConnectionState(
    first: &RuntimeDeviceSpaceDevice,
    second: &RuntimeDeviceSpaceDevice,
    directlyOnline: Option<bool>,
) -> (RuntimeDeviceSpaceConnectionStatus, String) {
    let firstProtocol = first.protocolVersion;
    let secondProtocol = second.protocolVersion;
    let versionsMismatch = matches!((firstProtocol, secondProtocol),
        (Some(first), Some(second)) if first != second);
    let (status, reason) = if versionsMismatch {
        (RuntimeDeviceSpaceConnectionStatus::VersionMismatch, PeerProtocol::MISMATCH)
    } else if !first.online || !second.online || directlyOnline == Some(false) {
        (RuntimeDeviceSpaceConnectionStatus::Offline, "LINK_OFFLINE")
    } else if firstProtocol.is_none() || secondProtocol.is_none() {
        (RuntimeDeviceSpaceConnectionStatus::Unknown, PeerProtocol::UPGRADE_REQUIRED)
    } else if directlyOnline.is_none() {
        (RuntimeDeviceSpaceConnectionStatus::Announced, "LINK_ANNOUNCED")
    } else {
        (RuntimeDeviceSpaceConnectionStatus::Online, "LINK_HEALTHY")
    };
    (status, reason.to_string())
}

/// Maps paired devices to online states using Peer Links.
#[allow(non_snake_case)]
fn pairedDeviceStatusesFromState(
    pairedDevices: BTreeMap<String, RuntimePairedDevice>,
    activePeerNodeIds: BTreeSet<String>,
) -> BTreeMap<String, RuntimePairedDeviceStatus> {
    pairedDevices
        .into_keys()
        .map(|deviceId| {
            let status = if activePeerNodeIds.contains(&deviceId) {
                RuntimePairedDeviceStatus::Online
            } else {
                RuntimePairedDeviceStatus::Offline
            };
            (deviceId, status)
        })
        .collect()
}

/// 只允许当前 Space 加上已鉴权的一个节点；保留原有身份、成员与版本校验。
fn validateSpaceJoin(current: &CoreSpace, peerNodeId: &str, proposal: &CoreSpace) -> Result<(), String> {
    let mut expected = current.members.iter().cloned().collect::<BTreeSet<_>>();
    let isNewMember = expected.insert(peerNodeId.to_string());
    let proposed = proposal.members.iter().cloned().collect::<BTreeSet<_>>();
    if proposed != expected || proposed.len() != proposal.members.len() {
        return Err("join proposal members must equal the current Space plus the authenticated device".into());
    }
    if proposal.spaceId != current.spaceId || proposal.spaceName != current.spaceName {
        return Err("join proposal must preserve the server Space identity".into());
    }
    let revision = if isNewMember {
        current.spaceRevision.checked_add(1).ok_or("Space revision overflow during join")?
    } else { current.spaceRevision };
    if proposal.spaceRevision != revision {
        return Err("join proposal has an invalid Space revision".into());
    }
    Ok(())
}

/// Uses map's existing weak target and automatic upstream unsubscription.
/// The map closure owns the stop sender; removing its last subscriber drops
/// the sender even while the worker still owns and updates the source state.
fn spaceOverviewSubscription<T>(source: &StateFlow<T>, stop: oneshot::Sender<()>) -> StateFlow<T>
where
    T: Clone + PartialEq + Send + Sync + 'static,
{
    source.map(move |snapshot| {
        let _keepWorkerAlive = &stop;
        snapshot
    })
}

/// Retains a specific failure code only when every attempted address agrees.
fn qrPairingFailureCode<'a>(mut codes: impl Iterator<Item = &'a str>) -> &'static str {
    match codes.next() {
        Some("PAIRING_TIMEOUT" | "PEER_CONNECT_TIMEOUT")
            if codes.all(|code| matches!(code, "PAIRING_TIMEOUT" | "PEER_CONNECT_TIMEOUT")) =>
        {
            "PAIRING_TIMEOUT"
        }
        Some("PEER_ALREADY_PAIRED") if codes.all(|code| code == "PEER_ALREADY_PAIRED") => {
            "PEER_ALREADY_PAIRED"
        }
        _ => "PEER_PAIRING_FAILED",
    }
}

#[cfg(test)]
mod qr_pairing_failure_tests {
    use super::qrPairingFailureCode;

    #[test]
    fn preserves_already_paired_when_all_addresses_agree() {
        assert_eq!(qrPairingFailureCode(["PEER_ALREADY_PAIRED"].into_iter()), "PEER_ALREADY_PAIRED");
        assert_eq!(qrPairingFailureCode(["PEER_ALREADY_PAIRED"; 4].into_iter()), "PEER_ALREADY_PAIRED");
    }

    #[test]
    fn retains_timeout_classification() {
        assert_eq!(qrPairingFailureCode(["PAIRING_TIMEOUT"].into_iter()), "PAIRING_TIMEOUT");
        assert_eq!(qrPairingFailureCode(["PAIRING_TIMEOUT", "PEER_CONNECT_TIMEOUT"].into_iter()), "PAIRING_TIMEOUT");
    }

    #[test]
    fn leaves_mixed_or_empty_failures_generic() {
        assert_eq!(qrPairingFailureCode(std::iter::empty()), "PEER_PAIRING_FAILED");
        for codes in [
            ["PAIRING_TIMEOUT", "PEER_ALREADY_PAIRED"],
            ["PEER_ALREADY_PAIRED", "PAIRING_TIMEOUT"],
            ["PEER_ALREADY_PAIRED", "PEER_CHANNEL_EXISTS"],
            ["PEER_ALREADY_PAIRED", "PEER_CONNECT_FAILED"],
            ["PAIRING_TIMEOUT", "PEER_CONNECT_FAILED"],
            ["PEER_CONNECT_FAILED", "PAIRING_TIMEOUT"],
        ] {
            assert_eq!(qrPairingFailureCode(codes.into_iter()), "PEER_PAIRING_FAILED");
        }
    }
}

#[cfg(test)]
mod device_space_facade_tests {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/device_space/facade_state.rs"));
}

#[async_trait::async_trait(?Send)]
impl crate::NodeSpaceService::NodeSpaceContext for RuntimeRemoteLinkService {
    fn storage(&self) -> Arc<dyn operit_host_api::RuntimeStorageHost> { self.localRuntime.runtimeStorageHost() }
    fn spaceStore(&self) -> &CoreSpaceStore { &self.spaceStore }
    fn networkControlStore(&self) -> &NetworkControlStore { &self.networkControlStore }
    fn peers(&self) -> Result<Arc<dyn crate::RuntimePeerService::RuntimePeerService>, String> {
        Ok(self.nodeServices()?.peers())
    }
    fn localNodeId(&self) -> String { self.nodeRouter.localNodeId() }
    fn nodeIsReachable(&self, node: &str) -> Result<bool, String> { self.nodeRouter.nodeIsReachable(node) }
    async fn callNode(&self, node: String, request: CoreCallRequest) -> operit_link::CoreCallResponse {
        let response = self.nodeRouter.callNode(node, request).await;
        if let Err(error) = &response.result {
            crate::SpacePersistenceSyncService::recordSyncTransportError(error);
        }
        response
    }
    async fn afterJoined(&self, _peer: String) -> Result<(), String> {
        self.persistenceSyncService().scheduleSynchronization("space_joined")
    }
}
