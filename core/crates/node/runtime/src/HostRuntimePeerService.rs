//! 生产节点通信：唯一的配对/鉴权入口，所有 I/O 委托 PeerLink 和 Host。
//! 未鉴权只接受 hello/authorize；已鉴权 Call/Watch/Push 交给 Router。
use crate::{
    NodeServices::*,
    PeerRouter::PeerRouter,
    PeerStateStore::{PeerStateStore, QrJoinConsent, StoredInbound, StoredOutbound, PAIRING_SERVICE_VERSION},
    RuntimePeerService::RuntimePeerService,
};
use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD as BASE64, Engine};
use operit_host_api::{HostManager::HostManager, TimeUtils::currentTimeMillis};
use operit_link::*;
use operit_peer_link::{HostPeerLink, PeerConnection, PeerLink, PeerListener, PeerMessage};
use operit_peer_link::relay_protocol::{self as relay_wire, RelayEnrollment, RelayInvitation};
use operit_util::RuntimeStorageLayout::*;
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, BTreeSet}, sync::{Arc, Mutex, Weak}};
use tokio::sync::{broadcast, Mutex as AsyncMutex};
#[path = "peer/crypto.rs"] mod crypto;
use crypto::{Channel, MultiplexedChannel, error};
#[path = "peer/heartbeat.rs"] mod heartbeat;
#[path = "peer/dispatch.rs"] mod dispatch;
#[path = "peer/space_client.rs"] mod space_client;
#[path = "peer/availability.rs"] mod availability;
#[path = "peer/discovery.rs"] mod discovery;
#[cfg(feature = "peer-directory")]
#[path = "peer/directory.rs"] mod directory;
#[path = "peer/mesh.rs"] mod mesh;
#[path = "peer/pairing_throttle.rs"] mod pairing_throttle;
#[path = "peer/ice_qr.rs"] pub(crate) mod ice_qr;
#[cfg(test)]
#[path = "peer/relay_tests.rs"] mod relay_tests;
use pairing_throttle::{pairingSource, PairingThrottle};
const HANDSHAKE: &str = "$peer.pairing";

/// Pairing handshake protocol. Version 2 replaces the old
/// `HMAC(root, id||code)` confirmation, which an active man in the middle could
/// verify offline, with a SPAKE2 exchange keyed by the six-digit code. Stored
/// session credentials stay version 1: only new pairings negotiate this.
const PAIRING_PROTOCOL_VERSION: u32 = 2;
/// Rejects a pairing whose peer still speaks the offline-verifiable protocol.
const PAIRING_PROTOCOL_UPGRADE_REQUIRED: &str =
    "Both devices must run a version with the SPAKE2 pairing protocol";
/// Confirmation guesses allowed for one pending pairing.
const PAIRING_MAX_ATTEMPTS: u8 = 5;

const PAIRING_LIFETIME_MS: i64 = 300_000;
/// Establishing one authenticated connection is bounded here rather than by the
/// caller, so a dial to an unreachable peer becomes an error for every business
/// call, watch and push instead of holding whoever asked for it.
const CONNECT_DEADLINE_MS: u64 = 30_000;
/// Resolves the pairing carrier when the caller left it open: an explicit URL
/// scheme implies its carrier, a bare `ip:port` is classified by one throwaway
/// probe connection (see `operit_peer_link::detectTransport`).
async fn resolvePairingTransport(
    host: &std::sync::Arc<operit_host_api::HostManager::HostManager>,
    address: &str,
) -> Result<PeerTransport, String> {
    if let Some((scheme, _)) = address.split_once("://") {
        return match scheme {
            // TLS is selected by the URL passed to the Host, not a separate carrier.
            "http" | "https" => Ok(PeerTransport::Http),
            "ws" | "wss" => Ok(PeerTransport::WebSocket),
            "tcp" => Ok(PeerTransport::Tcp),
            "relay+ws" | "relay+wss" => Ok(PeerTransport::Relay),
            other => Err(format!("unsupported link address scheme: {other}")),
        };
    }
    let socket = address.split('/').next().unwrap_or(address);
    operit_peer_link::detectTransport(host.clone(), socket).await
}

/// Upgrades a bare socket address to the carrier's URL form; explicit URLs and
/// non-network carriers (serial, bluetooth) pass through unchanged.
fn pairingAddressFor(address: &str, transport: PeerTransport) -> String {
    if address.contains("://") {
        return address.to_string();
    }
    match transport {
        PeerTransport::Http => format!("http://{address}/link"),
        PeerTransport::WebSocket => format!("ws://{address}/link"),
        _ => address.to_string(),
    }
}

/// One operator-supplied dial address in its stored endpoint form.
struct OperatorEndpoint {
    rendered: String,
    /// A scheme implies its carrier; a bare `host:port` keeps the record's.
    transport: Option<PeerTransport>,
}

/// Parses an operator-supplied network endpoint, preserving its scheme, host, port, and path.
fn parseOperatorEndpoint(input: &str) -> Result<OperatorEndpoint, CoreLinkError> {
    let value = input.trim();
    if value.is_empty() {
        return Err(error("Endpoint address is empty"));
    }
    if value.starts_with("relay+") {
        operit_peer_link::relay_protocol::parse_endpoint(value).map_err(error)?;
        return Ok(OperatorEndpoint { rendered: value.into(), transport: Some(PeerTransport::Relay) });
    }
    if let Some((scheme, rest)) = value.split_once("://") {
        let transport = match scheme {
            "http" | "https" => PeerTransport::Http,
            "ws" | "wss" => PeerTransport::WebSocket,
            "tcp" => PeerTransport::Tcp,
            other => return Err(error(&format!("Unsupported endpoint scheme '{other}': use ws://, wss://, http://, https:// or tcp://"))),
        };
        if transport == PeerTransport::Tcp {
            // Bare-carrier endpoints carry no path; the authority is the address.
            let (host, port) = splitEndpointHostPort(rest)?;
            return Ok(OperatorEndpoint { rendered: format!("tcp://{host}:{port}"), transport: Some(transport) });
        }
        let (authority, path) = match rest.split_once('/') {
            Some((authority, path)) => (authority, format!("/{path}")),
            None => (rest, "/link".to_string()),
        };
        let (host, port) = splitEndpointHostPort(authority)?;
        return Ok(OperatorEndpoint {
            rendered: format!("{scheme}://{host}:{port}{path}"),
            transport: Some(transport),
        });
    }
    let (host, port) = splitEndpointHostPort(value)?;
    Ok(OperatorEndpoint { rendered: format!("{host}:{port}"), transport: None })
}

/// Splits one `host:port` authority, keeping bracketed IPv6 hosts verbatim.
fn splitEndpointHostPort(authority: &str) -> Result<(String, u16), CoreLinkError> {
    if let Some(rest) = authority.strip_prefix('[') {
        let (host, rest) = rest.split_once(']')
            .ok_or_else(|| error("Endpoint host is missing a closing bracket"))?;
        let port = rest.strip_prefix(':').ok_or_else(|| error("Endpoint port is missing"))?;
        return Ok((format!("[{host}]"), parseEndpointPort(port)?));
    }
    let (host, port) = authority.rsplit_once(':')
        .ok_or_else(|| error("Endpoint port is missing: use host:port"))?;
    if host.is_empty() {
        return Err(error("Endpoint host is missing"));
    }
    Ok((host.to_string(), parseEndpointPort(port)?))
}

/// Parses a positive port number for an operator-supplied endpoint.
fn parseEndpointPort(port: &str) -> Result<u16, CoreLinkError> {
    let port = port.parse::<u16>().map_err(|_| error("Endpoint port is not a valid port number"))?;
    if port == 0 { return Err(error("Endpoint port must be positive")); }
    Ok(port)
}

#[cfg(test)]
mod pairing_transport_tests {
    use super::*;

    /// Explicit URLs must work on client-only hosts and keep their TLS scheme,
    /// default/custom port, proxy path and query for pairing and later redials.
    #[tokio::test]
    async fn explicit_urls_select_carrier_without_probing_or_rewriting() {
        let host = Arc::new(HostManager::default());
        for (address, expected) in [
            ("http://peer.local:37195/link", PeerTransport::Http),
            ("https://peer.example/link", PeerTransport::Http),
            ("https://peer.example:8443/operit/link?device=remote", PeerTransport::Http),
            ("https://[fd00::1]:8443/link", PeerTransport::Http),
            ("ws://peer.local:37195/link", PeerTransport::WebSocket),
            ("wss://peer.example/link", PeerTransport::WebSocket),
            ("wss://peer.example:8443/operit/link?device=remote", PeerTransport::WebSocket),
            ("wss://[fd00::1]:8443/link", PeerTransport::WebSocket),
            ("tcp://peer.local:37195", PeerTransport::Tcp),
        ] {
            let transport = resolvePairingTransport(&host, address).await.unwrap();
            assert_eq!(transport, expected, "{address}");
            assert_eq!(pairingAddressFor(address, transport), address);
        }
    }

    #[tokio::test]
    async fn unsupported_url_scheme_is_rejected_without_probing() {
        let host = Arc::new(HostManager::default());
        assert_eq!(
            resolvePairingTransport(&host, "ftp://peer.example/link").await.unwrap_err(),
            "unsupported link address scheme: ftp",
        );
    }
}

/// Last transport/session failure only; no credentials or message contents.
pub fn peerSessionDiagnostic() -> Option<String> { crypto::diagnostic() }

#[derive(Clone, Serialize, Deserialize)]
struct Pending {
    version: u32, id: String, clientDeviceId: String, peerNodeId: String,
    endpoint: String, transport: PeerTransport, info: LinkDeviceInfo,
    root: Vec<u8>, expires: i64, attempts: u8,
    #[serde(default)] confirmationCode: Option<String>,
    #[serde(default)] qrJoinConsent: Option<QrJoinConsent>,
    #[serde(default)] invitationId: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    relayInvitation: Option<RelayInvitation>,
}
#[derive(Clone)]
struct PairingInvitation {
    id: String,
    secret: String,
    consent: QrJoinConsent,
    relayEnrollment: Option<RelayEnrollment>,
}
#[derive(Serialize, Deserialize)]
struct Hello {
    #[serde(default)] protocol: Option<crate::PeerProtocol::PeerProtocol>,
    #[serde(default)] maxFrameBytes: usize,
    version: u32, nodeId: String, expectedNodeId: String, info: LinkDeviceInfo,
    public: Vec<u8>, purpose: String, sessionId: String,
    duplex: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")] invitationId: Option<String>,
    /// Pairing handshake protocol. Version 2 requires SPAKE2 confirmation;
    /// older peers omit it and may not create new pairings.
    #[serde(default, skip_serializing_if = "Option::is_none")] pairingProtocol: Option<u32>,
}
#[derive(Serialize, Deserialize)]
struct HelloReply {
    transcript: crypto::Transcript, info: LinkDeviceInfo, duplex: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")] pairingProtocol: Option<u32>,
}
#[derive(Serialize, Deserialize)]
struct Authorization {
    keyProof: Vec<u8>,
    /// SPAKE2 message for a `finish` handshake. It is only processed after the
    /// sender proved knowledge of the pairing root, so unauthenticated traffic
    /// cannot make this device derive a PAKE key.
    #[serde(default, skip_serializing_if = "Option::is_none")] spake: Option<Vec<u8>>,
}
#[derive(Serialize, Deserialize)]
struct Authorized {
    proof: Vec<u8>,
    pairingId: String,
    /// SPAKE2 message for the receiver side of a `finish` handshake.
    #[serde(default, skip_serializing_if = "Option::is_none")] spake: Option<Vec<u8>>,
    /// Proof that the receiver derived the same code-authenticated secret.
    #[serde(default, skip_serializing_if = "Option::is_none")] spakeProof: Option<Vec<u8>>,
}

/// Resource policy chosen by the embedding app, independent of OS/transport.
#[derive(Clone, Copy)]
pub struct PeerRuntimeLimits {
    pub incomingSessions: usize,
    pub pendingPairings: usize,
    pub concurrentProbes: usize,
    /// Bounds logical payloads assembled by Space projection callers.
    pub maxMessageBytes: usize,
    /// Bounds physical encoded frames negotiated by the authenticated session.
    pub maxFrameBytes: usize,
    /// Bounds all persistent channels, including connections currently authenticating.
    pub maxConnections: usize,
    /// Bounds automatic Space channels and their pending receiver-issued grants.
    pub automaticConnections: usize,
}
impl Default for PeerRuntimeLimits {
    /// Allow a logical synchronization page to span multiple authenticated transport frames.
    fn default() -> Self {
        Self { incomingSessions: 64, pendingPairings: 32, concurrentProbes: 4,
            maxMessageBytes: operit_store::SyncOperationStore::DEFAULT_SYNC_PAGE_BYTES,
            maxFrameBytes: operit_peer_link::DEFAULT_MAX_PEER_MESSAGE_BYTES,
            maxConnections: 32, automaticConnections: 4 }
    }
}
impl PeerRuntimeLimits {
    pub fn constrained() -> Self { Self { incomingSessions: 2, pendingPairings: 2, concurrentProbes: 1, maxMessageBytes: 8 * 1024, maxFrameBytes: 8 * 1024, maxConnections: 2, automaticConnections: 1 } }
}

/// One locally observed protocol rejection while automatic dialing is paused.
#[derive(Clone)]
struct ProtocolFailure {
    failure: CoreLinkError,
    retryAt: u64,
    consecutive: u32,
}

struct State {
    limits: PeerRuntimeLimits,
    #[cfg(feature = "peer-directory")]
    directoryStart: directory::StartDirectory,
    host: Arc<HostManager>,
    link: Arc<dyn PeerLink>,
    store: PeerStateStore,
    nodeId: String,
    info: LinkDeviceInfo,
    router: Weak<dyn PeerRouter>,
    listeners: AsyncMutex<BTreeMap<PeerTransport, Arc<dyn PeerListener>>>,
    connections: arc_swap::ArcSwap<BTreeMap<String, Vec<Weak<dyn PeerConnection>>>>,
    channels: arc_swap::ArcSwap<BTreeMap<String, Weak<MultiplexedChannel>>>,
    advertisements: arc_swap::ArcSwap<Vec<Box<dyn operit_host_api::ServiceDiscovery::DiscoveryAdvertisement>>>,
    slots: Arc<tokio::sync::Semaphore>,
    connectionSlots: Arc<tokio::sync::Semaphore>,
    automaticSlots: Arc<tokio::sync::Semaphore>,
    mesh: arc_swap::ArcSwap<mesh::MeshState>,
    active: arc_swap::ArcSwap<BTreeSet<String>>, changes: broadcast::Sender<()>,
    reconnect: Arc<tokio::sync::Notify>,
    availability: arc_swap::ArcSwapOption<availability::AvailabilityWorker>,
    discovery: discovery::DiscoveryState,
    lifecycle: AsyncMutex<()>,
    enrollment: AsyncMutex<()>,
    connectLocks: arc_swap::ArcSwap<BTreeMap<String, Weak<AsyncMutex<()>>>>,
    /// Local protocol rejections pause dialing without persisting a Space policy change.
    protocolFailures: arc_swap::ArcSwap<BTreeMap<String, ProtocolFailure>>,
    /// Cross-session budgets for unauthenticated pairing work.
    pairingThrottle: AsyncMutex<PairingThrottle>,
    invitation: arc_swap::ArcSwapOption<PairingInvitation>,
    iceQr: AsyncMutex<Option<Arc<ice_qr::Exchange>>>,
    /// 本节点的配对/撤销持久化操作串行化，不持锁执行网络 I/O。
    mutation: Mutex<()>,
}
#[derive(Clone)]
pub struct HostRuntimePeerService { state: Arc<State> }
impl HostRuntimePeerService {
    async fn timeout<F: std::future::Future>(&self, duration: std::time::Duration, operation: F) -> operit_host_api::HostResult<F::Output> {
        let scheduler = self.state.host.hostRuntimeTaskSchedulerHost.as_deref()
            .ok_or_else(|| operit_host_api::HostError::new("Host scheduler is not installed"))?;
        crate::host_time::withScheduler(scheduler, duration, operation).await
    }

    /// Creates shared peer services and starts availability checks on the supplied Host scheduler.
    pub fn new<R>(
        host: Arc<HostManager>,
        router: &Arc<R>,
        info: LinkDeviceInfo,
    ) -> Result<Arc<Self>, String>
    where
        R: PeerRouter + 'static,
    {
        Self::newWithLimits(host, router, info, PeerRuntimeLimits::default())
    }
    pub fn newWithLimits<R: PeerRouter + 'static>(
        host: Arc<HostManager>, router: &Arc<R>, info: LinkDeviceInfo, limits: PeerRuntimeLimits,
    ) -> Result<Arc<Self>, String> {
        let link = Arc::new(HostPeerLink::withMaxMessageBytes(limits.maxFrameBytes)?);
        Self::newWithDirectory(host, router, info, limits, #[cfg(feature = "peer-directory")] directory::startServer, link)
    }

    /// Creates a receiver that browses/registers with directories but does not
    /// host one. Its Host need not provide an HTTP server implementation.
    pub fn newEndpointWithLimits<R: PeerRouter + 'static>(
        host: Arc<HostManager>, router: &Arc<R>, info: LinkDeviceInfo, limits: PeerRuntimeLimits,
    ) -> Result<Arc<Self>, String> {
        let link = Arc::new(HostPeerLink::withMaxMessageBytes(limits.maxFrameBytes)?);
        Self::newEndpointWithLink(host, router, info, limits, link)
    }

    /// Selects Host carriers at product composition; pairing and Space stay shared.
    /// The supplied Link must enforce limits.maxFrameBytes on physical frames.
    pub fn newEndpointWithLink<R: PeerRouter + 'static>(
        host: Arc<HostManager>, router: &Arc<R>, info: LinkDeviceInfo, limits: PeerRuntimeLimits,
        link: Arc<dyn PeerLink>,
    ) -> Result<Arc<Self>, String> {
        Self::newWithDirectory(host, router, info, limits, #[cfg(feature = "peer-directory")] directory::startEndpoint, link)
    }

    fn newWithDirectory<R: PeerRouter + 'static>(
        host: Arc<HostManager>, router: &Arc<R>, info: LinkDeviceInfo, limits: PeerRuntimeLimits,
        #[cfg(feature = "peer-directory")] directoryStart: directory::StartDirectory,
        link: Arc<dyn PeerLink>,
    ) -> Result<Arc<Self>, String> {
        if limits.incomingSessions == 0 || limits.pendingPairings == 0 || limits.concurrentProbes == 0
            || limits.maxConnections == 0 || limits.automaticConnections > limits.maxConnections {
            return Err("Peer runtime limits must be positive".into());
        }
        // Validate even when the product supplies its own carrier implementation.
        let _ = HostPeerLink::withMaxMessageBytes(limits.maxFrameBytes)?;
        let storage = host
            .runtimeStorageHost
            .clone()
            .ok_or("Runtime storage Host is not installed")?;
        let service = Arc::new(Self {
            state: Arc::new(State {
                limits,
                #[cfg(feature = "peer-directory")]
                directoryStart,
                host,
                link,
                store: PeerStateStore::new(storage),
                nodeId: router.localNodeId(),
                info,
                router: Arc::downgrade(&(router.clone() as Arc<dyn PeerRouter>)),
                listeners: AsyncMutex::new(BTreeMap::new()),
                connections: Default::default(),
                channels: Default::default(),
                advertisements: Default::default(),
                slots: Arc::new(tokio::sync::Semaphore::new(limits.incomingSessions)),
                connectionSlots: Arc::new(tokio::sync::Semaphore::new(limits.maxConnections)),
                automaticSlots: Arc::new(tokio::sync::Semaphore::new(limits.automaticConnections)),
                mesh: Default::default(),
                active: Default::default(),
                changes: broadcast::channel(32).0,
                availability: Default::default(),
                reconnect: Arc::default(),
                discovery: discovery::DiscoveryState::default(),
                lifecycle: AsyncMutex::new(()),
                enrollment: AsyncMutex::new(()),
                connectLocks: Default::default(),
                protocolFailures: Default::default(),
                pairingThrottle: AsyncMutex::new(PairingThrottle::default()),
                invitation: Default::default(),
                iceQr: AsyncMutex::new(None),
                mutation: Mutex::new(()),
            }),
        });
        service.startAvailabilityWorker().map_err(|error| error.to_string())?;
        operit_util::AppLogger::AppLogger::i("RuntimePeerService", &format!(
            "Peer runtime initialized local={:?} platform={:?} protocol=v{}",
            service.state.nodeId, service.state.info.platform, crate::PeerProtocol::VERSION));
        Ok(service)
    }

    /// Checks the known identity and the handshake result before creating a pairing transaction.
    async fn startPairingWithInvitation(&self, target: PeerEndpoint, transport: Option<PeerTransport>, invitationId: Option<&str>, relay: Option<RelayInvitation>) -> Result<PendingPairing, CoreLinkError> {
        let _connection = self.reserveConnection()?;
        operit_util::AppLogger::AppLogger::i("RuntimePeerService", &format!(
            "pairing.start local={:?} target={:?} transport={transport:?} qr={} protocol=v{}",
            self.state.nodeId, target.nodeId, invitationId.is_some(), crate::PeerProtocol::VERSION));
        if !target.nodeId.is_empty() && relay.is_none() {
            let _guard = self.state.mutation.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            self.ensureDeviceUnpaired(&target.nodeId)?;
        }
        // A bare `ip:port` input pairs without a user-picked carrier: classify
        // the endpoint once, then normalize the address for the winner so the
        // pending record stores the same endpoint a later reconnect would dial.
        let transport = match transport {
            Some(transport) => transport,
            None => self.timeout(std::time::Duration::from_secs(10),
                resolvePairingTransport(&self.state.host, &target.address)).await
                .map_err(|_| CoreLinkError::new("PAIRING_TIMEOUT", "Pairing transport detection timed out"))?
                .map_err(error)?,
        };
        let mut endpoints = vec![(pairingAddressFor(&target.address, transport), transport)];
        if relay.is_none() && !target.nodeId.is_empty() && isDiscoverableTransport(transport) {
            for endpoint in self.discoveredPeerEndpoints(&target.nodeId) {
                if !endpoints.contains(&endpoint) { endpoints.push(endpoint); }
            }
        }
        let mut retries = 0;
        let ((_, id, info, root, node), raw, address, transport) = loop {
            let attempt = self.tryPeerEndpointsWithInvitation(&target.nodeId, &endpoints, relay.as_ref(), |raw| {
                self.handshake(raw, "start", "", None, None, invitationId)
            });
            let result = self.timeout(std::time::Duration::from_millis(CONNECT_DEADLINE_MS), attempt).await
                .map_err(|_| CoreLinkError::new("PAIRING_TIMEOUT", "Pairing candidates timed out"))?;
            match result {
                Ok(value) => break value,
                // Opening a UART can reset the receiver. Preserve its boot-window retries.
                Err(_) if transport == PeerTransport::Serial && retries < 2 => retries += 1,
                Err(failure) => return Err(failure),
            }
        };
        raw.close().await;
        self.savePendingOutbound(id, node, info, root, address, transport, invitationId, relay)
    }

    /// Records an authenticated start handshake for the shared PAKE confirmation.
    fn savePendingOutbound(&self, id: String, node: String, info: LinkDeviceInfo, root: Vec<u8>,
        address: String, transport: PeerTransport, invitationId: Option<&str>, relayInvitation: Option<RelayInvitation>) -> Result<PendingPairing, CoreLinkError> {
        {
            let _guard = self.state.mutation.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if relayInvitation.is_none() { self.ensureDeviceUnpaired(&node)?; }
            self.state
                .store
                .putPending(
                    RUNTIME_LINK_ACCESS_PENDING_OUTBOUND_PAIRINGS_PATH,
                    &id,
                    &Pending {
                        version: PAIRING_SERVICE_VERSION,
                        id: id.clone(),
                        clientDeviceId: self.state.nodeId.clone(),
                        peerNodeId: node.clone(),
                        endpoint: address,
                        transport,
                        info: info.clone(),
                        root,
                        expires: currentTimeMillis() + PAIRING_LIFETIME_MS,
                        attempts: 0,
                        confirmationCode: None,
                        qrJoinConsent: None,
                        invitationId: invitationId.map(str::to_owned),
                        relayInvitation,
                    },
                    currentTimeMillis(),
                    self.state.limits.pendingPairings,
                )
                .map_err(error)?;
        }
        self.changed(); Ok(PendingPairing { pairingId: id, peerNodeId: node, displayName: info.displayName() })
    }
    fn router(&self) -> Result<Arc<dyn PeerRouter>, CoreLinkError> {
        self.state.router.upgrade().ok_or_else(|| CoreLinkError::new("PEER_ROUTER_CLOSED", "Peer router was released"))
    }

    /// Shares one asynchronous dial gate per destination, retiring unused entries on insertion.
    fn connectionLock(&self, key: &str) -> Arc<AsyncMutex<()>> {
        let gates = &self.state.connectLocks;
        let candidate = Arc::new(AsyncMutex::new(()));
        loop {
            let current = gates.load_full();
            if let Some(gate) = current.get(key).and_then(Weak::upgrade) { return gate; }
            let mut next = (*current).clone();
            next.retain(|_, gate| gate.strong_count() != 0);
            next.insert(key.to_owned(), Arc::downgrade(&candidate));
            if Arc::ptr_eq(&current, &gates.compare_and_swap(&current, Arc::new(next))) {
                return candidate;
            }
        }
    }

    fn issuePairingInvitation(&self, spaceId: &str, relayEnrollment: Option<RelayEnrollment>) -> Result<(String, String), CoreLinkError> {
        let _mutation = self.state.mutation.lock().unwrap_or_else(|p| p.into_inner());
        let id = uuid::Uuid::new_v4().to_string();
        let secret = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(crypto::random()?);
        let consent = QrJoinConsent { spaceId: spaceId.into(), expiresAt: currentTimeMillis() + PAIRING_LIFETIME_MS };
        self.state.invitation.store(Some(Arc::new(PairingInvitation {
            id: id.clone(), secret: secret.clone(), consent, relayEnrollment,
        })));
        Ok((id, secret))
    }

    async fn relayEnrollment(&self, config: &relay_wire::RelayConfig) -> Result<Option<RelayEnrollment>, CoreLinkError> {
        self.timeout(std::time::Duration::from_secs(8),
            operit_peer_link::relay::enrollment(&self.state.host, config)).await
            .map_err(|_| CoreLinkError::new("RELAY_UNAVAILABLE", "Relay enrollment timed out"))?
            .map_err(|_| CoreLinkError::new("RELAY_UNAVAILABLE", "Relay enrollment is unavailable"))
    }

    fn validateRelayInvitationTarget(&self, endpoint: &str, invitation: &RelayInvitation) -> Result<(), CoreLinkError> {
        let (server, _) = relay_wire::parse_endpoint(endpoint).map_err(error)?;
        if let Some(existing) = self.state.store.relayConfig().map_err(error)? {
            if existing.server != server || existing.group().map_err(error)? != invitation.group {
                return Err(CoreLinkError::new("RELAY_ENROLLMENT_CONFLICT", "This device already uses a different relay group"));
            }
        }
        Ok(())
    }

    /// Checks that the authenticated reply names the exact scanned relay group.
    fn validatePairingRelay(&self, pending: &Pending, enrollment: &RelayEnrollment) -> Result<(), CoreLinkError> {
        enrollment.validate().map_err(error)?;
        let (server, _) = relay_wire::parse_endpoint(&pending.endpoint).map_err(error)?;
        let invitation = pending.relayInvitation.as_ref().ok_or_else(|| error("Missing relay invitation"))?;
        if enrollment.server != server || relay_wire::digest("discovery-group", &enrollment.discoveryToken) != invitation.group {
            return Err(error("Relay enrollment does not match the pairing invitation"));
        }
        Ok(())
    }

    async fn saveRelayEnrollment(&self, enrollment: RelayEnrollment) -> Result<(), CoreLinkError> {
        let _lifecycle = self.state.lifecycle.lock().await;
        let group = relay_wire::digest("discovery-group", &enrollment.discoveryToken);
        if let Some(existing) = self.state.store.relayConfig().map_err(error)? {
            if existing.server == enrollment.server && existing.group().map_err(error)? == group {
                return Ok(());
            }
            return Err(CoreLinkError::new("RELAY_ENROLLMENT_CONFLICT", "This device already uses a different relay group"));
        }
        let config = relay_wire::RelayConfig {
            server: enrollment.server,
            accessToken: enrollment.accessToken,
            discoveryToken: enrollment.discoveryToken,
            receiverKey: relay_wire::digest("receiver-key", &BASE64.encode(crypto::random()?)),
        };
        self.state.store.saveRelayConfig(&Some(config)).map_err(error)
    }

    /// Starts a saved listener, including after a transient registration failure.
    async fn ensureSavedRelayReceiver(&self) -> Result<(), CoreLinkError> {
        let _lifecycle = self.state.lifecycle.lock().await;
        if let Some(config) = self.state.store.relayConfig().map_err(error)? {
            self.startRelayReceiver(&config).await?;
        }
        Ok(())
    }
    fn changed(&self) { let _ = self.state.changes.send(()); }
    fn track(&self, node: &str, raw: &Arc<dyn PeerConnection>) {
        self.state.connections.rcu(|current| {
            let mut connections = (**current).clone();
            let list = connections.entry(node.into()).or_default();
            list.retain(|c| c.strong_count() != 0);
            list.push(Arc::downgrade(raw));
            connections
        });
    }
    /// Loads one owned confirmation transaction without copying it into callers.
    fn pending(&self, inbound: bool, id: &str) -> Result<Box<Pending>, CoreLinkError> {
        let path = if inbound { RUNTIME_LINK_ACCESS_PENDING_PAIRINGS_PATH } else { RUNTIME_LINK_ACCESS_PENDING_OUTBOUND_PAIRINGS_PATH };
        let p = self.pendingRecords(path)?.remove(id)
            .ok_or_else(|| CoreLinkError::new("PAIRING_NOT_FOUND", "PAIRING_NOT_FOUND"))?;
        if p.expires <= currentTimeMillis() { self.state.store.deleteRecord(path, id).map_err(error)?; return Err(CoreLinkError::new("PAIRING_EXPIRED", "PAIRING_EXPIRED")); }
        Ok(Box::new(p))
    }
    fn inboundCredential(&self, sessionId: &str) -> Result<Option<StoredInbound>, CoreLinkError> {
        self.state.store.record(RUNTIME_LINK_ACCESS_INBOUND_SESSIONS_PATH, sessionId).map_err(error)
    }
    fn pendingRecords(&self, path: &str) -> Result<BTreeMap<String, Pending>, CoreLinkError> {
        self.state.store.versionedRecords(path, PAIRING_SERVICE_VERSION).map_err(error)
    }

    fn outbound(&self, node: &str) -> Result<StoredOutbound, CoreLinkError> {
        self.state.store.records::<StoredOutbound>(RUNTIME_LINK_ACCESS_OUTBOUND_SESSIONS_PATH).map_err(error)?
            .into_values().find(|c| c.peerNodeId == node && c.pairingServiceVersion == PAIRING_SERVICE_VERSION)
            .ok_or_else(|| CoreLinkError::new("PEER_OUTBOUND_NOT_AUTHORIZED", "No current outbound authorization for node"))
    }
    /// Rejects an existing device authorization in either pairing direction.
    fn ensureDeviceUnpaired(&self, peerNodeId: &str) -> Result<(), CoreLinkError> {
        if self.state.store.pairedPeers(&self.state.nodeId).map_err(error)?.iter().any(|peer| peer.nodeId == peerNodeId) {
            return Err(CoreLinkError::new("PEER_ALREADY_PAIRED", "Device is already paired"));
        }
        Ok(())
    }
    fn requireCurrentPairing(&self, node: &str) -> Result<(), CoreLinkError> {
        if !self.hasPairing(node, PairingDirection::Either)? {
            return Err(CoreLinkError::new("PEER_NOT_AUTHORIZED", "A current direct pairing is required"));
        }
        Ok(())
    }

    /// Provisions existing paired devices while they still share an authenticated link.
    async fn enrollRelayFromPairedPeer(&self) -> Result<(), CoreLinkError> {
        if self.state.store.relayConfig().map_err(error)?.is_some() || self.state.store.relayEnrollmentDisabled().map_err(error)? {
            return Ok(());
        }
        let Ok(_enrollment) = self.state.enrollment.try_lock() else { return Ok(()); };
        if self.state.store.relayConfig().map_err(error)?.is_some() || self.state.store.relayEnrollmentDisabled().map_err(error)? {
            return Ok(());
        }
        for peer in self.activePeerNodeIds()? {
            if !self.hasLiveChannel(&peer) || !self.hasPairing(&peer, PairingDirection::Either)? { continue; }
            let Some(space) = self.router()?.spaceChannelScope(&peer)? else { continue; };
            let request = RoutedCoreRequest {
                spaceId: space.clone(), originNodeId: self.state.nodeId.clone(), targetNodeId: peer.clone(),
                ttl: 0, routeKind: RoutedCoreRequestKind::Target,
                payload: CoreCallRequest::new(nextCoreRouteRequestId("relay-enrollment"),
                    crate::PeerRouter::SPACE_CONNECTION_TARGET, "relayEnrollment", CoreValue::Null),
            };
            let reply = self.timeout(std::time::Duration::from_secs(10), self.call(&peer, request)).await;
            let Ok(CoreCallResponse { result: Ok(value), .. }) = reply else { continue; };
            let Some(enrollment) = fromCoreValue::<Option<RelayEnrollment>>(value)
                .map_err(|_| error("Invalid paired relay enrollment"))? else { continue; };
            enrollment.validate().map_err(error)?;
            self.requireCurrentPairing(&peer)?;
            if self.router()?.spaceChannelScope(&peer)?.as_ref() != Some(&space) {
                return Err(error("Space changed during relay enrollment"));
            }
            self.saveRelayEnrollment(enrollment).await?;
            self.invalidateConnectionTopology();
            self.changed();
            break;
        }
        Ok(())
    }
    /// Credential cleanup shared by upstream local unpair and confirmed renewal.
    /// The caller holds mutation, so cancellation cannot interleave with writes.
    fn forgetPairingRecordsLocked(&self, nodeIds: &[String]) -> Result<(), CoreLinkError> {
        for nodeId in nodeIds {
            self.state.store.removePairedPeer(nodeId).map_err(error)?;
            self.clearPeerProtocolFailure(nodeId);
        }
        Ok(())
    }
    /// Supplies private relay authorization only to its explicitly configured service.
    async fn raw(&self, target: PeerEndpoint, transport: PeerTransport) -> Result<Arc<dyn PeerConnection>, CoreLinkError> {
        let source = PeerEndpoint { nodeId: self.state.nodeId.clone(), address: String::new() };
        if transport == PeerTransport::Relay {
            let config = self.state.store.relayConfig().map_err(error)?
                .ok_or_else(|| error("Configure the relay server and token before connecting"))?;
            return self.state.link.connectRelay(self.state.host.clone(), source, target, &config).await.map_err(error);
        }
        self.state.link.connect(self.state.host.clone(), source, target, transport).await.map_err(error)
    }
    async fn listeningAddresses(&self) -> Result<Vec<String>, CoreLinkError> {
        let (sockets, interfaces) = self.listenerCoordinates().await?;
        crate::PeerConnectionCode::listenerAddresses(&sockets, &interfaces)
    }

    /// Reads actual listener coordinates once for pairing presentation and automatic connectivity.
    async fn listenerCoordinates(&self) -> Result<(Vec<(PeerTransport, std::net::SocketAddr)>, Vec<std::net::IpAddr>), CoreLinkError> {
        // Snapshot actual listeners, never a saved wildcard or a requested port zero.
        let listeners = self.state.listeners.lock().await;
        let sockets = listeners.iter().filter_map(|(transport, listener)| {
            isNetworkTransport(*transport).then(|| listener.localAddress()
                .and_then(|address| address.parse::<std::net::SocketAddr>().ok())
                .map(|socket| (*transport, socket))).flatten()
        }).collect::<Vec<_>>();
        drop(listeners);
        let interfaces = if sockets.iter().any(|(_, socket)| socket.ip().is_unspecified()) {
            self.state.host.serviceDiscoveryHost.as_ref()
                .ok_or_else(|| error("Host cannot enumerate listener addresses"))?
                .localAddresses().map_err(|failure| error(failure.to_string()))?
        } else { Vec::new() };
        Ok((sockets, interfaces))
    }

    /// Registers outbound relay reception and feeds its connections into the existing authentication owner.
    async fn startRelayReceiver(&self, config: &operit_peer_link::relay_protocol::RelayConfig) -> Result<(), CoreLinkError> {
        if self.state.listeners.lock().await.contains_key(&PeerTransport::Relay) { return Ok(()); }
        let scheduler = self.state.host.hostRuntimeTaskSchedulerHost.clone().ok_or_else(|| error("Host scheduler is not installed"))?;
        let source = PeerEndpoint { nodeId: self.state.nodeId.clone(), address: String::new() };
        let listener = self.timeout(std::time::Duration::from_secs(15),
            operit_peer_link::relay::listen(self.state.host.clone(), source, config.clone(), self.state.limits.maxFrameBytes, self.state.store.announcedDeviceInfo(&self.state.info).displayName()))
            .await.map_err(|_| error("Relay registration timed out"))?.map_err(error)?;
        let accepting = listener.clone();
        let service = self.clone();
        let tasks = scheduler.clone();
        if let Err(failure) = scheduler.scheduleHostRuntimeAsyncTask("relay-receive", Box::new(move || Box::pin(async move {
            while let Ok(Some(raw)) = accepting.accept().await {
                let Ok(permit) = service.state.slots.clone().try_acquire_owned() else { raw.close().await; continue; };
                let (service, connection) = (service.clone(), raw.clone());
                service.track("", &connection);
                if tasks.scheduleHostRuntimeAsyncTask("relay-authenticate", Box::new(move || Box::pin(async move {
                    let _permit = permit;
                    if let Err(failure) = service.serve(connection.clone()).await {
                        operit_util::AppLogger::AppLogger::w("RuntimePeerService", &format!("Relay peer authentication failed: {failure}"));
                    }
                    connection.close().await;
                }))).is_err() { raw.close().await; }
            }
        }))) {
            listener.close().await;
            return Err(error(failure.to_string()));
        }
        self.state.listeners.lock().await.insert(PeerTransport::Relay, listener);
        Ok(())
    }

    /// Pairing and reconnection share candidate deadlines and failed-connection cleanup.
    async fn tryPeerEndpoints<T, F, Fut>(&self, node: &str, endpoints: &[(String, PeerTransport)], authenticate: F)
        -> Result<(T, Arc<dyn PeerConnection>, String, PeerTransport), CoreLinkError>
    where F: Fn(Arc<dyn PeerConnection>) -> Fut,
        Fut: std::future::Future<Output = Result<T, CoreLinkError>>,
    {
        self.tryPeerEndpointsWithInvitation(node, endpoints, None, authenticate).await
    }

    async fn tryPeerEndpointsWithInvitation<T, F, Fut>(&self, node: &str, endpoints: &[(String, PeerTransport)], invitation: Option<&RelayInvitation>, authenticate: F)
        -> Result<(T, Arc<dyn PeerConnection>, String, PeerTransport), CoreLinkError>
    where F: Fn(Arc<dyn PeerConnection>) -> Fut,
        Fut: std::future::Future<Output = Result<T, CoreLinkError>>,
    {
        use futures_util::{stream, StreamExt};
        use std::time::Duration;

        // Race transports, not handshakes: a pairing code may only be consumed once.
        let multiple = endpoints.len() > 1;
        let preferLan = endpoints.iter().any(|(_, transport)| *transport != PeerTransport::Relay);
        let mut openings = stream::iter(endpoints.iter().cloned())
            .map(|(address, transport)| async move {
                if preferLan && transport == PeerTransport::Relay {
                    if let Some(scheduler) = &self.state.host.hostRuntimeTaskSchedulerHost {
                        let _ = scheduler.waitForHostRuntimeDelay(250).await;
                    }
                }
                let seconds = match transport {
                    PeerTransport::Relay => 25,
                    _ if multiple => 5,
                    _ => 10,
                };
                let endpoint = PeerEndpoint { nodeId: node.into(), address: address.clone() };
                let opening = async {
                    if let Some(grant) = invitation.filter(|_| transport == PeerTransport::Relay) {
                        let source = PeerEndpoint { nodeId: self.state.nodeId.clone(), address: String::new() };
                        self.state.link.connectRelayInvitation(self.state.host.clone(), source, endpoint, grant).await.map_err(error)
                    } else {
                        self.raw(endpoint, transport).await
                    }
                };
                let opened = self.timeout(Duration::from_secs(seconds), opening).await
                    .unwrap_or_else(|_| Err(CoreLinkError::new("PEER_CONNECT_TIMEOUT", "Peer connection timed out")));
                (address, transport, opened)
            })
            .buffer_unordered(3);
        let mut failure = error("No peer endpoint is available");
        while let Some((address, transport, opened)) = openings.next().await {
            let raw = match opened {
                Ok(raw) => raw,
                Err(error) => { failure = error; continue; }
            };
            let result = self.timeout(std::time::Duration::from_secs(if multiple { 5 } else { 20 }), authenticate(raw.clone())).await
                .unwrap_or_else(|_| Err(CoreLinkError::new("PEER_CONNECT_TIMEOUT", "Peer authentication timed out")));
            match result {
                Ok(value) => return Ok((value, raw, address, transport)),
                Err(error) => {
                    raw.close().await;
                    if crate::PeerProtocol::PeerProtocol::rejectsConnection(&error) { return Err(error); }
                    failure = error;
                }
            }
        }
        Err(failure)
    }

    /// Exchanges ephemeral keys and verifies identity-bound proofs over every transport.
    ///
    /// `pairingCode` is present only for the `finish` handshake. It turns the
    /// six-digit code into a SPAKE2 password instead of an offline-verifiable
    /// MAC message. On success the returned secret is the SPAKE2-derived session
    /// key; for `start` it remains the X25519 root stored in the pending record.
    async fn handshake(&self, raw: Arc<dyn PeerConnection>, purpose: &str, sessionId: &str,
        saved: Option<&[u8]>, pairingCode: Option<&str>, invitationId: Option<&str>,
    ) -> Result<(Arc<Channel>, String, LinkDeviceInfo, Vec<u8>, String), CoreLinkError> {
        let (private, public) = crypto::ephemeral()?;
        let hello = Hello { protocol: Some(crate::PeerProtocol::PeerProtocol::current()), version: PAIRING_SERVICE_VERSION, nodeId: self.state.nodeId.clone(),
            maxFrameBytes: self.state.limits.maxFrameBytes,
            expectedNodeId: raw.target().nodeId.clone(),
            info: self.state.store.announcedDeviceInfo(&self.state.info), public: public.clone(),
            purpose: purpose.into(), sessionId: sessionId.into(), duplex: true,
            invitationId: invitationId.map(str::to_owned),
            pairingProtocol: Some(PAIRING_PROTOCOL_VERSION) };
        let reply: HelloReply = rawCall(&self.state.host, &raw, "hello", &hello).await
            .inspect_err(|failure| {
                operit_util::AppLogger::AppLogger::w("RuntimePeerService", &format!(
                    "handshake.hello.failed local={:?} target={:?} purpose={purpose:?} transport={:?} localProtocol=v{} error={:?}",
                    self.state.nodeId, raw.target().nodeId, raw.transport(), crate::PeerProtocol::VERSION, failure.to_string()));
            })?;
        if matches!(purpose, "start" | "finish") {
            operit_util::AppLogger::AppLogger::i("RuntimePeerService", &format!(
                "pairing.hello_reply.received local={:?} peer={:?} platform={:?} purpose={purpose:?} localProtocol=v{} remoteProtocol={:?}",
                self.state.nodeId, reply.transcript.serverNodeId, reply.info.platform,
                crate::PeerProtocol::VERSION, reply.transcript.protocol.as_ref().map(|protocol| protocol.version)));
        }
        if !reply.duplex { return Err(error("Peer must support one bidirectional Link channel")); }
        let t = &reply.transcript;
        crate::PeerProtocol::PeerProtocol::requireAdvertised(t.protocol.as_ref(), "received hello reply")?;
        if t.version != PAIRING_SERVICE_VERSION || t.clientNodeId != self.state.nodeId || t.clientPublic != public
            || t.clientMaxFrameBytes != self.state.limits.maxFrameBytes || t.serverMaxFrameBytes == 0
            || (!raw.target().nodeId.is_empty() && t.serverNodeId != raw.target().nodeId)
            || t.serverNodeId == self.state.nodeId || t.serverPublic.len() != 32 || t.challenge.len() != 32
            || (!sessionId.is_empty() && t.sessionId != sessionId) {
            return Err(error("Handshake identity/transcript mismatch"));
        }
        if matches!(purpose, "start" | "finish")
            && reply.pairingProtocol != Some(PAIRING_PROTOCOL_VERSION) {
            return Err(CoreLinkError::new(
                "PAIRING_PROTOCOL_UPGRADE_REQUIRED",
                PAIRING_PROTOCOL_UPGRADE_REQUIRED,
            ));
        }
        let context = crypto::transcript(t)?;
        let dh = crypto::agree(private, &t.serverPublic)?;
        let root = crypto::derive(&dh, &context, b"operit-pairing-root-v1")?;
        let key = match saved { Some(saved) => crypto::derive(&dh, saved, &context)?, None => root };
        let finishing = purpose == "finish";
        let spake = if finishing {
            let code = pairingCode.ok_or_else(|| error("Pairing confirmation code is required"))?;
            let startRoot = saved.ok_or_else(|| error("Pairing confirmation root is missing"))?;
            let (clientId, serverId) = crypto::pairingIdentities(&context);
            let (state, message) = crypto::spakeStart(true, code.as_bytes(), &clientId, &serverId)?;
            let state = (state, startRoot.to_vec());
            (Some(state), Some(message))
        } else {
            (None, None)
        };
        let accepted: Authorized = rawCall(&self.state.host, &raw, "authorize", &Authorization {
            keyProof: crypto::proof(&key, &context, b"client"),
            spake: spake.1,
        }).await?;
        crypto::verify(&key, &context, b"server", &accepted.proof)?;
        if accepted.pairingId != t.sessionId { return Err(error("Pairing correlation mismatch")); }
        let storedSecret = match spake.0 {
            Some((state, startRoot)) => {
                let serverMessage = accepted.spake.ok_or_else(|| CoreLinkError::new(
                    "PAIRING_PROTOCOL_UPGRADE_REQUIRED",
                    PAIRING_PROTOCOL_UPGRADE_REQUIRED,
                ))?;
                let spakeKey = crypto::spakeFinish(state, &serverMessage)?;
                let sessionSecret = crypto::pairingSessionSecret(&spakeKey, &startRoot, &context)?;
                let proof = accepted.spakeProof.ok_or_else(|| error("Pairing confirmation proof is missing"))?;
                crypto::verify(&sessionSecret, &context, b"server-spake", &proof)
                    .map_err(|_| CoreLinkError::new("PAIRING_CONFIRMATION_FAILED", "PAIRING_CONFIRMATION_FAILED"))?;
                sessionSecret.to_vec()
            }
            None => root.to_vec(),
        };
        let id = t.sessionId.clone(); let peerNodeId = t.serverNodeId.clone();
        let info = reply.info;
        let channelKey = if finishing {
            let secret: [u8; 32] = storedSecret.as_slice().try_into().map_err(|_| error("Invalid pairing secret"))?;
            secret
        } else { key };
        let channel = Channel::new(raw, &channelKey, &context, true, t.clientMaxFrameBytes.min(t.serverMaxFrameBytes))?;
        Ok((channel, id, info, storedSecret, peerNodeId))
    }
    /// Returns the peer's only authenticated connection while it remains usable.
    fn peerChannel(&self, node: &str) -> Option<Arc<MultiplexedChannel>> {
        self.state.channels.load().get(node).and_then(Weak::upgrade).filter(|channel| !channel.isFailed())
    }

    /// Rejects a second authenticated carrier instead of distributing operations across sockets.
    fn registerChannel(&self, node: &str, channel: &Arc<MultiplexedChannel>) -> Result<(), CoreLinkError> {
        self.requirePeerConnectionAllowed(node)?;
        let channels = &self.state.channels;
        loop {
            let current = channels.load_full();
            if current.get(node).and_then(Weak::upgrade).is_some_and(|live| !live.isFailed()) {
                return Err(CoreLinkError::new("PEER_CHANNEL_EXISTS", "Peer already has an authenticated Link channel"));
            }
            let mut next = (*current).clone();
            next.insert(node.into(), Arc::downgrade(channel));
            if Arc::ptr_eq(&current, &channels.compare_and_swap(&current, Arc::new(next))) { break; }
        }
        self.clearPeerProtocolFailure(node);
        self.refreshPeerAvailability(node);
        Ok(())
    }

    /// Returns whether this update changed the published membership.
    fn setPeerActive(&self, node: &str, available: bool) -> bool {
        let previous = self.state.active.rcu(|current| {
            if current.contains(node) == available { return current.clone(); }
            let mut next = (**current).clone();
            if available { next.insert(node.to_owned()); } else { next.remove(node); }
            Arc::new(next)
        });
        previous.contains(node) != available
    }

    /// Derives availability from the same channel used by every business operation.
    fn refreshPeerAvailability(&self, node: &str) {
        let available = self.requirePeerConnectionAllowed(node).is_ok() && self.hasLiveChannel(node);
        let changed = self.setPeerActive(node, available);
        if changed {
            if !available { self.state.reconnect.notify_one(); }
            self.invalidateConnectionTopology();
            self.changed();
        }
    }

    /// Reports whether the peer's sole carrier can still carry traffic in either direction.
    fn hasLiveChannel(&self, node: &str) -> bool { self.peerChannel(node).is_some() }

    /// Updates the sole outbound pairing record under the caller's mutation lock.
    fn updateOutboundEndpointLocked(
        &self, node: &str, parsed: &OperatorEndpoint, transport: Option<PeerTransport>,
    ) -> Result<(), CoreLinkError> {
        let records = self.state.store.records::<StoredOutbound>(RUNTIME_LINK_ACCESS_OUTBOUND_SESSIONS_PATH).map_err(error)?;
        let (id, record) = records.iter().find(|(_, record)|
            record.peerNodeId == node && record.pairingServiceVersion == PAIRING_SERVICE_VERSION)
            .ok_or_else(|| CoreLinkError::new("PEER_OUTBOUND_NOT_AUTHORIZED", "No current outbound authorization for node"))?;
        let mut record = record.clone();
        if let Some(transport) = parsed.transport.or(transport) { record.transport = transportName(transport).into(); }
        record.endpoint = parsed.rendered.clone();
        self.state.store.putRecord(RUNTIME_LINK_ACCESS_OUTBOUND_SESSIONS_PATH, id, &record).map_err(error)
    }

    /// Starts the same authenticated reader and dispatcher for every Host transport.
    async fn startPeerChannel(&self, node: &str, channel: Arc<Channel>, pairingId: String,
        authority: dispatch::Authorization, permit: tokio::sync::OwnedSemaphorePermit,
    ) -> Result<Arc<MultiplexedChannel>, CoreLinkError> {
        let scheduler = self.state.host.hostRuntimeTaskSchedulerHost.clone()
            .ok_or_else(|| error("Host scheduler is not installed"))?;
        let state = Arc::downgrade(&self.state);
        let peer = node.to_owned();
        let inbound = dispatch::InboundSide::new(self.clone(), node.into(), pairingId, authority);
        let channel = MultiplexedChannel::start(channel, scheduler, inbound, move || {
            if let Some(state) = state.upgrade() { HostRuntimePeerService { state }.refreshPeerAvailability(&peer); }
        })?;
        channel.retainConnectionPermit(permit);
        if let Err(error) = self.registerChannel(node, &channel) { channel.close().await; return Err(error); }
        Ok(channel)
    }

    /// Completes one outbound pairing on the Host peer worker, preserving transaction boundaries.
    async fn confirmOutboundPairing(&self, id: &str, code: &str) -> Result<PairedPeer, CoreLinkError> {
        let _connection = self.reserveConnection()?;
        let pending = self.beginPairingConfirmation(id, code)?;
        let _enrollment = if pending.relayInvitation.is_some() {
            Some(self.state.enrollment.lock().await)
        } else { None };
        if let Some(invitation) = &pending.relayInvitation {
            self.validateRelayInvitationTarget(&pending.endpoint, invitation)?;
        }
        let endpoints = [(pending.endpoint.clone(), pending.transport)];
        let root = &pending.root;
        // The shared deadline includes the encrypted commit acknowledgement.
        let enrollmentExpected = pending.relayInvitation.is_some();
        let (confirmed, raw, _, _) = self.tryPeerEndpointsWithInvitation(&pending.peerNodeId, &endpoints, pending.relayInvitation.as_ref(), |raw| async move {
            self.confirmPairing(&raw, id, code, root, enrollmentExpected).await
        }).await?;
        raw.close().await;
        let (secret, enrollment) = confirmed;
        if let Some(enrollment) = &enrollment {
            self.validatePairingRelay(&pending, enrollment)?;
        }
        let replaced = enrollmentExpected && self.hasPairing(&pending.peerNodeId, PairingDirection::Either)?;
        if replaced {
            self.disconnectPeer(&pending.peerNodeId).await?;
        }
        if let Some(enrollment) = enrollment {
            self.pending(false, id)?;
            self.saveRelayEnrollment(enrollment).await?;
            self.invalidateConnectionTopology();
        }
        self.commitPairingConfirmation(id, pending, secret)
    }

    /// Reserves one confirmation attempt under the durable pairing mutation lock.
    fn beginPairingConfirmation(&self, id: &str, code: &str) -> Result<Box<Pending>, CoreLinkError> {
        let _guard = self.state.mutation.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut pending = self.pending(false, id)?;
        if pending.relayInvitation.is_none() { self.ensureDeviceUnpaired(&pending.peerNodeId)?; }
        if pending.attempts >= PAIRING_MAX_ATTEMPTS {
            return Err(CoreLinkError::new("PAIRING_RATE_LIMITED", "PAIRING_RATE_LIMITED"));
        }
        pending.attempts += 1;
        self.state.store.putRecord(RUNTIME_LINK_ACCESS_PENDING_OUTBOUND_PAIRINGS_PATH, id, &pending).map_err(error)?;
        if pending.invitationId.is_none() && (code.len() != 6 || !code.bytes().all(|c| c.is_ascii_digit())) {
            return Err(CoreLinkError::new("PAIRING_CODE_INVALID", "PAIRING_CODE_INVALID"));
        }
        Ok(pending)
    }

    /// Proves the receiver's code and obtains its acknowledgement of the commit marker.
    async fn confirmPairing(&self, raw: &Arc<dyn PeerConnection>, id: &str, code: &str, root: &[u8], enrollmentExpected: bool) -> Result<(Vec<u8>, Option<RelayEnrollment>), CoreLinkError> {
        let (channel, _, _, secret, _) = self.handshake(raw.clone(), "finish", id, Some(root), Some(code), None).await?;
        let requestId = CoreRequestId::new(uuid::Uuid::new_v4().to_string());
        let request = CoreCallRequest::new(requestId.0.clone(), HANDSHAKE, "finish",
            toCoreValue(crypto::proof(&secret, id.as_bytes(), b"finish")).map_err(|e| error(e.to_string()))?);
        channel.send(PeerMessage::Request(CoreLinkRequest::Call(request))).await?;
        match channel.receive().await? {
            Some(PeerMessage::Response(CoreLinkResponse::Call(response))) if response.requestId == requestId => {
                let reply = response.result?;
                let enrollment = if enrollmentExpected {
                    Some(fromCoreValue::<RelayEnrollment>(reply).map_err(|_| error("Pairing relay enrollment is missing"))?)
                } else { None };
                Ok((secret, enrollment))
            }
            _ => Err(error("Confirmation response mismatch")),
        }
    }

    /// Publishes the credential only while the original transaction is still authorized.
    fn commitPairingConfirmation(&self, id: &str, pending: Box<Pending>, secret: Vec<u8>) -> Result<PairedPeer, CoreLinkError> {
        {
            let _guard = self.state.mutation.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            self.pending(false, id)?;
            let replacing = pending.relayInvitation.is_some()
                && self.hasPairing(&pending.peerNodeId, PairingDirection::Either)?;
            if replacing {
                self.forgetPairingRecordsLocked(std::slice::from_ref(&pending.peerNodeId))?;
            } else { self.ensureDeviceUnpaired(&pending.peerNodeId)?; }
            let space = self.router()?.spaceChannelScope(&pending.peerNodeId)?;
            if let Some(space) = space {
                self.state.store.setAutomaticConnectionBlocked(&pending.peerNodeId, &space, false).map_err(error)?;
            }
            self.state.store.putRecord(RUNTIME_LINK_ACCESS_OUTBOUND_SESSIONS_PATH, id, &StoredOutbound {
                endpoint: pending.endpoint, sessionId: id.into(), deviceId: self.state.nodeId.clone(), peerNodeId: pending.peerNodeId.clone(),
                peerDeviceInfo: pending.info.clone(), pairingServiceVersion: PAIRING_SERVICE_VERSION,
                sessionSecret: BASE64.encode(&secret), transport: transportName(pending.transport).into(),
            }).map_err(error)?;
            if !replacing {
                self.state.store.deleteRecord(RUNTIME_LINK_ACCESS_PENDING_OUTBOUND_PAIRINGS_PATH, id).map_err(error)?;
            }
            self.setPeerActive(&pending.peerNodeId, true);
        }
        self.changed();
        Ok(PairedPeer { nodeId: pending.peerNodeId, displayName: pending.info.displayName(),
            inbound: false, outbound: true, pairingIncarnation: pending.info.pairingIncarnation.clone() })
    }

    /// Acquires the shared channel while keeping transport establishment on its Host async task.
    pub(super) async fn acquireChannel(&self, node: &str) -> Result<Arc<MultiplexedChannel>, CoreLinkError> {
        self.requirePeerConnectionAllowed(node)?;
        if let Some(channel) = self.peerChannel(node) { return Ok(channel); }
        self.requirePeerProtocolAllowed(node)?;
        let scheduler = self.state.host.hostRuntimeTaskSchedulerHost.as_ref()
            .ok_or_else(|| error("Host scheduler is not installed"))?;
        let service = self.clone();
        let node = node.to_owned();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        scheduler.scheduleHostRuntimeAsyncTask("peer-connect", Box::new(move || Box::pin(async move {
            let result = service.establishChannel(&node).await;
            let _ = sender.send(result);
        }))).map_err(|e| error(e.to_string()))?;
        receiver.await.map_err(|_| error("Peer connection task ended without a result"))?
    }

    /// Executes authenticated transport work on the Host network worker.
    async fn callOnHost(&self, node: &str, mut request: RoutedCoreRequest<CoreCallRequest>) -> CoreCallResponse {
        let id = request.payload.requestId.clone();
        // Relayed origins may reuse IDs; correlation belongs to this outbound hop.
        let wireId = CoreRequestId(operit_link::nextCoreRouteRequestId("peer-call"));
        request.payload.requestId = wireId.clone();
        let result = match self.acquireChannel(node).await {
            Ok(channel) => match dispatch::routedCall(request) {
                Ok(wire) => match channel.exchange(CoreLinkRequest::Call(wire)).await {
                    Ok(CoreLinkResponse::Call(response)) if response.requestId == wireId => Ok(response.result),
                    Ok(_) => Err(error("Call response mismatch")),
                    Err(error) => Err(error),
                },
                Err(error) => Err(error),
            },
            Err(error) => Err(error),
        };
        if result.as_ref().err().is_some_and(failureProvesPeerUnavailable) {
            self.refreshPeerAvailability(node);
        }
        // Remote business errors prove a working authenticated link, not an offline peer.
        CoreCallResponse { requestId: id, result: result.and_then(|remote| remote) }
    }

    /// Serializes one authenticated establishment per peer under its connection deadline.
    async fn establishChannel(&self, node: &str) -> Result<Arc<MultiplexedChannel>, CoreLinkError> {
        self.timeout(std::time::Duration::from_millis(CONNECT_DEADLINE_MS), async {
            let lock = self.connectionLock(node);
            let _connect = lock.lock().await;
            self.requirePeerConnectionAllowed(node)?;
            if let Some(channel) = self.peerChannel(node) { return Ok(channel); }
            self.requirePeerProtocolAllowed(node)?;
            let permit = self.reserveConnection()?;
            let record = self.outbound(node)?;
            let root = BASE64.decode(&record.sessionSecret).map_err(|_| error("Invalid stored credential"))?;
            let endpoints = self.reconnectionEndpoints(node, &record)?;
            let connection = self.tryPeerEndpoints(node, &endpoints, |raw| {
                self.handshake(raw, "session", &record.sessionId, Some(&root), None, None)
            }).await;
            if let Err(failure) = &connection { self.recordPeerProtocolFailure(node, failure); }
            let ((channel, _, _, _, _), raw, address, transport) = connection?;
            if let Err(failure) = self.requirePeerConnectionAllowed(node)
                .and_then(|_| self.saveAuthenticatedEndpoint(node, &record, &address, transport)) {
                raw.close().await;
                return Err(failure);
            }
            self.track(node, &raw);
            self.startPeerChannel(node, channel, record.sessionId, dispatch::Authorization::Outbound, permit).await
        }).await.map_err(|_| CoreLinkError::new("PEER_CONNECT_TIMEOUT", "Authenticated connection establishment timed out"))?
    }

    /// Counts the sole authenticated carrier for connection lifecycle tests.
    #[cfg(test)]
    pub(crate) async fn channelCount(&self, node: &str) -> usize { usize::from(self.hasLiveChannel(node)) }

    async fn readHandshake(&self, raw: &Arc<dyn PeerConnection>, method: &str) -> Result<CoreCallRequest, CoreLinkError> {
        let delay = self.state.host.hostRuntimeTaskSchedulerHost.as_ref().ok_or_else(|| error("Host scheduler missing"))?.waitForHostRuntimeDelay(15_000);
        tokio::select! { r = readCall(raw, method) => r, _ = delay => Err(error("Unauthenticated handshake deadline reached")) }
    }
    /// Authenticates an ordinary accepted connection.
    async fn serve(&self, raw: Arc<dyn PeerConnection>) -> Result<(), CoreLinkError> {
        self.serveHandshake(raw, None).await
    }

    /// Runs one handshake, optionally binding it to a specific visual exchange.
    async fn serveHandshake(&self, raw: Arc<dyn PeerConnection>, qr: Option<ice_qr::Handshake<'_>>) -> Result<(), CoreLinkError> {
        let permit = self.reserveConnection()?;
        let helloRequest = match self.readHandshake(&raw, "hello").await {
            Ok(request) => request,
            // Serial initialization may deliberately finish an abandoned
            // stream before sending a fresh handshake on the next UART lease.
            Err(e) if qr.is_none() && e.code == "PEER_CONNECTION_CLOSED" => return Ok(()),
            Err(e) => return Err(e),
        };
        let hello: Hello =
            fromCoreValue(helloRequest.args).map_err(|e| error(e.to_string()))?;
        if let Some(qr) = &qr {
            if hello.nodeId != raw.target().nodeId || (hello.purpose != qr.phase && !(qr.phase == "start" && hello.purpose == "session"))
                || (hello.purpose == "start" && hello.invitationId.as_deref() != Some(qr.invitation)) {
                return sendError(&raw, helloRequest.requestId, error("ICE QR handshake does not match the visual exchange")).await;
            }
        }
        if matches!(hello.purpose.as_str(), "start" | "finish") {
            operit_util::AppLogger::AppLogger::i("RuntimePeerService", &format!(
                "pairing.hello.received local={:?} peer={:?} platform={:?} purpose={:?} localProtocol=v{} remoteProtocol={:?}",
                self.state.nodeId, hello.nodeId, hello.info.platform, hello.purpose,
                crate::PeerProtocol::VERSION, hello.protocol.as_ref().map(|protocol| protocol.version)));
        }
        if let Err(error) = crate::PeerProtocol::PeerProtocol::requireAdvertised(hello.protocol.as_ref(), "received hello") {
            return sendError(&raw, helloRequest.requestId, error).await;
        }
        if !hello.duplex { return sendError(&raw, helloRequest.requestId, error("Peer must support one bidirectional Link channel")).await; }
        if hello.version != PAIRING_SERVICE_VERSION
            || hello.maxFrameBytes == 0
            || hello.nodeId.is_empty()
            || hello.nodeId == self.state.nodeId
            || (!hello.expectedNodeId.is_empty() && hello.expectedNodeId != self.state.nodeId)
            || !matches!(hello.purpose.as_str(), "start" | "finish" | "session" | "space") {
            return sendError(&raw, helloRequest.requestId, error("Invalid pairing identity/purpose")).await;
        }
        if matches!(hello.purpose.as_str(), "session" | "space") {
            if let Err(revoked) = self.requirePeerConnectionAllowed(&hello.nodeId) {
                // 回报明确的撤销原因；静默关闭只会留下连接已结束的错误。
                return sendError(&raw, helloRequest.requestId, revoked).await;
            }
        }
        if matches!(hello.purpose.as_str(), "start" | "finish")
            && hello.pairingProtocol != Some(PAIRING_PROTOCOL_VERSION) {
            return sendError(&raw, helloRequest.requestId, CoreLinkError::new(
                "PAIRING_PROTOCOL_UPGRADE_REQUIRED", PAIRING_PROTOCOL_UPGRADE_REQUIRED)).await;
        }
        // 沿用持久化的 sessionId/sessionSecret；配对事务仍受过期时间和尝试上限保护。
        let saved = match hello.purpose.as_str() {
            "start" => None,
            "finish" => match self.pending(true, &hello.sessionId) {
                Ok(p) if p.clientDeviceId == hello.nodeId && qr.as_ref().is_none_or(|qr| p.invitationId.as_deref() == Some(qr.invitation)) => {
                    if p.qrJoinConsent.as_ref().is_some_and(|consent| consent.expiresAt <= currentTimeMillis()) {
                        return sendError(&raw, helloRequest.requestId, error("QR invitation expired; refresh the QR code")).await;
                    }
                    Some(p.root)
                },
                Ok(_) => return sendError(&raw, helloRequest.requestId, error("Pairing identity mismatch")).await,
                Err(e) => return sendError(&raw, helloRequest.requestId, e).await,
            },
            "space" => match self.spaceHandshakeSecret(&hello.nodeId, &hello.sessionId) {
                Ok(secret) => Some(secret),
                Err(failure) => return sendError(&raw, helloRequest.requestId, failure).await,
            },
            _ => {
                let record = self.inboundCredential(&hello.sessionId)?.ok_or_else(|| error("Inbound authorization not found"))?;
                if record.deviceId != hello.nodeId || record.pairingServiceVersion != PAIRING_SERVICE_VERSION { return Err(error("Inbound identity/version mismatch")); }
                Some(BASE64.decode(&record.sessionSecret).map_err(|_| error("Invalid stored credential"))?)
            },
        };
        // A six-digit code is only safe when guessing it costs an online
        // exchange. A finish token is charged only after its pending record
        // checks out, so random ids cannot drain the global budget.
        let invitation = if hello.purpose == "start" {
            match hello.invitationId.as_deref() {
                Some(id) => {
                    let invitation = self.state.invitation.load_full().as_deref().cloned();
                    match invitation {
                        Some(invitation) if invitation.id == id && invitation.consent.expiresAt > currentTimeMillis() => Some(invitation),
                        _ => return sendError(&raw, helloRequest.requestId, error("QR invitation expired; refresh the QR code")).await,
                    }
                }
                None => None,
            }
        } else { None };
        let source = pairingSource(&raw);
        let allowed = {
            let mut throttle = self.state.pairingThrottle.lock().await;
            match hello.purpose.as_str() {
                "start" => throttle.allowCreation(&source, currentTimeMillis()),
                "finish" => throttle.allowConfirmation(&source, currentTimeMillis()),
                _ => true,
            }
        };
        if !allowed {
            return sendError(&raw, helloRequest.requestId, CoreLinkError::new(
                "PAIRING_RATE_LIMITED", "Too many pairing attempts; wait before trying again")).await;
        }
        let (private, public) = crypto::ephemeral()?;
        let id = if hello.purpose == "start" { uuid::Uuid::new_v4().to_string() } else { hello.sessionId.clone() };
        let transcript = crypto::Transcript { protocol: Some(crate::PeerProtocol::PeerProtocol::current()), version: PAIRING_SERVICE_VERSION, sessionId: id.clone(),
            clientMaxFrameBytes: hello.maxFrameBytes, serverMaxFrameBytes: self.state.limits.maxFrameBytes,
            clientNodeId: hello.nodeId.clone(), serverNodeId: self.state.nodeId.clone(),
            clientPublic: hello.public, serverPublic: public, challenge: crypto::random()?.to_vec() };
        let context = crypto::transcript(&transcript)?;
        let dh = crypto::agree(private, &transcript.clientPublic)?;
        let root = crypto::derive(&dh, &context, b"operit-pairing-root-v1")?;
        let key = match &saved { Some(saved) => crypto::derive(&dh, saved, &context)?, None => root };
        sendValue(&raw, helloRequest.requestId, HelloReply { transcript, duplex: true,
            info: self.state.store.announcedDeviceInfo(&self.state.info),
            pairingProtocol: Some(PAIRING_PROTOCOL_VERSION) }).await?;
        let request = self.readHandshake(&raw, "authorize").await?;
        let authorization: Authorization = fromCoreValue(request.args).map_err(|e| error(e.to_string()))?;
        // The X25519 proof authenticates this channel and costs no guess, so
        // reject it before a confirmation attempt is recorded.
        if let Err(e) = crypto::verify(&key, &context, b"client", &authorization.keyProof) {
            return sendError(&raw, request.requestId, e).await;
        }
        let mut confirmation = None;
        let admission = (|| {
            match hello.purpose.as_str() {
                "start" => {
                    let _guard = self.state.mutation.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    // The initiator may have forgotten this one-way pairing. A new
                    // challenge is allowed, but must not revoke the old credential.
                    self.state.store.putPending(RUNTIME_LINK_ACCESS_PENDING_PAIRINGS_PATH, &id, &Pending {
                        version: PAIRING_SERVICE_VERSION, id: id.clone(), clientDeviceId: hello.nodeId.clone(), peerNodeId: self.state.nodeId.clone(),
                        endpoint: String::new(), transport: raw.transport(), info: hello.info.clone(),
                        root: root.to_vec(), expires: currentTimeMillis() + PAIRING_LIFETIME_MS, attempts: 0,
                        confirmationCode: Some(match &invitation { Some(invitation) => invitation.secret.clone(), None => crypto::pairingCode()? }),
                        qrJoinConsent: invitation.as_ref().map(|invitation| invitation.consent.clone()),
                        invitationId: hello.invitationId.clone(),
                        relayInvitation: None,
                    }, currentTimeMillis(), self.state.limits.pendingPairings).map_err(error)?;
                    self.changed();
                }
                "finish" => {
                    let _guard = self.state.mutation.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    let mut pending = self.pending(true, &id)?;
                    if pending.attempts >= PAIRING_MAX_ATTEMPTS {
                        return Err(CoreLinkError::new("PAIRING_RATE_LIMITED", "PAIRING_RATE_LIMITED"));
                    }
                    // Persist the guess before running the PAKE so a crash or a
                    // concurrent confirmation cannot refund attempts.
                    pending.attempts += 1;
                    self.state.store.putRecord(RUNTIME_LINK_ACCESS_PENDING_PAIRINGS_PATH, &id, &pending).map_err(error)?;
                    let code = pending.confirmationCode.as_deref()
                        .ok_or_else(|| error("Receiver confirmation missing"))?;
                    let clientMessage = authorization.spake.as_deref().ok_or_else(|| CoreLinkError::new(
                        "PAIRING_PROTOCOL_UPGRADE_REQUIRED", PAIRING_PROTOCOL_UPGRADE_REQUIRED))?;
                    let (clientId, serverId) = crypto::pairingIdentities(&context);
                    let (state, message) = crypto::spakeStart(false, code.as_bytes(), &clientId, &serverId)?;
                    let spakeKey = crypto::spakeFinish(state, clientMessage)?;
                    let sessionSecret = crypto::pairingSessionSecret(&spakeKey, &pending.root, &context)?;
                    confirmation = Some((message, sessionSecret));
                }
                _ => {},
            }
            Ok(())
        })();
        if let Err(e) = admission { return sendError(&raw, request.requestId, e).await; }
        let (spakeMessage, sessionSecret) = match confirmation {
            Some((message, secret)) => (Some(message), Some(secret)),
            None => (None, None),
        };
        sendValue(&raw, request.requestId, Authorized {
            proof: crypto::proof(&key, &context, b"server"),
            pairingId: id.clone(),
            spake: spakeMessage,
            spakeProof: sessionSecret.as_ref().map(|secret| crypto::proof(secret, &context, b"server-spake")),
        }).await?;
        if hello.purpose == "start" { return Ok(()); }
        // The confirmation channel is keyed by the PAKE secret bound to the code
        // and transcript, not by the X25519 root an active relay could learn.
        let channelKey = sessionSecret.unwrap_or(key);
        let channel = Channel::new(raw.clone(), &channelKey, &context, false,
            hello.maxFrameBytes.min(self.state.limits.maxFrameBytes))?;
        if hello.purpose == "finish" {
            let Some(PeerMessage::Request(CoreLinkRequest::Call(request))) = channel.receive().await? else { return Err(error("Encrypted confirmation Call required")); };
            if request.target != HANDSHAKE || request.methodName != "finish" { return Err(error("Confirmation required before business")); }
            let proof: Vec<u8> = fromCoreValue(request.args).map_err(|e| error(e.to_string()))?;
            let sessionSecret = sessionSecret.ok_or_else(|| error("Pairing confirmation secret is missing"))?;
            let mut replacing = false;
            let result = (|| {
                let _guard = self.state.mutation.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                let pending = self.pending(true, &id)?;
                let reply = if let Some(invitationId) = &pending.invitationId {
                    let invitation = self.state.invitation.load_full();
                    let invitation = invitation.as_ref()
                        .filter(|invite| &invite.id == invitationId && invite.consent.expiresAt > currentTimeMillis())
                        .ok_or_else(|| error("Pairing invitation expired or was already used"))?;
                    match &invitation.relayEnrollment {
                        Some(enrollment) => toCoreValue(enrollment).map_err(|_| error("Cannot encode pairing relay enrollment"))?,
                        None => CoreValue::Null,
                    }
                } else { CoreValue::Null };
                // Only a peer that entered the same code derives this key; a
                // wrong guess fails here after the attempt was already counted.
                crypto::verify(&sessionSecret, id.as_bytes(), b"finish", &proof)?;
                let record = StoredInbound { deviceId: hello.nodeId.clone(), deviceInfo: hello.info.clone(),
                    pairingServiceVersion: PAIRING_SERVICE_VERSION, sessionSecret: BASE64.encode(&sessionSecret), qrJoinConsent: pending.qrJoinConsent.clone() };
                // A first pairing follows the upstream confirmation path.
                // Only a retained pairing needs revocation, after its new code
                // is verified. Reuse the same cleanup as explicit local unpair.
                match self.ensureDeviceUnpaired(&hello.nodeId) {
                    Ok(()) => {},
                    Err(e) if e.code == "PEER_ALREADY_PAIRED" => {
                        replacing = true;
                        self.forgetPairingRecordsLocked(std::slice::from_ref(&hello.nodeId))?;
                    }
                    Err(e) => return Err(e),
                }
                self.state.store.putRecord(RUNTIME_LINK_ACCESS_INBOUND_SESSIONS_PATH, &id, &record).map_err(error)?;
                if let Some(space) = self.router()?.spaceChannelScope(&hello.nodeId)? {
                    self.state.store.setAutomaticConnectionBlocked(&hello.nodeId, &space, false).map_err(error)?;
                }
                self.state.store.deleteRecord(RUNTIME_LINK_ACCESS_PENDING_PAIRINGS_PATH, &id).map_err(error)?;
                if pending.invitationId.is_some() {
                    self.state.invitation.store(None);
                }
                Ok(reply)
            })();
            if replacing {
                // The confirmation channel is intentionally not tracked yet;
                // disconnect only old business channels before acknowledging.
                self.disconnectPeer(&hello.nodeId).await?;
            }
            if result.is_ok() {
                // A verified confirmation also proves this peer is online.
                self.setPeerActive(&hello.nodeId, true);
                self.changed();
            }
            channel.send(PeerMessage::Response(CoreLinkResponse::Call(CoreCallResponse { requestId: request.requestId, result }))).await?;
            return Ok(());
        }
        self.requirePeerConnectionAllowed(&hello.nodeId)?;
        let authorization = if hello.purpose == "space" {
            self.claimSpaceCredential(&hello.nodeId, &id)?;
            dispatch::Authorization::Space
        } else { dispatch::Authorization::Inbound };
        self.track(&hello.nodeId, &raw);
        if let Some(previous) = self.peerChannel(&hello.nodeId) {
            if hello.purpose == "space" { return Err(CoreLinkError::new("PEER_CHANNEL_EXISTS", "Peer already has an authenticated Link channel")); }
            previous.close().await;
        }
        let channel = self.startPeerChannel(&hello.nodeId, channel, id, authorization, permit).await?;
        if let Some(ready) = qr.and_then(|qr| qr.ready.take()) { let _ = ready.send(()); }
        channel.waitStopped().await;
        Ok(())
    }
}

fn failureProvesPeerUnavailable(error: &CoreLinkError) -> bool {
    error.code != "PEER_OUTBOUND_NOT_AUTHORIZED"
}

async fn readCall(raw: &Arc<dyn PeerConnection>, method: &str) -> Result<CoreCallRequest, CoreLinkError> {
    match raw.receive().await.map_err(error)? {
        Some(PeerMessage::Request(CoreLinkRequest::Call(r))) if r.target == HANDSHAKE && r.methodName == method => Ok(r),
        None => Err(CoreLinkError::new("PEER_CONNECTION_CLOSED", "Peer ended the stream before handshake")),
        _ => Err(error("Unauthenticated operation is not in the pairing whitelist")),
    }
}
async fn rawCall<T: Serialize, R: serde::de::DeserializeOwned>(host: &HostManager, raw: &Arc<dyn PeerConnection>, method: &str, args: &T) -> Result<R, CoreLinkError> {
    let id = CoreRequestId::new(uuid::Uuid::new_v4().to_string());
    let request = PeerMessage::Request(CoreLinkRequest::Call(CoreCallRequest::new(id.0.clone(), HANDSHAKE, method,
        toCoreValue(args).map_err(|e| error(e.to_string()))?)));
    let exchange = async {
        raw.send(request).await.map_err(error)?;
        raw.receive().await.map_err(error)
    };
    let scheduler = host.hostRuntimeTaskSchedulerHost.as_deref()
        .ok_or_else(|| error("Host scheduler is not installed"))?;
    let response = crate::host_time::withScheduler(scheduler, std::time::Duration::from_secs(5), exchange).await
        .map_err(|_| CoreLinkError::new("PAIRING_TIMEOUT", if raw.transport() == PeerTransport::Serial {
            format!("Serial pairing response timed out ({method})")
        } else {
            format!("Pairing {method} timed out: the receiver did not reply over {:?}", raw.transport())
        }))??;
    match response {
        Some(PeerMessage::Response(CoreLinkResponse::Call(r))) if r.requestId == id =>
            fromCoreValue(r.result.map_err(crate::PeerProtocol::PeerProtocol::receivedRejection)?).map_err(|e| error(e.to_string())),
        None => Err(CoreLinkError::new("PEER_CONNECTION_CLOSED", "Peer ended the stream before handshake")),
        _ => Err(error("Pairing response correlation mismatch")),
    }
}
async fn sendValue(raw: &Arc<dyn PeerConnection>, id: CoreRequestId, value: impl Serialize) -> Result<(), CoreLinkError> {
    raw.send(PeerMessage::Response(CoreLinkResponse::Call(CoreCallResponse::ok(id, toCoreValue(value).map_err(|e| error(e.to_string()))?))))
        .await.map_err(error)
}
async fn sendError(raw: &Arc<dyn PeerConnection>, id: CoreRequestId, e: CoreLinkError) -> Result<(), CoreLinkError> {
    raw.send(PeerMessage::Response(CoreLinkResponse::Call(CoreCallResponse::err(id, e)))).await.map_err(error)
}
fn transportName(t: PeerTransport) -> &'static str { match t {
    PeerTransport::Http => "http", PeerTransport::WebSocket => "ws", PeerTransport::Tcp => "tcp",
    PeerTransport::Serial => "serial", PeerTransport::Bluetooth => "bluetooth",
    PeerTransport::Relay => "relay",
    PeerTransport::Ice => "ice",
} }
fn parseTransport(t: &str) -> Result<PeerTransport, CoreLinkError> { match t {
    "http" => Ok(PeerTransport::Http), "ws" => Ok(PeerTransport::WebSocket), "tcp" => Ok(PeerTransport::Tcp),
    "serial" => Ok(PeerTransport::Serial), "bluetooth" => Ok(PeerTransport::Bluetooth),
    "relay" => Ok(PeerTransport::Relay), "ice" => Ok(PeerTransport::Ice), _ => Err(error("Unknown transport")),
} }
#[async_trait(?Send)]
impl RuntimePeerService for HostRuntimePeerService {
    /// Scopes shared subscriptions to the currently authenticated carrier.
    fn watchGeneration(&self, node: &str) -> Result<u32, CoreLinkError> {
        self.peerChannel(node).map(|channel| channel.generation()).ok_or_else(||
            CoreLinkError::new("PEER_LINK_CLOSED", "Watch carrier is no longer active"))
    }

    /// Negotiates a Space-scoped connection without changing any manual pairing record.
    async fn issueSpaceConnection(&self, node: &str) -> Result<crate::PeerRouter::SpaceConnectionOffer, CoreLinkError> {
        self.createSpaceOffer(node).await
    }

    /// Reports only live channels whose authority came from the current Space.
    fn automaticPeerNodeIds(&self) -> BTreeSet<String> { self.automaticPeers() }

    /// Keeps adjacency publication owned by connection lifecycle rather than business replication.
    fn publishConnectionState(&self) -> Result<(), CoreLinkError> {
        if self.publishConnectionTopology()? {
            self.state.updateMesh(|mesh| mesh.topologyDirty = true);
        }
        Ok(())
    }

    /// Exposes current negotiation attempts to the reactive topology projection.
    fn connectingPeerNodeIds(&self) -> BTreeSet<String> { self.connectingSpacePeers() }

    /// Persists an operator's edge decision without changing Space policy for other members.
    fn blockAutomaticConnection(&self, node: &str) -> Result<(), CoreLinkError> {
        if let Some(space) = self.router()?.spaceChannelScope(node)? {
            self.state.store.setAutomaticConnectionBlocked(node, &space, true).map_err(error)?;
        }
        Ok(())
    }

    /// Shares actual channel measurements with topology and route quality publication.
    fn peerRoundTripTimes(&self) -> BTreeMap<String, u64> {
        self.state.channels.load().iter().filter_map(|(peer, channel)| {
            let channel = channel.upgrade()?;
            if channel.isFailed() { return None; }
            Some((peer.clone(), channel.smoothedRttMs()?))
        }).collect()
    }

    /// Keeps manual pairing and active, Space-scoped channel authority separate.
    fn hasAuthenticatedSpacePeer(&self, node: &str) -> Result<bool, CoreLinkError> {
        Ok(self.hasPairing(node, PairingDirection::Either)? || self.automaticPeers().contains(node))
    }
    fn spaceClient(&self) -> Option<Arc<dyn CoreLinkSharedClient + Send + Sync>> { space_client::spaceClient(self) }
    fn spaceConnection(&self) -> Option<super::NodeServices::SpaceClientConnection> { space_client::spaceConnection(self) }
    /// Reports the ceiling the Host app installed, not a protocol-wide constant.
    fn maxMessageBytes(&self) -> usize { self.state.limits.maxMessageBytes }
    /// Returns only unpaired candidates using the current state after discovery completes.
    async fn discoverPeers(&self, timeoutMs: u64) -> Result<Vec<DiscoveredPeer>, CoreLinkError> {
        if timeoutMs == 0 { return Err(error("Discovery timeout must be positive")); }
        self.state.protocolFailures.store(Arc::new(BTreeMap::new()));
        self.state.mesh.store(Arc::default());
        self.changed();
        self.refreshDiscovery(timeoutMs, false).await.scan?;
        let records = self.discoveryRecords();
        let pairedNodeIds = self.state.store.pairedPeers(&self.state.nodeId).map_err(error)?
            .into_iter().map(|peer| peer.nodeId).collect::<BTreeSet<_>>();
        let recordCount = records.len();
        let mut candidates: BTreeMap<_, _> = discoveredPeers(records, &self.state.nodeId, &pairedNodeIds)
            .into_iter().map(|peer| (peer.nodeId.clone(), peer)).collect();
        for peer in self.relayDiscoveryPeers() {
            if peer.nodeId == self.state.nodeId || pairedNodeIds.contains(&peer.nodeId) { continue; }
            candidates.insert(peer.nodeId.clone(), peer);
        }
        let peers: Vec<_> = candidates.into_values().collect();
        operit_util::AppLogger::AppLogger::trace_detail("RuntimePeerService", &format!(
            "Peer discovery completed records={recordCount} paired={} candidates={}", pairedNodeIds.len(), peers.len()));
        Ok(peers)
    }
    /// Exports the explicitly configured relay route or the active local listener coordinates.
    async fn pairingAddresses(&self) -> Result<Vec<String>, CoreLinkError> {
        if let Some(config) = self.state.store.relayConfig().map_err(error)? {
            if !self.state.listeners.lock().await.contains_key(&PeerTransport::Relay) {
                return Err(CoreLinkError::new("RELAY_UNAVAILABLE", "Relay receiving is not running"));
            }
            let id = operit_peer_link::relay_protocol::digest("receiver", &config.receiverKey);
            return Ok(vec![operit_peer_link::relay_protocol::endpoint(&config.server, &id).map_err(error)?]);
        }
        self.listeningAddresses().await
    }

    /// Gathers a live visual offer or answer on the installed Host.
    async fn prepareIceQr(&self, offer: Option<String>, spaceId: &str) -> Result<String, CoreLinkError> {
        self.prepareVisualIce(offer, spaceId).await
    }

    /// Consumes an answer and authenticates the ICE data channel.
    async fn completeIceQr(&self, answer: String) -> Result<Option<PairedPeer>, CoreLinkError> {
        self.completeVisualIce(answer).await
    }

    /// Releases a visual exchange when the user dismisses it.
    async fn cancelIceQr(&self, code: String) -> Result<(), CoreLinkError> {
        self.cancelVisualIce(code).await
    }

    /// Reports only public relay configuration to application clients.
    fn relayServer(&self) -> Result<String, CoreLinkError> {
        Ok(self.state.store.relayConfig().map_err(error)?.map(|config| config.server).unwrap_or_default())
    }

    /// Returns the editable user group without exposing the deployment access credential.
    fn relayDiscoveryToken(&self) -> Result<String, CoreLinkError> {
        Ok(self.state.store.relayConfig().map_err(error)?.map(|config| config.discoveryToken).unwrap_or_default())
    }

    /// Applies a relay registration without changing local port bindings or Space membership.
    async fn configureRelay(&self, server: &str, accessToken: &str, discoveryToken: &str) -> Result<(), CoreLinkError> {
        let _enrollment = self.state.enrollment.lock().await;
        let _lifecycle = self.state.lifecycle.lock().await;
        if server.trim().is_empty() {
            {
                let _mutation = self.state.mutation.lock().unwrap_or_else(|p| p.into_inner());
                self.state.invitation.store(None);
            }
            let listener = self.state.listeners.lock().await.remove(&PeerTransport::Relay);
            if let Some(listener) = listener { listener.close().await; }
            self.state.store.saveRelayConfig(&None).map_err(error)?;
            self.changed();
            return Ok(());
        }
        let server = operit_peer_link::relay_protocol::server_url(server).map_err(error)?;
        let previous = self.state.store.relayConfig().map_err(error)?;
        let receiverKey = match &previous {
            Some(config) if config.server == server => config.receiverKey.clone(),
            _ => operit_peer_link::relay_protocol::digest("receiver-key", &BASE64.encode(crypto::random()?)),
        };
        let accessToken = if accessToken.is_empty() {
            previous.as_ref().filter(|config| config.server == server).map(|config| config.accessToken.clone())
                .ok_or_else(|| error("Relay registration token is required"))?
        } else { accessToken.to_owned() };
        let config = operit_peer_link::relay_protocol::RelayConfig { server, accessToken, receiverKey, discoveryToken: discoveryToken.to_owned() };
        config.group().map_err(error)?;
        if previous.as_ref().is_some_and(|old| old.server == config.server && old.accessToken == config.accessToken && old.discoveryToken == config.discoveryToken)
            && self.state.listeners.lock().await.contains_key(&PeerTransport::Relay) { return Ok(()); }
        {
            let _mutation = self.state.mutation.lock().unwrap_or_else(|p| p.into_inner());
            self.state.invitation.store(None);
        }
        if let Some(old) = self.state.listeners.lock().await.remove(&PeerTransport::Relay) { old.close().await; }
        self.startRelayReceiver(&config).await?;
        if let Err(failure) = self.state.store.saveRelayConfig(&Some(config)) {
            if let Some(listener) = self.state.listeners.lock().await.remove(&PeerTransport::Relay) { listener.close().await; }
            return Err(error(failure));
        }
        self.changed();
        Ok(())
    }

    /// Starts manual pairing with a receiver-displayed confirmation code.
    async fn startPairing(&self, target: PeerEndpoint, transport: Option<PeerTransport>) -> Result<PendingPairing, CoreLinkError> {
        self.startPairingWithInvitation(target, transport, None, None).await
    }

    /// Starts QR pairing using the receiver's invitation identity.
    async fn startQrPairing(&self, target: PeerEndpoint, transport: PeerTransport, invitationId: &str) -> Result<PendingPairing, CoreLinkError> {
        self.startPairingWithInvitation(target, Some(transport), Some(invitationId), None).await
    }

    async fn startRelayQrPairing(&self, target: PeerEndpoint, invitationId: &str, relay: RelayInvitation) -> Result<PendingPairing, CoreLinkError> {
        self.validateRelayInvitationTarget(&target.address, &relay)?;
        self.startPairingWithInvitation(target, Some(PeerTransport::Relay), Some(invitationId), Some(relay)).await
    }

    /// Rotates the QR invitation and binds it to the displayed Space for five minutes.
    fn pairingInvitation(&self, spaceId: &str) -> Result<(String, String), CoreLinkError> {
        self.issuePairingInvitation(spaceId, None)
    }

    async fn pairingConnectionInvitation(&self, spaceId: &str) -> Result<(String, String, Option<RelayInvitation>), CoreLinkError> {
        let _lifecycle = self.state.lifecycle.lock().await;
        let Some(config) = self.state.store.relayConfig().map_err(error)? else {
            let (id, secret) = self.pairingInvitation(spaceId)?;
            return Ok((id, secret, None));
        };
        if !self.state.listeners.lock().await.contains_key(&PeerTransport::Relay) {
            return Err(CoreLinkError::new("RELAY_UNAVAILABLE", "Relay receiving is not running"));
        }
        let enrollment = self.relayEnrollment(&config).await?;
        let relay = enrollment.as_ref().map(|grant| {
            let receiver = relay_wire::digest("receiver", &config.receiverKey);
            grant.invitation(&receiver, (currentTimeMillis() + PAIRING_LIFETIME_MS) as u64 / 1000)
        });
        let (id, secret) = self.issuePairingInvitation(spaceId, enrollment)?;
        Ok((id, secret, relay))
    }

    /// Reads QR admission consent only from the peer's current inbound credential.
    fn qrJoinConsent(&self, peer: &str) -> Result<Option<QrJoinConsent>, CoreLinkError> {
        Ok(self.state.store.records::<StoredInbound>(RUNTIME_LINK_ACCESS_INBOUND_SESSIONS_PATH).map_err(error)?.into_values().filter(|record| record.deviceId == peer)
            .find_map(|record| record.qrJoinConsent))
    }

    /// Runs confirmation on the Host async worker without nesting network polling in a Space task.
    async fn finishPairing(&self, id: &str, code: &str) -> Result<PairedPeer, CoreLinkError> {
        let scheduler = self.state.host.hostRuntimeTaskSchedulerHost.as_ref()
            .ok_or_else(|| error("Host scheduler is not installed"))?;
        let service = self.clone();
        let id = id.to_owned();
        let code = code.to_owned();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        scheduler.scheduleHostRuntimeAsyncTask("peer-confirm", Box::new(move || Box::pin(async move {
            let result = service.confirmOutboundPairing(&id, &code).await;
            if let Err(failure) = &result {
                operit_util::AppLogger::AppLogger::w("RuntimePeerService", &format!(
                    "pairing.confirm.failed local={:?} error={:?}", service.state.nodeId, failure.to_string()));
            }
            let _ = sender.send(result);
        }))).map_err(|e| error(e.to_string()))?;
        receiver.await.map_err(|_| error("Peer confirmation task ended without a result"))?
    }
    async fn cancelPairing(&self, id: &str) -> Result<(), CoreLinkError> {
        let _guard = self.state.mutation.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        self.state.store.deleteRecord(RUNTIME_LINK_ACCESS_PENDING_OUTBOUND_PAIRINGS_PATH, id).map_err(error)?;
        self.changed(); Ok(())
    }
    /// Reports the operation capabilities supplied by this node's actual Host providers.
    fn listenerCapabilities(&self) -> operit_peer_link::PeerListenerCapabilities {
        self.state.link.listenerCapabilities(&self.state.host)
    }

    /// Validates every requested transport before opening the selected listeners.
    async fn startListening(&self, transports: &[PeerTransport]) -> Result<(), CoreLinkError> {
        let capabilities = self.listenerCapabilities();
        for transport in transports {
            if !capabilities.transports.contains(transport) {
                return Err(error(format!("Host does not support {transport:?} peer listeners")));
            }
        }
        let _lifecycle = self.state.lifecycle.lock().await;
        use crate::PeerStateStore::PeerHostPortMode;
        let mut config = self.state.store.hostConfig().map_err(error)?.ok_or_else(|| error("Configure bindAddress/transports before listening"))?;
        #[cfg(not(feature = "peer-directory"))]
        if config.discovery.is_some() { return Err(error("HTTP discovery directories are not enabled in this build")); }
        let scheduler = self.state.host.hostRuntimeTaskSchedulerHost.clone().ok_or_else(|| error("Host scheduler is not installed"))?;
        let mut listeners = self.state.listeners.lock().await;
        let requested: BTreeSet<_> = listeners.keys().copied().chain(transports.iter().copied()).collect();
        let mut opened = BTreeMap::<PeerTransport, Arc<dyn PeerListener>>::new();
        let previousAddress = config.bindAddress.clone();
        let result = async {
            for transport in transports {
                if listeners.contains_key(transport) || opened.contains_key(transport) { continue; }
                let mut socket = if isNetworkTransport(*transport) {
                    let socket = config.bindAddress.parse::<std::net::SocketAddr>()
                        .map_err(|_| error("Listener requires an IP address and port"))?;
                    if config.portMode == PeerHostPortMode::Fixed && socket.port() == 0 {
                        return Err(error("Fixed listener port must be nonzero"));
                    }
                    Some(socket)
                } else { None };
                let endpoint = PeerEndpoint { nodeId: self.state.nodeId.clone(), address: config.bindAddress.clone() };
                let listener = match self.state.link.listen(self.state.host.clone(), endpoint.clone(), *transport).await {
                    Ok(listener) => listener,
                    Err(message) if config.portMode == PeerHostPortMode::Automatic
                        && socket.is_some_and(|socket| socket.port() != 0)
                        && !listeners.keys().chain(opened.keys()).any(|t| isNetworkTransport(*t))
                        && isAddressInUse(&message) => {
                        // Reuse the last assigned port when available, preserving
                        // reconnects without LAN discovery. A collision delegates
                        // allocation to the Host once, with no port scanning.
                        let socket = socket.as_mut().unwrap();
                        socket.set_port(0);
                        self.state.link.listen(self.state.host.clone(),
                            PeerEndpoint { address: socket.to_string(), ..endpoint }, *transport)
                            .await.map_err(error)?
                    }
                    Err(message) => return Err(error(message)),
                };
                opened.insert(*transport, listener.clone());
                if isNetworkTransport(*transport) {
                    config.bindAddress = listener.localAddress()
                        .ok_or_else(|| error("Network listener did not report its bound address"))?;
                }
            }
            let mut advertisements = Vec::new();
            if config.discoveryEnabled
                && self.state.host.serviceDiscoveryHost.as_ref().is_some_and(|host| host.supportsAdvertisement())
                && requested.iter().any(|t| isNetworkTransport(*t))
            {
                let host = self.state.host.serviceDiscoveryHost.as_ref().ok_or_else(|| error("Discovery enabled but Host not installed"))?;
                let socket: std::net::SocketAddr = config.bindAddress.parse().map_err(|_| error("Discovery requires a concrete network bindAddress"))?;
                let properties = [("nodeId".into(), self.state.nodeId.clone()), ("displayName".into(), self.state.store.announcedDeviceInfo(&self.state.info).displayName()),
                    ("transports".into(), requested.iter().filter(|t| isNetworkTransport(**t)).map(|t| transportName(*t)).collect::<Vec<_>>().join(","))].into();
                if !opened.is_empty() || self.state.advertisements.load().is_empty() {
                    match host.advertise(operit_host_api::ServiceDiscovery::ServiceAdvertisement {
                        serviceType: "_operit-link._tcp.local.".into(), instance: self.state.nodeId.clone(),
                        hostname: format!("{}.local.", self.state.nodeId), port: socket.port(), properties,
                    }) {
                        Ok(advertisement) => advertisements.push(advertisement),
                        Err(failure) => { operit_util::AppLogger::AppLogger::w("RuntimePeerService", &format!("LAN advertisement unavailable: {failure}")); },
                    }
                }
            }
            for listener in opened.values() {
                let service = self.clone(); let accepting = listener.clone(); let tasks = scheduler.clone();
                scheduler.scheduleHostRuntimeAsyncTask("peer-listen", Box::new(move || Box::pin(async move {
                    while let Ok(Some(raw)) = accepting.accept().await {
                        let Ok(permit) = service.state.slots.clone().try_acquire_owned() else { raw.close().await; continue; };
                        service.track("", &raw);
                        let service = service.clone(); let connection = raw.clone();
                        if tasks.scheduleHostRuntimeAsyncTask("peer-connection", Box::new(move || Box::pin(async move {
                            let _permit = permit;
                            let result = service.serve(connection.clone()).await;
                            if let Err(e) = result { operit_util::AppLogger::AppLogger::w("RuntimePeerService", &e.to_string()); }
                            connection.close().await;
                        }))).is_err() { raw.close().await; }
                    }
                }))).map_err(|e| error(e.to_string()))?;
            }
            if config.bindAddress != previousAddress {
                config.updatedAt = currentTimeMillis();
                self.state.store.saveHostConfig(&config).map_err(error)?;
                operit_util::AppLogger::AppLogger::i("RuntimePeerService", &format!("Listener bound to {}", config.bindAddress));
            }
            Ok::<_, CoreLinkError>(advertisements)
        }.await;
        match result {
            Ok(advertisements) => {
                #[cfg(feature = "peer-directory")]
                let newTransports: Vec<_> = opened.keys().copied().collect();
                listeners.extend(opened);
                drop(listeners);
                #[cfg(feature = "peer-directory")]
                if let Err(failure) = self.startDirectory().await {
                    // A configured directory is a required source; report startup failure.
                    let rejected = {
                        let mut listeners = self.state.listeners.lock().await;
                        newTransports.into_iter().filter_map(|mode| listeners.remove(&mode)).collect::<Vec<_>>()
                    };
                    for listener in rejected { listener.close().await; }
                    return Err(failure);
                }
                if !advertisements.is_empty() { self.state.advertisements.store(Arc::new(advertisements)); }
                if let Some(config) = self.state.store.relayConfig().map_err(error)? { self.startRelayReceiver(&config).await?; }
                self.startAvailabilityWorker()?;
                self.changed(); Ok(())
            }
            Err(e) => {
                // Do not leave partially started transports behind on failure.
                for listener in opened.into_values() { listener.close().await; }
                Err(e)
            }
        }
    }
    async fn stop(&self) -> Result<(), CoreLinkError> {
        let _lifecycle = self.state.lifecycle.lock().await;
        self.stopAvailabilityWorker().await;
        #[cfg(feature = "peer-directory")]
        self.stopDirectory().await;
        self.clearDiscovery();
        self.state.advertisements.store(Arc::default());
        let listeners = std::mem::take(&mut *self.state.listeners.lock().await);
        for listener in listeners.into_values() { listener.close().await; }
        let channels = self.state.channels.swap(Arc::default());
        for channel in channels.values().filter_map(|channel| channel.upgrade()) { channel.close().await; }
        let connections = self.state.connections.swap(Arc::default());
        for raw in connections.values().flatten().filter_map(|v| v.upgrade()) { raw.close().await; }
        self.state.protocolFailures.store(Arc::new(BTreeMap::new()));
        self.state.active.store(Arc::default()); self.changed(); Ok(())
    }
    /// Explicit retries override a cached protocol pause and start fresh negotiation.
    async fn connectPeer(&self, peerNodeId: &str) -> Result<(), CoreLinkError> {
        self.clearPeerProtocolFailure(peerNodeId);
        self.requirePeerConnectionAllowed(peerNodeId)?;
        if !self.hasLiveChannel(peerNodeId)
            && self.hasPairing(peerNodeId, PairingDirection::Outbound)?
            && self.state.store.relayConfig().map_err(error)?.is_some()
            && !self.relayDiscoveryPeers().iter().any(|peer| peer.nodeId == peerNodeId)
        {
            // A foreground request should not have to wait for the next directory refresh.
            // The dial still verifies the existing pairing before using discovered coordinates.
            // Directory availability does not invalidate a saved or LAN address.
            let _ = self.refreshRelayDiscovery(3_000).await;
        }
        self.acquireChannel(peerNodeId).await?;
        Ok(())
    }

    /// Keeps transport authorization, exchange and reply decoding on the Host async worker.
    async fn call(&self, node: &str, request: RoutedCoreRequest<CoreCallRequest>) -> CoreCallResponse {
        let id = request.payload.requestId.clone();
        let result = (|| {
            let scheduler = self.state.host.hostRuntimeTaskSchedulerHost.as_ref()
                .ok_or_else(|| error("Host scheduler is not installed"))?;
            let service = self.clone();
            let node = node.to_owned();
            let (mut sender, receiver) = tokio::sync::oneshot::channel();
            scheduler.scheduleHostRuntimeAsyncTask("peer-call", Box::new(move || Box::pin(async move {
                tokio::select! {
                    biased;
                    _ = sender.closed() => {},
                    result = service.callOnHost(&node, request) => { let _ = sender.send(result); }
                }
            }))).map_err(|e| error(e.to_string()))?;
            Ok::<_, CoreLinkError>(receiver)
        })();
        match result {
            Ok(receiver) => match receiver.await {
                Ok(response) => response,
                Err(_) => CoreCallResponse::err(id, error("Peer call task ended without a result")),
            },
            Err(error) => CoreCallResponse::err(id, error),
        }
    }
    async fn watchSnapshot(&self, node: &str, request: RoutedCoreRequest<CoreWatchRequest>) -> Result<CoreEvent, CoreLinkError> {
        dispatch::watchSnapshot(self, node, request).await
    }
    async fn watch(&self, node: &str, request: RoutedCoreRequest<CoreWatchRequest>) -> Result<CoreEventStream, CoreLinkError> {
        dispatch::watch(self, node, request).await
    }
    async fn openPush(&self, node: &str, request: RoutedCoreRequest<CorePushRequest>) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        dispatch::openPush(self, node, request).await
    }
    fn pairedPeers(&self) -> Result<Vec<PairedPeer>, CoreLinkError> { self.state.store.pairedPeers(&self.state.nodeId).map_err(error) }
    /// Saves an operator-supplied pairing endpoint and probes the peer's sole channel.
    async fn updatePeerEndpoint(
        &self, node: &str, endpoint: &str, transport: Option<PeerTransport>,
    ) -> Result<(), CoreLinkError> {
        let parsed = parseOperatorEndpoint(endpoint)?;
        {
            let _guard = self.state.mutation.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            self.updateOutboundEndpointLocked(node, &parsed, transport)?;
        }
        operit_util::AppLogger::AppLogger::i("RuntimePeerService", &format!(
            "Dial endpoint updated by operator peer={node} endpoint={}", parsed.rendered));
        self.clearPeerProtocolFailure(node);
        let _ = self.acquireChannel(node).await;
        Ok(())
    }
    fn outboundPeerNodeIds(&self) -> Result<BTreeSet<String>, CoreLinkError> { Ok(self.pairedPeers()?.into_iter().filter(|p| p.outbound).map(|p| p.nodeId).collect()) }
    fn pairingSessionId(&self, node: &str) -> Result<Option<String>, CoreLinkError> {
        let _mutation = self.state.mutation.lock().unwrap_or_else(|p| p.into_inner());
        let outbound = self.state.store.records::<StoredOutbound>(RUNTIME_LINK_ACCESS_OUTBOUND_SESSIONS_PATH).map_err(error)?;
        if let Some((id, _)) = outbound.into_iter().find(|(_, c)| c.peerNodeId == node && c.pairingServiceVersion == PAIRING_SERVICE_VERSION) {
            return Ok(Some(id));
        }
        let inbound = self.state.store.records::<StoredInbound>(RUNTIME_LINK_ACCESS_INBOUND_SESSIONS_PATH).map_err(error)?;
        Ok(inbound.into_iter().find(|(_, c)| c.deviceId == node && c.pairingServiceVersion == PAIRING_SERVICE_VERSION).map(|(id, _)| id))
    }
    fn activePeerNodeIds(&self) -> Result<BTreeSet<String>, CoreLinkError> { Ok((**self.state.active.load()).clone()) }
    /// Returns the same negotiation failures used to pause automatic dialing.
    fn peerProtocolFailures(&self) -> BTreeMap<String, CoreLinkError> {
        self.activePeerProtocolFailures()
    }
    fn subscribePeerChanges(&self) -> broadcast::Receiver<()> { self.state.changes.subscribe() }
    fn pairingPrompts(&self) -> Result<Vec<PairingPrompt>, CoreLinkError> {
        Ok(self.pendingRecords(RUNTIME_LINK_ACCESS_PENDING_PAIRINGS_PATH)?.into_values()
            .filter(|p| p.expires > currentTimeMillis() && p.qrJoinConsent.is_none()).map(|p| PairingPrompt { pairingId: p.id,
                peerNodeId: p.clientDeviceId, displayName: p.info.displayName(), confirmationCode: p.confirmationCode.unwrap_or_default() }).collect())
    }
    async fn disconnectPeer(&self, node: &str) -> Result<(), CoreLinkError> {
        let channel = self.state.channels.rcu(|current| {
            let mut next = (**current).clone();
            next.remove(node);
            next
        }).get(node).cloned().and_then(|channel| channel.upgrade());
        if let Some(channel) = channel { channel.close().await; }
        let connections = self.state.connections.rcu(|current| {
            let mut next = (**current).clone();
            next.remove(node);
            next
        }).get(node).cloned().unwrap_or_default();
        for raw in connections.into_iter().filter_map(|v| v.upgrade()) { raw.close().await; }
        self.setPeerActive(node, false); self.changed(); Ok(())
    }
    async fn removePairedPeer(&self, node: &str) -> Result<(), CoreLinkError> {
        self.blockAutomaticConnection(node)?;
        self.forgetPairingRecords(&[node.to_string()])?;
        self.disconnectPeer(node).await
    }

    fn forgetPairingRecords(&self, nodeIds: &[String]) -> Result<(), CoreLinkError> {
        if nodeIds.is_empty() { return Ok(()); }
        {
            let _guard = self.state.mutation.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            self.forgetPairingRecordsLocked(nodeIds)?;
        }
        self.changed();
        Ok(())
    }
}

/// Produces one addable candidate per unpaired node across all interfaces and transports.
fn discoveredPeers(records: Vec<operit_host_api::ServiceDiscovery::DiscoveredService>, localNodeId: &str,
    pairedNodeIds: &BTreeSet<String>,
) -> Vec<DiscoveredPeer> {
    let mut peers = BTreeMap::new();
    for peer in discoveredEndpoints(records, localNodeId, pairedNodeIds) {
        peers.entry(peer.nodeId.clone()).or_insert(peer);
    }
    peers.into_values().collect()
}

/// Keeps all ranked addresses so reconnection can fall back across interfaces and carriers.
fn discoveredEndpoints(records: Vec<operit_host_api::ServiceDiscovery::DiscoveredService>, localNodeId: &str,
    pairedNodeIds: &BTreeSet<String>,
) -> Vec<DiscoveredPeer> {
    let mut peers = BTreeMap::new();
    let (mut local, mut paired, mut invalid) = (0, 0, 0);
    for record in records {
        let [Some(node), Some(displayName), Some(modes)] = ["nodeId", "displayName", "transports"]
            .map(|key| record.properties.get(key).filter(|value| !value.is_empty())) else {
                invalid += 1;
                operit_util::AppLogger::AppLogger::w("RuntimePeerService", &format!(
                    "Ignoring incomplete discovery advertisement service={}", record.fullName));
                continue;
            };
        if node == localNodeId { local += 1; continue; }
        if pairedNodeIds.contains(node) { paired += 1; continue; }
        if record.port == 0 { invalid += 1; continue; }
        let mut valid = false;
        for mode in modes.split(',') {
            for ip in &record.addresses {
                if ip.is_unspecified() || ip.is_multicast()
                    || matches!(ip, std::net::IpAddr::V6(v6) if v6.is_unicast_link_local()) {
                    continue;
                }
                let socket = std::net::SocketAddr::new(*ip, record.port).to_string();
                let address = match mode { "http" => format!("http://{socket}/link"), "ws" => format!("ws://{socket}/link"), "tcp" => socket, _ => continue };
                let candidate = DiscoveredPeer { nodeId: node.clone(), address, displayName: displayName.clone() };
                valid = true;
                let rank = discoveryEndpointRank(*ip, mode);
                peers.insert((node.clone(), rank, candidate.address.clone()), candidate);
            }
        }
        if !valid { invalid += 1; }
    }
    operit_util::AppLogger::AppLogger::trace_detail("RuntimePeerService", &format!(
        "Peer discovery filtering local={local} paired={paired} invalid={invalid} candidates={}", peers.len()));
    peers.into_values().collect()
}

/// Prefer LAN IPv4, then routable IPv6, with loopback only as a last resort.
fn discoveryEndpointRank(ip: std::net::IpAddr, mode: &str) -> (u8, u8, String) {
    let family = if ip.is_loopback() { 3 } else if ip.is_ipv4() { 0 } else { 1 };
    let transport = match mode { "http" => 0, "ws" => 1, _ => 2 };
    (family, transport, ip.to_string())
}

#[cfg(test)]
mod discovery_ranking_tests {
    use super::{discoveryEndpointRank, BTreeSet};
    /// Keeps different unpaired nodes distinct even when their display names match.
    #[test]
    fn groups_addresses_and_transports_by_node_not_display_name() {
        use operit_host_api::ServiceDiscovery::DiscoveredService;
        let record = |node: &str, addresses: &[&str]| DiscoveredService {
            fullName: "test".into(), hostname: "test.local.".into(), port: 37195,
            addresses: addresses.iter().map(|ip| ip.parse().unwrap()).collect(),
            properties: [("nodeId".into(), node.into()), ("displayName".into(), "Same name".into()),
                ("transports".into(), "ws,http,tcp".into())].into_iter().collect(),
        };
        let peers = super::discoveredPeers(vec![
            record("one", &["fd00::2", "fd00::3", "192.168.1.2", "fe80::1"]),
            record("one", &["192.168.1.2"]),
            record("two", &["fd00::4"]),
            record("self", &["192.168.1.9"]),
            record("invalid", &["::", "ff02::1", "fe80::2"]),
        ], "self", &BTreeSet::new());
        assert_eq!(peers.len(), 2);
        assert_eq!(peers[0].nodeId, "one");
        assert_eq!(peers[0].address, "http://192.168.1.2:37195/link");
        assert_eq!(peers[1].nodeId, "two");
        assert_eq!(peers[1].address, "http://[fd00::4]:37195/link");
    }
    /// Excludes all advertisements of paired nodes without excluding equal display names.
    #[test]
    fn excludes_paired_nodes_from_all_discovery_records() {
        use operit_host_api::ServiceDiscovery::DiscoveredService;
        let record = |node: &str, ip: &str| DiscoveredService {
            fullName: "test".into(), hostname: "test.local.".into(), port: 37195,
            addresses: vec![ip.parse().unwrap()],
            properties: [("nodeId".into(), node.into()), ("displayName".into(), "Same name".into()),
                ("transports".into(), "tcp,http,ws".into())].into_iter().collect(),
        };
        let paired = ["paired".to_string()].into_iter().collect();
        let records = vec![record("paired", "192.168.1.2"), record("paired", "fd00::2"), record("new", "192.168.1.3")];
        let peers = super::discoveredPeers(records.clone(), "self", &paired);
        assert_eq!(peers.iter().map(|peer| peer.nodeId.as_str()).collect::<Vec<_>>(), vec!["new"]);
        assert_eq!(super::discoveredPeers(records, "self", &BTreeSet::new()).len(), 2);
    }

    /// Preserves endpoint ordering for unpaired nodes.
    #[test]
    fn prefers_lan_ipv4_over_ipv6_and_loopback() {
        let rank = |ip: &str| discoveryEndpointRank(ip.parse().unwrap(), "http");
        assert!(rank("192.168.1.2") < rank("fd00::2"));
        assert!(rank("fd00::2") < rank("127.0.0.1"));
    }

    /// Rejects incomplete advertisements rather than inventing a transport or device name.
    #[test]
    fn rejects_incomplete_advertisements() {
        use operit_host_api::ServiceDiscovery::DiscoveredService;
        let record = DiscoveredService {
            fullName: "test".into(), hostname: "test.local.".into(), port: 37195,
            addresses: vec!["192.168.8.2".parse().unwrap()],
            properties: [("nodeId".into(), "peer".into()), ("displayName".into(), "Peer".into()),
                ("transports".into(), "http".into())].into(),
        };
        for key in ["nodeId", "displayName", "transports"] {
            let mut incomplete = record.clone();
            incomplete.properties.remove(key);
            assert!(super::discoveredPeers(vec![incomplete], "self", &BTreeSet::new()).is_empty());
        }
        let mut invalid = record;
        invalid.port = 0;
        assert!(super::discoveredPeers(vec![invalid], "self", &BTreeSet::new()).is_empty());
    }
}

/// Host bind failures currently cross the PeerLink boundary as strings.
fn isAddressInUse(message: &str) -> bool {
    let message = message.to_ascii_lowercase();
    message.contains("address already in use") || message.contains("os error 48")
        || message.contains("os error 98") || message.contains("os error 10048")
}

/// Allows discovered network coordinates to repair saved routes across LAN and rendezvous carriers.
fn isDiscoverableTransport(transport: PeerTransport) -> bool {
    isNetworkTransport(transport) || transport == PeerTransport::Relay
}

fn isNetworkTransport(transport: PeerTransport) -> bool {
    matches!(transport, PeerTransport::Http | PeerTransport::WebSocket | PeerTransport::Tcp)
}

#[cfg(test)]
mod online_direction_tests {
    use super::*;
    #[test]
    fn inbound_peer_is_not_offline_just_because_reverse_pairing_is_missing() {
        let missing = CoreLinkError::new("PEER_OUTBOUND_NOT_AUTHORIZED", "No current outbound authorization for node");
        assert!(!failureProvesPeerUnavailable(&missing));
        assert!(failureProvesPeerUnavailable(&error("Connection refused")));
    }
}

#[cfg(test)]
mod serial_response_deadline_tests {
    use super::*;
    struct SilentPeer { endpoint: PeerEndpoint, sends: Arc<std::sync::atomic::AtomicUsize> }
    #[async_trait]
    impl PeerConnection for SilentPeer {
        fn source(&self) -> &PeerEndpoint { &self.endpoint }
        fn target(&self) -> &PeerEndpoint { &self.endpoint }
        fn transport(&self) -> PeerTransport { PeerTransport::Serial }
        async fn send(&self, _: PeerMessage) -> Result<(), String> {
            self.sends.fetch_add(1, std::sync::atomic::Ordering::SeqCst); Ok(())
        }
        async fn receive(&self) -> Result<Option<PeerMessage>, String> { std::future::pending().await }
        async fn close(&self) {}
    }
    #[tokio::test]
    async fn lost_serial_handshake_response_returns_an_error_without_retransmission() {
        let sends = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let raw: Arc<dyn PeerConnection> = Arc::new(SilentPeer {
            sends: sends.clone(),
            endpoint: PeerEndpoint { nodeId: "silent-board".into(), address: "test-uart".into() },
        });
        let host = HostManager {
            hostRuntimeTaskSchedulerHost: Some(Arc::new(operit_host_native_common::NativeHostRuntimeTaskSchedulerHost)),
            ..HostManager::default()
        };
        let response = tokio::time::timeout(std::time::Duration::from_secs(6),
            rawCall::<_, CoreValue>(&host, &raw, "hello", &CoreValue::Null)).await
            .expect("handshake has its own bounded response deadline");
        assert!(response.unwrap_err().message.contains("Serial pairing response timed out"));
        assert_eq!(sends.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
}


#[cfg(test)]
mod single_channel_tests {
    use super::*;
    use operit_host_api::{
        HostError, HostResult, HostRuntimeAsyncTask, HostRuntimeTask, HostRuntimeTaskSchedulerHost,
        HostRuntimeTurnFuture,
    };
    use std::sync::Mutex as StdMutex;

    /// 只入队、不执行：被调度的任务永不运行，通道保持"可用"，测试线程上也不需要
    /// 任何 Tokio 运行时。时钟允许测试推进以覆盖协议退避窗口。
    struct QueuedScheduler { tasks: StdMutex<Vec<HostRuntimeAsyncTask>>, now: StdMutex<u64> }
    impl Default for QueuedScheduler {
        fn default() -> Self { Self { tasks: StdMutex::default(), now: StdMutex::new(100) } }
    }
    impl QueuedScheduler {
        fn advanceTime(&self, delta: u64) { *self.now.lock().unwrap() += delta; }
    }
    impl operit_host_api::HostRuntimeTaskSchedulerHost for QueuedScheduler {
        fn monotonicTimeMillis(&self) -> HostResult<u64> { Ok(*self.now.lock().unwrap()) }
        fn scheduleHostRuntimeAsyncTask(&self, _: &str, task: HostRuntimeAsyncTask) -> HostResult<()> {
            self.tasks.lock().unwrap().push(task); Ok(())
        }
        fn scheduleHostRuntimeCooperativeAsyncTask(&self, _: &str, task: HostRuntimeAsyncTask) -> HostResult<()> {
            self.tasks.lock().unwrap().push(task); Ok(())
        }
        fn scheduleHostRuntimeTask(&self, _: &str, _: HostRuntimeTask) -> HostResult<()> { unreachable!() }
        fn scheduleDelayedHostRuntimeTask(&self, _: &str, _: u64, _: HostRuntimeTask) -> HostResult<()> { unreachable!() }
        fn waitForHostRuntimeDelay(&self, _: u64) -> HostRuntimeTurnFuture { unreachable!() }
    }

    /// 路由在这组测试里不会被真正触达，占位即可。
    struct NoRouter;
    #[async_trait::async_trait(?Send)]
    impl PeerRouter for NoRouter {
        fn localNodeId(&self) -> String { "self".into() }
        async fn routedCall(&self, _: String, r: RoutedCoreRequest<CoreCallRequest>) -> CoreCallResponse {
            CoreCallResponse { requestId: r.payload.requestId, result: Err(CoreLinkError::new("UNUSED", "no router in this test")) }
        }
        async fn routedWatchSnapshot(&self, _: String, _: RoutedCoreRequest<CoreWatchRequest>) -> Result<CoreEvent, CoreLinkError> { unreachable!() }
        async fn routedWatch(&self, _: String, _: RoutedCoreRequest<CoreWatchRequest>) -> Result<CoreEventStream, CoreLinkError> { unreachable!() }
        async fn routedOpenPush(&self, _: String, _: RoutedCoreRequest<CorePushRequest>) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> { unreachable!() }
        fn spaceChannelScope(&self, _: &str) -> Result<Option<String>, CoreLinkError> { Ok(Some("test-space".into())) }
    }

    /// 永不收发的连接：读循环停在 receive 上，通道不会失败。
    struct SilentPeer(PeerEndpoint);
    #[async_trait::async_trait]
    impl PeerConnection for SilentPeer {
        fn source(&self) -> &PeerEndpoint { &self.0 }
        fn target(&self) -> &PeerEndpoint { &self.0 }
        fn transport(&self) -> PeerTransport { PeerTransport::WebSocket }
        async fn send(&self, _: PeerMessage) -> Result<(), String> { unreachable!() }
        async fn receive(&self) -> Result<Option<PeerMessage>, String> { unreachable!() }
        async fn close(&self) {}
    }

    #[derive(Default)]
    struct Storage(Mutex<BTreeMap<String, Vec<u8>>>, crate::TestTransactionJournal::TestTransactionJournal);
    impl operit_host_api::RuntimeStorageHost for Storage {
        fn openTransactionDatabase(&self, path: &str) -> operit_host_api::HostResult<Box<dyn operit_host_api::RuntimeSqliteConnection>> { self.1.open(path) }
        /// Confirms synchronous in-memory publication without copying or rewriting bytes.
        fn flushFile(&self, path: &str) -> operit_host_api::HostResult<()> {
            if !self.exists(path)? {
                return Err(operit_host_api::HostError::new("runtime storage entry not found"));
            }
            Ok(())
        }

        fn runtimeRootDir(&self) -> Option<std::path::PathBuf> { None }
        fn workspaceRootDir(&self) -> Option<std::path::PathBuf> { None }
        fn readBytes(&self, p: &str) -> HostResult<Vec<u8>> { self.0.lock().unwrap().get(p).cloned().ok_or_else(|| HostError::new("missing")) }
        /// Atomically publishes one complete in-memory test entry.
        fn writeBytesAtomically(&self, path: &str, content: &[u8]) -> operit_host_api::HostResult<()> {
            self.writeBytes(path, content)
        }

        fn writeBytes(&self, p: &str, b: &[u8]) -> HostResult<()> { self.0.lock().unwrap().insert(p.into(), b.into()); Ok(()) }
        fn appendBytes(&self, p: &str, b: &[u8]) -> HostResult<()> { self.0.lock().unwrap().entry(p.into()).or_default().extend_from_slice(b); Ok(()) }
        fn delete(&self, p: &str, _: bool) -> HostResult<()> { self.0.lock().unwrap().remove(p); Ok(()) }
        fn exists(&self, p: &str) -> HostResult<bool> { Ok(self.0.lock().unwrap().contains_key(p)) }
        fn list(&self, p: &str) -> HostResult<Vec<operit_host_api::RuntimeStorageEntry>> { Ok(self.0.lock().unwrap().iter().filter(|(k, _)| k.starts_with(p)).map(|(k, v)| operit_host_api::RuntimeStorageEntry { path: k.clone(), isDirectory: false, size: v.len() as i64 }).collect()) }
    }

    /// Creates isolated storage and a router using the native test scheduler.
    pub(super) fn service() -> HostRuntimePeerService {
        serviceWithScheduler(Arc::new(operit_host_native_common::NativeHostRuntimeTaskSchedulerHost))
    }

    /// Creates a peer service whose task queue can be controlled by the caller.
    pub(super) fn serviceWithScheduler(scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>) -> HostRuntimePeerService {
        static ROUTER: std::sync::OnceLock<Arc<NoRouter>> = std::sync::OnceLock::new();
        let router: Arc<dyn PeerRouter> = ROUTER.get_or_init(|| Arc::new(NoRouter)).clone();
        let storage = Arc::new(Storage::default());
        let _ = operit_store::CoreSpaceStore::CoreSpaceStore::newNodeLocal(storage.clone()).initialize();
        HostRuntimePeerService { state: Arc::new(State {
            limits: PeerRuntimeLimits::default(),
            #[cfg(feature = "peer-directory")]
            directoryStart: directory::startServer,
            host: Arc::new(HostManager {
                runtimeStorageHost: Some(storage.clone()),
                hostRuntimeTaskSchedulerHost: Some(scheduler),
                ..HostManager::default()
            }),
            link: Arc::new(HostPeerLink::default()),
            store: PeerStateStore::new(storage),
            nodeId: "self".into(),
            info: LinkDeviceInfo { platform: "test".into(), model: "test".into(), customName: None, pairingIncarnation: None },
            router: Arc::downgrade(&router),
            listeners: AsyncMutex::default(), connections: Default::default(), channels: Default::default(),
            advertisements: Default::default(), slots: Arc::new(tokio::sync::Semaphore::new(2)),
            connectionSlots: Arc::new(tokio::sync::Semaphore::new(32)),
            automaticSlots: Arc::new(tokio::sync::Semaphore::new(4)), mesh: Default::default(),
            active: Default::default(), changes: broadcast::channel(32).0,
            availability: Default::default(), reconnect: Arc::default(),
            lifecycle: AsyncMutex::new(()), mutation: Mutex::new(()),
            connectLocks: Default::default(),
            protocolFailures: Default::default(),
            enrollment: AsyncMutex::new(()),
            discovery: discovery::DiscoveryState::default(),
            pairingThrottle: AsyncMutex::new(PairingThrottle::default()),
            invitation: Default::default(),
            iceQr: AsyncMutex::new(None),
        })}
    }

    /// Creates an idle channel whose Host tasks remain under test control.
    fn callableChannel() -> Arc<MultiplexedChannel> {
        let scheduler = Arc::new(QueuedScheduler::default());
        let encrypted = Channel::new(
            Arc::new(SilentPeer(PeerEndpoint { nodeId: "peer".into(), address: "unused".into() })),
            &[7; 32], b"test", false, operit_peer_link::DEFAULT_MAX_PEER_MESSAGE_BYTES).unwrap();
        let side = dispatch::InboundSide::new(service(), "peer".into(), "test".into(), dispatch::Authorization::Inbound);
        MultiplexedChannel::start(encrypted, scheduler, side, || {}).unwrap()
    }

    /// Protocol rejection prevents every subsequent acquisition from scheduling transport work.
    #[tokio::test]
    async fn incompatible_peers_remain_unavailable_without_repeated_dialing() {
        for protocol in [None, Some(crate::PeerProtocol::PeerProtocol { version: crate::PeerProtocol::VERSION - 1 })] {
            let scheduler = Arc::new(QueuedScheduler::default());
            let service = serviceWithScheduler(scheduler.clone());
            let failure = crate::PeerProtocol::PeerProtocol::requireAdvertised(protocol.as_ref(), "received hello reply").unwrap_err();
            let mut changes = service.subscribePeerChanges();
            service.recordPeerProtocolFailure("peer", &failure);
            changes.try_recv().unwrap();
            for _ in 0..3 {
                assert_eq!(service.acquireChannel("peer").await.err().unwrap(), failure);
            }
            assert!(scheduler.tasks.lock().unwrap().is_empty());
            assert!(service.activePeerNodeIds().unwrap().is_empty());
            assert_eq!(service.peerProtocolFailures()["peer"], failure);
            service.clearPeerProtocolFailure("peer");
            assert!(service.requirePeerProtocolAllowed("peer").is_ok());
        }
    }

    /// A protocol pause expires with bounded exponential backoff instead of waiting for an operator.
    #[tokio::test]
    async fn protocol_rejection_pause_expires_with_growing_backoff() {
        let scheduler = Arc::new(QueuedScheduler::default());
        let service = serviceWithScheduler(scheduler.clone());
        let failure = crate::PeerProtocol::PeerProtocol::requireAdvertised(
            Some(&crate::PeerProtocol::PeerProtocol { version: crate::PeerProtocol::VERSION - 1 }),
            "received hello reply").unwrap_err();
        service.recordPeerProtocolFailure("peer", &failure);
        assert_eq!(service.peerProtocolFailures()["peer"], failure);
        assert_eq!(service.requirePeerProtocolAllowed("peer").unwrap_err(), failure);
        scheduler.advanceTime(29_999);
        assert_eq!(service.requirePeerProtocolAllowed("peer").unwrap_err(), failure);
        scheduler.advanceTime(1);
        assert!(service.requirePeerProtocolAllowed("peer").is_ok());
        assert!(service.peerProtocolFailures().is_empty());
        service.recordPeerProtocolFailure("peer", &failure);
        scheduler.advanceTime(59_999);
        assert_eq!(service.requirePeerProtocolAllowed("peer").unwrap_err(), failure);
        scheduler.advanceTime(1);
        assert!(service.requirePeerProtocolAllowed("peer").is_ok());
    }

    /// An explicit reconnect clears the cached pause and schedules a fresh handshake.
    #[tokio::test]
    async fn explicit_reconnect_clears_protocol_pause_and_schedules_a_dial() {
        let scheduler = Arc::new(QueuedScheduler::default());
        let service = serviceWithScheduler(scheduler.clone());
        let failure = crate::PeerProtocol::PeerProtocol::requireAdvertised(None, "received hello reply").unwrap_err();
        service.recordPeerProtocolFailure("peer", &failure);
        let mut attempt = Box::pin(RuntimePeerService::connectPeer(&service, "peer"));
        assert!(futures_util::poll!(&mut attempt).is_pending());
        assert!(service.peerProtocolFailures().is_empty());
        assert_eq!(scheduler.tasks.lock().unwrap().len(), 1);
        drop(attempt);
    }

    /// An authenticated replacement clears rejection while transient network faults never latch it.
    #[tokio::test]
    async fn compatible_incoming_channels_restore_protocol_availability() {
        let service = service();
        service.recordPeerProtocolFailure("peer", &CoreLinkError::new("PEER_CONNECT_TIMEOUT", "temporary"));
        assert!(service.peerProtocolFailures().is_empty());
        service.recordPeerProtocolFailure("peer", &CoreLinkError::new("PEER_PROTOCOL_MISMATCH", "incompatible"));
        let channel = callableChannel();
        service.registerChannel("peer", &channel).unwrap();
        assert!(service.peerProtocolFailures().is_empty());
        assert!(Arc::ptr_eq(&service.acquireChannel("peer").await.unwrap(), &channel));
        service.recordPeerProtocolFailure("peer", &CoreLinkError::new("PEER_PROTOCOL_MISMATCH", "stale attempt"));
        assert!(service.peerProtocolFailures().is_empty());
    }

    /// A caller cancelled before dispatch cannot open transport or execute its queued request.
    #[tokio::test]
    async fn cancelled_queued_call_releases_host_work_without_delivery() {
        let scheduler = Arc::new(QueuedScheduler::default());
        let service = serviceWithScheduler(scheduler.clone());
        let request = RoutedCoreRequest { spaceId: "test-space".into(), originNodeId: "self".into(),
            targetNodeId: "peer".into(), ttl: 0, routeKind: operit_link::RoutedCoreRequestKind::Target,
            payload: CoreCallRequest::new("cancelled", "native.device", "write", CoreValue::Null) };
        let mut call = Box::pin(service.call("peer", request));
        assert!(futures_util::poll!(&mut call).is_pending());
        assert_eq!(scheduler.tasks.lock().unwrap().len(), 1);
        drop(call);
        let task = scheduler.tasks.lock().unwrap().pop().unwrap();
        task().await;
        assert!(scheduler.tasks.lock().unwrap().is_empty());
        assert!(service.state.connectLocks.load().is_empty());
        assert!(service.state.active.load().is_empty());
    }

    /// Concurrent operations reuse the inbound carrier even beyond the deleted pool threshold.
    #[tokio::test]
    async fn all_operations_share_one_channel_and_a_second_carrier_is_rejected() {
        let service = service();
        let channel = callableChannel();
        service.registerChannel("p1", &channel).unwrap();
        let calls = (0..64).map(|_| service.acquireChannel("p1"));
        for result in futures_util::future::join_all(calls).await {
            assert!(Arc::ptr_eq(&result.unwrap(), &channel));
        }
        assert_eq!(service.channelCount("p1").await, 1);
        let second = callableChannel();
        assert_eq!(service.registerChannel("p1", &second).unwrap_err().code, "PEER_CHANNEL_EXISTS");
        assert!(Arc::ptr_eq(&service.peerChannel("p1").unwrap(), &channel));
    }

    /// A Space client cannot silently move from its original carrier to a replacement.
    #[tokio::test]
    async fn replacing_the_only_channel_invalidates_existing_space_clients() {
        let service = service();
        let first = callableChannel();
        service.registerChannel("p1", &first).unwrap();
        let client = service.spaceClient().unwrap();
        first.close().await;
        let replacement = callableChannel();
        service.registerChannel("p1", &replacement).unwrap();
        let result = client.call(CoreCallRequest::new("old", "test", "read", CoreValue::Null)).await;
        assert_eq!(result.result.unwrap_err().code, "SPACE_ENTRY_CHANGED");
    }

    /// Updates only the existing pairing record and reuses the same authenticated channel.
    #[tokio::test]
    async fn operator_endpoint_update_preserves_the_only_channel() {
        let service = service();
        let record = StoredOutbound {
            endpoint: "ws://10.0.0.1:37195/link".into(), sessionId: "s1".into(),
            deviceId: "self".into(), peerNodeId: "p1".into(), peerDeviceInfo: service.state.info.clone(),
            pairingServiceVersion: PAIRING_SERVICE_VERSION, sessionSecret: BASE64.encode([9u8; 32]),
            transport: "ws".into(),
        };
        service.state.store.putRecord(RUNTIME_LINK_ACCESS_OUTBOUND_SESSIONS_PATH, "s1", &record).unwrap();
        let channel = callableChannel();
        service.registerChannel("p1", &channel).unwrap();
        service.updatePeerEndpoint("p1", " https://peer.example:8443/operit/link ", Some(PeerTransport::Tcp)).await.unwrap();
        let updated = service.outbound("p1").unwrap();
        assert_eq!(updated.endpoint, "https://peer.example:8443/operit/link");
        assert_eq!(updated.transport, "http");
        assert_eq!(updated.sessionId, record.sessionId);
        assert_eq!(updated.sessionSecret, record.sessionSecret);
        assert!(Arc::ptr_eq(&service.peerChannel("p1").unwrap(), &channel));
        assert_eq!(service.channelCount("p1").await, 1);
        service.updatePeerEndpoint("p1", "peer.example:8444", None).await.unwrap();
        assert_eq!(service.outbound("p1").unwrap().transport, "http");
        assert!(service.updatePeerEndpoint("p1", "host:0", None).await.is_err());
        assert_eq!(service.outbound("p1").unwrap().endpoint, "peer.example:8444");
        assert_eq!(service.updatePeerEndpoint("stranger", "host:37195", None).await.unwrap_err().code,
            "PEER_OUTBOUND_NOT_AUTHORIZED");
        assert_eq!(service.state.store.records::<StoredOutbound>(RUNTIME_LINK_ACCESS_OUTBOUND_SESSIONS_PATH).unwrap().len(), 1);
    }

    /// Publishes inbound channel arrival and loss through the unified availability projection.
    #[tokio::test]
    async fn inbound_channel_announces_reachability() {
        let service = service();
        let mut changes = service.subscribePeerChanges();
        let channel = callableChannel();
        assert!(!service.activePeerNodeIds().unwrap().contains("p1"));
        service.registerChannel("p1", &channel).unwrap();
        assert!(service.activePeerNodeIds().unwrap().contains("p1"));
        changes.try_recv().unwrap();
        service.disconnectPeer("p1").await.unwrap();
        assert!(!service.activePeerNodeIds().unwrap().contains("p1"));
        changes.try_recv().unwrap();
    }

    /// Rejects invalid operator endpoints before any record is written.
    #[test]
    fn operator_endpoint_parsing_rejects_malformed_addresses() {
        for bad in ["", "   ", "ws://", "ws://host", "host:", "host:0", "host:notaport",
            "ftp://host:37195/link", "[fd00::1:37195", "ws://[fd00::1]/link"] {
            assert!(parseOperatorEndpoint(bad).is_err(), "{bad} must be rejected");
        }
    }

    /// Normalizes supported endpoint schemes and bracketed IPv6 authorities.
    #[test]
    fn operator_endpoint_parsing_normalizes_accepted_forms() {
        let parsed = parseOperatorEndpoint("ws://10.0.0.5:37195").unwrap();
        assert_eq!(parsed.rendered, "ws://10.0.0.5:37195/link");
        assert_eq!(parsed.transport, Some(PeerTransport::WebSocket));
        let parsed = parseOperatorEndpoint("10.0.0.5:37195").unwrap();
        assert_eq!(parsed.rendered, "10.0.0.5:37195");
        assert_eq!(parsed.transport, None);
        let parsed = parseOperatorEndpoint("wss://[fd00::1]:8443/operit").unwrap();
        assert_eq!(parsed.rendered, "wss://[fd00::1]:8443/operit");
        assert_eq!(parsed.transport, Some(PeerTransport::WebSocket));
        let parsed = parseOperatorEndpoint("tcp://10.0.0.5:37195").unwrap();
        assert_eq!(parsed.rendered, "tcp://10.0.0.5:37195");
        assert_eq!(parsed.transport, Some(PeerTransport::Tcp));
    }

    /// A forwarding call waits for a later request on the same carrier to complete.
    struct WaitingRouter { entered: tokio::sync::Notify, release: tokio::sync::Notify }
    #[async_trait::async_trait(?Send)]
    impl PeerRouter for WaitingRouter {
        fn localNodeId(&self) -> String { "self".into() }
        async fn routedCall(&self, _: String, r: RoutedCoreRequest<CoreCallRequest>) -> CoreCallResponse {
            if r.payload.methodName == "wait" {
                self.entered.notify_one();
                self.release.notified().await;
            } else { self.release.notify_one(); }
            CoreCallResponse::ok(r.payload.requestId, r.payload.args)
        }
        async fn routedWatchSnapshot(&self, _: String, _: RoutedCoreRequest<CoreWatchRequest>) -> Result<CoreEvent, CoreLinkError> { unreachable!() }
        async fn routedWatch(&self, _: String, _: RoutedCoreRequest<CoreWatchRequest>) -> Result<CoreEventStream, CoreLinkError> {
            self.entered.notify_one();
            self.release.notified().await;
            Ok(CoreEventStream::channel().1)
        }
        async fn routedOpenPush(&self, _: String, _: RoutedCoreRequest<CorePushRequest>) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> { unreachable!() }
        fn spaceChannelScope(&self, _: &str) -> Result<Option<String>, CoreLinkError> { Ok(None) }
    }

    struct MemoryPeer {
        endpoint: PeerEndpoint,
        tx: tokio::sync::mpsc::UnboundedSender<PeerMessage>,
        rx: AsyncMutex<tokio::sync::mpsc::UnboundedReceiver<PeerMessage>>,
    }
    #[async_trait::async_trait]
    impl PeerConnection for MemoryPeer {
        fn source(&self) -> &PeerEndpoint { &self.endpoint }
        fn target(&self) -> &PeerEndpoint { &self.endpoint }
        fn transport(&self) -> PeerTransport { PeerTransport::Tcp }
        async fn send(&self, message: PeerMessage) -> Result<(), String> { self.tx.send(message).map_err(|e| e.to_string()) }
        async fn receive(&self) -> Result<Option<PeerMessage>, String> { Ok(self.rx.lock().await.recv().await) }
        async fn close(&self) {}
    }

    /// Both initial pairings and credential reconnects reject an incompatible
    /// protocol before creating pending state or looking up saved credentials.
    #[tokio::test]
    async fn protocol_version_is_checked_for_pairing_and_session_reconnect() {
        for purpose in ["start", "finish", "session"] {
            for protocol in [None,
                Some(crate::PeerProtocol::PeerProtocol { version: crate::PeerProtocol::VERSION - 1 }),
                Some(crate::PeerProtocol::PeerProtocol { version: crate::PeerProtocol::VERSION + 1 })] {
                let expected = if protocol.is_none() { "PEER_PROTOCOL_UPGRADE_REQUIRED" } else { "PEER_PROTOCOL_MISMATCH" };
                let (incoming, receive) = tokio::sync::mpsc::unbounded_channel();
                let (send, mut outgoing) = tokio::sync::mpsc::unbounded_channel();
                let raw: Arc<dyn PeerConnection> = Arc::new(MemoryPeer {
                    endpoint: PeerEndpoint { nodeId: "peer".into(), address: "memory".into() },
                    tx: send, rx: AsyncMutex::new(receive),
                });
                let hello = Hello { protocol, version: PAIRING_SERVICE_VERSION, nodeId: "peer".into(),
                    maxFrameBytes: operit_peer_link::DEFAULT_MAX_PEER_MESSAGE_BYTES,
                    expectedNodeId: "self".into(), info: LinkDeviceInfo { platform: "edge".into(), model: "sensor".into(), customName: None, pairingIncarnation: None },
                    public: vec![0;32], purpose: purpose.into(), sessionId: "test".into(), duplex: true,
                    invitationId: None, pairingProtocol: Some(PAIRING_PROTOCOL_VERSION) };
                incoming.send(PeerMessage::Request(CoreLinkRequest::Call(CoreCallRequest::new(
                    "version-check", HANDSHAKE, "hello", toCoreValue(hello).unwrap())))).unwrap();
                service().serve(raw).await.unwrap();
                match outgoing.recv().await.unwrap() {
                    PeerMessage::Response(CoreLinkResponse::Call(reply)) => assert_eq!(reply.result.unwrap_err().code, expected),
                    _ => panic!("expected an explicit protocol compatibility error"),
                }
            }
        }
    }

    /// Models synchronous persistence work inside an otherwise asynchronous routed Call.
    struct BlockingRouter {
        entered: tokio::sync::Notify,
        release: Mutex<std::sync::mpsc::Receiver<()>>,
        events: Mutex<Option<CoreEventStream>>,
    }

    #[async_trait::async_trait(?Send)]
    impl PeerRouter for BlockingRouter {
        /// Supplies the local identity required by the routed dispatcher.
        fn localNodeId(&self) -> String { "self".into() }
        /// Holds a synchronous operation until the test explicitly releases it.
        async fn routedCall(&self, _: String, request: RoutedCoreRequest<CoreCallRequest>) -> CoreCallResponse {
            self.entered.notify_one();
            self.release.lock().unwrap().recv_timeout(std::time::Duration::from_secs(5)).unwrap();
            CoreCallResponse::ok(request.payload.requestId, CoreValue::Null)
        }
        /// Rejects snapshots because the test only opens a live Watch.
        async fn routedWatchSnapshot(&self, _: String, _: RoutedCoreRequest<CoreWatchRequest>) -> Result<CoreEvent, CoreLinkError> { unreachable!() }
        /// Hands the dispatcher the single ordered stream controlled by the test.
        async fn routedWatch(&self, _: String, _: RoutedCoreRequest<CoreWatchRequest>) -> Result<CoreEventStream, CoreLinkError> {
            Ok(self.events.lock().unwrap().take().unwrap())
        }
        /// Rejects Push because the test exercises Call and Watch sharing one dispatcher.
        async fn routedOpenPush(&self, _: String, _: RoutedCoreRequest<CorePushRequest>) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> { unreachable!() }
        /// Leaves storage policy out of this dispatcher scheduling test.
        fn spaceChannelScope(&self, _: &str) -> Result<Option<String>, CoreLinkError> { Ok(None) }
    }

    /// A synchronous Call must not hold queued Watch events or completion on the same connection.
    #[tokio::test]
    async fn blocking_call_does_not_stall_watch_burst() {
        use std::time::Duration;
        let (release, blocked) = std::sync::mpsc::channel();
        let (events, stream) = CoreEventStream::channel();
        let router = Arc::new(BlockingRouter {
            entered: tokio::sync::Notify::new(), release: Mutex::new(blocked), events: Mutex::new(Some(stream)),
        });
        let mut service = service();
        Arc::get_mut(&mut service.state).unwrap().router = Arc::downgrade(&(router.clone() as Arc<dyn PeerRouter>));
        service.state.store.putRecord(RUNTIME_LINK_ACCESS_INBOUND_SESSIONS_PATH, "pairing", &StoredInbound { qrJoinConsent: None,
            deviceId: "p1".into(), deviceInfo: service.state.info.clone(),
            pairingServiceVersion: PAIRING_SERVICE_VERSION, sessionSecret: BASE64.encode([7; 32]),
        }).unwrap();
        let (requests, incoming) = tokio::sync::mpsc::unbounded_channel();
        let (responses, mut received) = tokio::sync::mpsc::unbounded_channel();
        let server = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(
                dispatch::serveIncoming(
                    dispatch::InboundSide::new(service, "p1".into(), "pairing".into(), dispatch::Authorization::Inbound),
                    futures_util::stream::unfold(incoming, |mut incoming| async move {
                        incoming.recv().await.map(|request| (crypto::EncodedMessage::new(PeerMessage::Request(request)), incoming))
                    }),
                    |batch| { responses.send(batch.into_iter().map(|bytes| PeerMessage::decode(&bytes).unwrap()).collect::<Vec<_>>()).unwrap(); std::future::ready(Ok(())) },
                )
            ).unwrap();
        });
        let watch = CoreWatchRequest::new("events", "test", "events", CoreValue::Null);
        requests.send(CoreLinkRequest::Watch(CoreLinkWatchRequest::Open(dispatch::routedWatch(RoutedCoreRequest {
            spaceId: "test".into(), originNodeId: "p1".into(), targetNodeId: "self".into(),
            ttl: 8, routeKind: RoutedCoreRequestKind::Target, payload: watch.clone(),
        }).unwrap()))).unwrap();
        let opened = tokio::time::timeout(Duration::from_secs(5), received.recv()).await.unwrap().unwrap();
        assert!(matches!(opened.as_slice(), [PeerMessage::Response(CoreLinkResponse::Watch { result: Ok(CoreLinkWatchResponse::Opened), .. })]));
        requests.send(CoreLinkRequest::Call(dispatch::routedCall(RoutedCoreRequest {
            spaceId: "test".into(), originNodeId: "p1".into(), targetNodeId: "self".into(),
            ttl: 8, routeKind: RoutedCoreRequestKind::Target,
            payload: CoreCallRequest::new("slow", "test", "syncApplyOperations", CoreValue::Null),
        }).unwrap())).unwrap();
        tokio::time::timeout(Duration::from_secs(5), router.entered.notified()).await.unwrap();
        for index in 0..=128 {
            events.send(CoreEvent {
                requestId: Some(watch.requestId.clone()), target: watch.target.clone(), propertyName: watch.propertyName.clone(),
                kind: if index == 128 { CoreEventKind::Completed } else { CoreEventKind::Changed },
                value: CoreValue::String(index.to_string()),
            }).unwrap();
        }
        let drained = tokio::time::timeout(Duration::from_millis(500), async {
            let mut next = 0;
            while next <= 128 {
                for response in received.recv().await.unwrap() {
                    if let PeerMessage::Response(CoreLinkResponse::Watch { result: Ok(CoreLinkWatchResponse::Event(event)), .. }) = response {
                        assert_eq!(event.value, CoreValue::String(next.to_string()));
                        assert_eq!(event.kind, if next == 128 { CoreEventKind::Completed } else { CoreEventKind::Changed });
                        next += 1;
                    }
                }
            }
        }).await;
        // Always release the synchronous operation, including on the failing implementation.
        release.send(()).unwrap();
        let replied = tokio::time::timeout(Duration::from_secs(5), async {
            while let Some(batch) = received.recv().await {
                for response in batch {
                    if let PeerMessage::Response(CoreLinkResponse::Call(response)) = response {
                        assert_eq!(response.requestId.0, "slow");
                        assert_eq!(response.result.unwrap(), CoreValue::Null);
                        return;
                    }
                }
            }
            panic!("the completed Call lost its response");
        }).await;
        drop(requests);
        server.join().unwrap();
        assert!(drained.is_ok(), "the synchronous Call held the Watch burst until its own completion");
        replied.unwrap();
    }

    /// A stalled reply writer must not prevent ordered Watch cancellation on the same carrier.
    #[tokio::test]
    async fn blocked_writer_keeps_dispatching_ordered_control() {
        use std::time::Duration;
        let (_release_call, blocked) = std::sync::mpsc::channel();
        let (_events, stream) = CoreEventStream::channel();
        let closed = Arc::new(tokio::sync::Notify::new());
        let signal = closed.clone();
        let router = Arc::new(BlockingRouter {
            entered: tokio::sync::Notify::new(), release: Mutex::new(blocked),
            events: Mutex::new(Some(stream.withOnClose(move || signal.notify_one()))),
        });
        let mut service = service();
        Arc::get_mut(&mut service.state).unwrap().router = Arc::downgrade(&(router.clone() as Arc<dyn PeerRouter>));
        service.state.store.putRecord(RUNTIME_LINK_ACCESS_INBOUND_SESSIONS_PATH, "pairing", &StoredInbound { qrJoinConsent: None,
            deviceId: "p1".into(), deviceInfo: service.state.info.clone(),
            pairingServiceVersion: PAIRING_SERVICE_VERSION, sessionSecret: BASE64.encode([7; 32]),
        }).unwrap();
        let (requests, incoming) = tokio::sync::mpsc::unbounded_channel();
        let writing = Arc::new(tokio::sync::Notify::new());
        let gate = Arc::new(tokio::sync::Semaphore::new(0));
        let started = writing.clone(); let paused = gate.clone();
        let server = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(
                dispatch::serveIncoming(
                    dispatch::InboundSide::new(service, "p1".into(), "pairing".into(), dispatch::Authorization::Inbound),
                    futures_util::stream::unfold(incoming, |mut incoming| async move {
                        incoming.recv().await.map(|request| (crypto::EncodedMessage::new(PeerMessage::Request(request)), incoming))
                    }),
                    move |_batch| { let started = started.clone(); let paused = paused.clone(); async move {
                        started.notify_one(); paused.acquire().await.unwrap().forget(); Ok(())
                    } },
                )
            ).unwrap();
        });
        let watch = CoreWatchRequest::new("events", "test", "events", CoreValue::Null);
        requests.send(CoreLinkRequest::Watch(CoreLinkWatchRequest::Open(dispatch::routedWatch(RoutedCoreRequest {
            spaceId: "test".into(), originNodeId: "p1".into(), targetNodeId: "self".into(),
            ttl: 8, routeKind: RoutedCoreRequestKind::Target, payload: watch,
        }).unwrap()))).unwrap();
        tokio::time::timeout(Duration::from_secs(5), writing.notified()).await.unwrap();
        requests.send(CoreLinkRequest::Watch(CoreLinkWatchRequest::Close { requestId: CoreRequestId::new("events") })).unwrap();
        let cancelled = tokio::time::timeout(Duration::from_millis(500), closed.notified()).await;
        drop(requests); gate.add_permits(64); server.join().unwrap();
        assert!(cancelled.is_ok(), "slow output blocked incoming ordered cancellation");
    }

    #[tokio::test]
    async fn forwarded_call_does_not_block_the_call_that_releases_it() {
        independentCallWhileWaiting(false).await;
    }

    #[tokio::test]
    async fn opening_watch_does_not_block_the_call_that_releases_it() {
        independentCallWhileWaiting(true).await;
    }

    async fn independentCallWhileWaiting(watch: bool) {
        let router = Arc::new(WaitingRouter { entered: tokio::sync::Notify::new(), release: tokio::sync::Notify::new() });
        let mut service = service();
        Arc::get_mut(&mut service.state).unwrap().router = Arc::downgrade(&(router.clone() as Arc<dyn PeerRouter>));
        service.state.store.putRecord(RUNTIME_LINK_ACCESS_INBOUND_SESSIONS_PATH, "pairing", &StoredInbound { qrJoinConsent: None,
            deviceId: "p1".into(), deviceInfo: service.state.info.clone(),
            pairingServiceVersion: PAIRING_SERVICE_VERSION, sessionSecret: BASE64.encode([7; 32]),
        }).unwrap();
        let (atx, arx) = tokio::sync::mpsc::unbounded_channel();
        let (btx, brx) = tokio::sync::mpsc::unbounded_channel();
        let channel = |tx, rx, client| Channel::new(Arc::new(MemoryPeer {
            endpoint: PeerEndpoint { nodeId: "test".into(), address: "memory".into() }, tx, rx: AsyncMutex::new(rx),
        }), &[7; 32], b"forwarding", client, operit_peer_link::DEFAULT_MAX_PEER_MESSAGE_BYTES).unwrap();
        let (client, server) = (channel(atx, brx, true), channel(btx, arx, false));
        let request = |method: &str| {
            let payload = CoreCallRequest::new(method, "test", method, CoreValue::Null);
            let routed = RoutedCoreRequest { spaceId: "test".into(), originNodeId: "p1".into(), targetNodeId: "self".into(),
                ttl: 8, routeKind: RoutedCoreRequestKind::Target, payload };
            PeerMessage::Request(CoreLinkRequest::Call(dispatch::routedCall(routed).unwrap()))
        };
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            let calls = async {
                let first = if watch {
                    let routed = RoutedCoreRequest { spaceId: "test".into(), originNodeId: "p1".into(), targetNodeId: "self".into(),
                        ttl: 8, routeKind: RoutedCoreRequestKind::Target, payload: CoreWatchRequest::new("wait", "test", "wait", CoreValue::Null) };
                    PeerMessage::Request(CoreLinkRequest::Watch(CoreLinkWatchRequest::Open(dispatch::routedWatch(routed).unwrap())))
                } else { request("wait") };
                client.send(first).await.unwrap();
                router.entered.notified().await;
                client.send(request("release")).await.unwrap();
                let mut ids = BTreeSet::new();
                while ids.len() < 2 {
                    let id = match client.receive().await.unwrap() {
                        Some(PeerMessage::Response(CoreLinkResponse::Call(r))) => { assert!(r.result.is_ok()); r.requestId },
                        Some(PeerMessage::Response(CoreLinkResponse::Watch { requestId, result: Ok(CoreLinkWatchResponse::Opened) })) => requestId,
                        Some(PeerMessage::Response(CoreLinkResponse::Watch { .. })) => continue,
                        _ => panic!("operation response"),
                    };
                    ids.insert(id.0);
                }
                assert_eq!(ids, BTreeSet::from(["wait".into(), "release".into()]));
            };
            tokio::select! {
                result = dispatch::serve(service, server, "p1".into(), "pairing".into()) => panic!("dispatcher stopped: {result:?}"),
                _ = calls => {},
            }
        }).await.expect("a forwarding call must not serialize unrelated calls behind it");
    }

}


#[cfg(test)]
mod handshake_response_tests {
    use super::*;
    enum Outcome { Closed, WrongId, Denied, Accepted, ProtocolMismatch }
    struct ReplyPeer {
        endpoint: PeerEndpoint,
        outcome: Outcome,
        id: Mutex<Option<CoreRequestId>>,
    }
    #[async_trait]
    impl PeerConnection for ReplyPeer {
        fn source(&self) -> &PeerEndpoint { &self.endpoint }
        fn target(&self) -> &PeerEndpoint { &self.endpoint }
        fn transport(&self) -> PeerTransport { PeerTransport::Tcp }
        async fn send(&self, message: PeerMessage) -> Result<(), String> {
            if let PeerMessage::Request(CoreLinkRequest::Call(request)) = message {
                *self.id.lock().unwrap() = Some(request.requestId);
                Ok(())
            } else { panic!("handshake must send a Call") }
        }
        async fn receive(&self) -> Result<Option<PeerMessage>, String> {
            let id = self.id.lock().unwrap().clone().expect("send before receive");
            let response = match self.outcome {
                Outcome::Closed => return Ok(None),
                Outcome::WrongId => CoreCallResponse::ok(CoreRequestId::new("wrong-response-id"), CoreValue::Null),
                Outcome::Denied => CoreCallResponse::err(id, CoreLinkError::new("PEER_REVOKED", "Authorization revoked")),
                Outcome::Accepted => CoreCallResponse::ok(id, CoreValue::Null),
                Outcome::ProtocolMismatch => CoreCallResponse::err(id, CoreLinkError::withDetails(
                    crate::PeerProtocol::PeerProtocol::MISMATCH, crate::PeerProtocol::PeerProtocol::MISMATCH,
                    toCoreValue(serde_json::json!({"localProtocol":crate::PeerProtocol::VERSION + 1,
                        "remoteProtocol":crate::PeerProtocol::VERSION})).unwrap())),
            };
            Ok(Some(PeerMessage::Response(CoreLinkResponse::Call(response))))
        }
        async fn close(&self) {}
    }
    fn host() -> HostManager {
        HostManager { hostRuntimeTaskSchedulerHost: Some(Arc::new(operit_host_native_common::NativeHostRuntimeTaskSchedulerHost)), ..HostManager::default() }
    }
    fn peer(outcome: Outcome) -> Arc<dyn PeerConnection> {
        Arc::new(ReplyPeer {
            endpoint: PeerEndpoint { nodeId: "board".into(), address: "test".into() },
            outcome, id: Mutex::new(None),
        })
    }
    #[tokio::test]
    async fn eof_during_pairing_is_a_closed_connection_not_a_correlation_error() {
        let failure = rawCall::<_, CoreValue>(&host(), &peer(Outcome::Closed), "hello", &CoreValue::Null).await.unwrap_err();
        assert_eq!(failure.code, "PEER_CONNECTION_CLOSED");
        assert!(failureProvesPeerUnavailable(&failure));
    }
    #[tokio::test]
    async fn remote_protocol_rejection_reports_versions_from_the_callers_perspective() {
        let failure = rawCall::<_, CoreValue>(&host(), &peer(Outcome::ProtocolMismatch), "hello", &CoreValue::Null).await.unwrap_err();
        let details: serde_json::Value = fromCoreValue(failure.details.unwrap()).unwrap();
        assert_eq!(details["localProtocol"], crate::PeerProtocol::VERSION);
        assert_eq!(details["remoteProtocol"], crate::PeerProtocol::VERSION + 1);
    }
    #[tokio::test]
    async fn response_ids_remain_strict_and_authorization_errors_are_preserved() {
        let failure = rawCall::<_, CoreValue>(&host(), &peer(Outcome::WrongId), "hello", &CoreValue::Null).await.unwrap_err();
        assert_eq!(failure.code, "PEER_SECURITY");
        assert!(failure.message.contains("correlation mismatch"));
        let denied = rawCall::<_, CoreValue>(&host(), &peer(Outcome::Denied), "hello", &CoreValue::Null).await.unwrap_err();
        assert_eq!(denied.code, "PEER_REVOKED");
        assert_eq!(rawCall::<_, CoreValue>(&host(), &peer(Outcome::Accepted), "hello", &CoreValue::Null).await.unwrap(), CoreValue::Null);
    }
}

#[cfg(test)]
#[path = "peer/discovery_tests.rs"]
mod discovery_tests;

#[cfg(test)]
#[path = "peer/pairing_deadline_tests.rs"]
mod pairing_deadline_tests;

#[cfg(test)]
#[path = "peer/pairing_wire_tests.rs"]
mod pairing_wire_tests;
