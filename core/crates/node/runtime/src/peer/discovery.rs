//! Discovery sources share one cache and refresh path. Records are untrusted dial hints.
use super::*;
#[cfg(feature = "peer-directory")]
use crate::PeerStateStore::PeerDiscoveryConfig;
use operit_host_api::ServiceDiscovery::{DiscoveredService, DiscoverySubscription};

#[derive(Default)]
pub(super) struct DiscoveryState {
    pub(super) records: arc_swap::ArcSwap<BTreeMap<String, CachedService>>,
    #[cfg(feature = "peer-directory")]
    pub(super) directory: directory::Directory,
    relay: arc_swap::ArcSwapOption<RelayDiscovery>,
}
/// A complete relay directory snapshot scoped to its private configuration and monotonic lease.
struct RelayDiscovery {
    scope: String,
    expires: u64,
    peers: Vec<DiscoveredPeer>,
}
const RELAY_DISCOVERY_LEASE_MS: u64 = 30_000;

/// Identifies DNS dial addresses without resolving them or confusing IP literals with names.
fn isDomainEndpoint(endpoint: &str, transport: PeerTransport) -> bool {
    if !matches!(transport, PeerTransport::Http | PeerTransport::WebSocket | PeerTransport::Tcp) {
        return false;
    }
    let address = if endpoint.split_once("://").is_some() { endpoint.to_string() }
        else { format!("tcp://{endpoint}") };
    let Ok(url) = url::Url::parse(&address) else { return false; };
    matches!(url.host(), Some(url::Host::Domain(host)) if host.parse::<std::net::IpAddr>().is_err())
}

#[derive(Clone)]
pub(super) struct CachedService {
    records: Vec<DiscoveredService>,
    pub(super) expires: Option<u64>,
}
pub(super) struct DiscoveryRefresh {
    pub subscription: Option<Box<dyn DiscoverySubscription>>,
    pub scan: Result<(), CoreLinkError>,
}
impl HostRuntimePeerService {
    pub(super) fn discoveryNow(&self) -> Result<u64, CoreLinkError> {
        self.state
            .host
            .hostRuntimeTaskSchedulerHost
            .as_ref()
            .ok_or_else(|| error("Host scheduler is not installed"))?
            .monotonicTimeMillis()
            .map_err(|failure| error(failure.to_string()))
    }
    #[cfg(feature = "peer-directory")]
    pub(super) fn directoryConfig(&self) -> Result<Option<PeerDiscoveryConfig>, CoreLinkError> {
        let config = self
            .state
            .store
            .hostConfig()
            .map_err(error)?
            .and_then(|config| config.discovery);
        if self.state.discovery.directory.configure(&config) {
            self.state.discovery.records.rcu(|current| {
                let mut next = (**current).clone();
                next.retain(|_, entry| entry.expires.is_none());
                next
            });
        }
        Ok(config)
    }
    /// Keeps configured remote sources refreshed independently of LAN discovery availability.
    pub(super) fn needsRemoteDiscoveryRefresh(&self) -> bool {
        let relay = self.state.store.relayConfig().is_ok_and(|config| config.is_some());
        #[cfg(feature = "peer-directory")]
        { relay || self.directoryConfig().is_ok_and(|config| config.is_some_and(|config| !config.directoryUrl.is_empty())) }
        #[cfg(not(feature = "peer-directory"))]
        { relay }
    }
    /// Binds a snapshot to the exact server, token and receiving identity that produced it.
    fn relayDiscoveryScope(config: &operit_peer_link::relay_protocol::RelayConfig) -> String {
        operit_peer_link::relay_protocol::digest("discovery-scope", &format!("{}\0{}\0{}\0{}", config.server, config.accessToken, config.receiverKey, config.discoveryToken))
    }

    /// Returns unexpired route hints for paired and unpaired devices without trusting advertised identities.
    pub(super) fn relayDiscoveryPeers(&self) -> Vec<DiscoveredPeer> {
        let config = self.state.store.relayConfig().ok().flatten();
        let now = self.discoveryNow().ok();
        let snapshot = self.state.discovery.relay.load_full();
        match (&snapshot, config, now) {
            (Some(known), Some(config), Some(now)) if known.scope == Self::relayDiscoveryScope(&config) && known.expires > now => known.peers.clone(),
            _ => { self.state.discovery.relay.compare_and_swap(&snapshot, None); Vec::new() },
        }
    }

    /// Refreshes relay candidates for the same manual and automatic reconnection consumers as LAN discovery.
    pub(super) async fn refreshRelayDiscovery(&self, timeoutMs: u64) -> Result<bool, CoreLinkError> {
        let Some(config) = self.state.store.relayConfig().map_err(error)? else {
            self.state.discovery.relay.store(None);
            return Ok(false);
        };
        let result = self.timeout(std::time::Duration::from_millis(timeoutMs),
            operit_peer_link::relay::discover(&self.state.host, &config)).await
            .map_err(|_| error("Relay discovery timed out"))?.map_err(error)?;
        let peers = result.into_iter().map(|device| Ok(DiscoveredPeer {
            nodeId: device.identity.nodeId, displayName: device.identity.displayName,
            address: operit_peer_link::relay_protocol::endpoint(&config.server, &device.endpoint).map_err(error)?,
        })).collect::<Result<Vec<_>, CoreLinkError>>()?;
        let expires = self.discoveryNow()?.saturating_add(RELAY_DISCOVERY_LEASE_MS);
        self.state.discovery.relay.store(Some(Arc::new(RelayDiscovery {
            scope: Self::relayDiscoveryScope(&config), expires, peers,
        })));
        Ok(true)
    }

    /// Stores LAN announcements as untrusted address hints.
    pub(super) fn rememberDiscoveryRecords(&self, records: &[DiscoveredService]) {
        let mut grouped = BTreeMap::<String, Vec<DiscoveredService>>::new();
        for record in records {
            let node = record.properties.get("nodeId").map(String::as_str).unwrap_or("");
            grouped.entry(format!("lan:{}:{node}", record.fullName)).or_default().push(record.clone());
        }
        self.state.discovery.records.rcu(|current| {
            let mut next = (**current).clone();
            for (key, records) in &grouped {
                next.insert(key.clone(), CachedService { records: records.clone(), expires: None });
            }
            next
        });
    }
    #[cfg(feature = "peer-directory")]
    pub(super) fn rememberDirectoryRecords(&self, records: &[directory::Announcement]) -> Result<(), CoreLinkError> {
        let now = self.discoveryNow()?;
        self.state.discovery.records.rcu(|current| {
            let mut known = (**current).clone();
            known.retain(|_, entry| entry.expires.is_none_or(|expires| expires > now));
            let mut count = known.values().filter(|entry| entry.expires.is_some()).count();
            for announcement in records {
                let services = announcement.records();
                let Some(record) = services.first() else {
                    continue;
                };
                if record.properties.get("nodeId") == Some(&self.state.nodeId) {
                    continue;
                }
                let key = format!("directory:{}", record.properties["nodeId"]);
                if !known.contains_key(&key) {
                    if count >= directory::MAX_PEERS {
                        continue;
                    }
                    count += 1;
                }
                known.insert(
                    key,
                    CachedService {
                        records: services,
                        expires: Some(now.saturating_add(announcement.ttlMs.min(directory::LEASE_MS))),
                    },
                );
            }
            known
        });
        Ok(())
    }
    pub(super) fn discoveryRecords(&self) -> Vec<DiscoveredService> {
        #[cfg(feature = "peer-directory")]
        let _ = self.directoryConfig();
        let now = self.discoveryNow().ok();
        let valid = |entry: &CachedService| entry.expires.is_none_or(|expires| now.is_some_and(|now| expires > now));
        let known = self.state.discovery.records.load_full();
        if known.values().any(|entry| !valid(entry)) {
            let mut next = (*known).clone();
            next.retain(|_, entry| valid(entry));
            self.state.discovery.records.compare_and_swap(&known, Arc::new(next));
        }
        known.values().filter(|entry| valid(entry)).flat_map(|entry| entry.records.iter().cloned()).filter_map(|mut record| {
            // Filter before ranking so a restricted carrier never advertises an
            // unusable first choice when the same peer also offers TCP.
            let modes = record.properties.get_mut("transports")?;
            *modes = modes.split(',').filter(|mode| parseTransport(mode)
                .is_ok_and(|transport| self.state.link.supportsTransport(transport)))
                .collect::<Vec<_>>().join(",");
            (!modes.is_empty()).then_some(record)
        }).collect()
    }
    pub(super) fn clearDiscovery(&self) {
        self.state.discovery.relay.store(None);
        self.state.discovery.records.store(Arc::new(BTreeMap::new()));
    }
    pub(super) fn subscribeDiscovery(&self) -> Option<Box<dyn DiscoverySubscription>> {
        let host = self.state.host.serviceDiscoveryHost.as_ref()?;
        let state = Arc::downgrade(&self.state);
        match host.subscribe("_operit-link._tcp.local.", Arc::new(move |record| {
            if let Some(state) = state.upgrade() {
                HostRuntimePeerService { state }.rememberDiscoveryRecords(&[record]);
            }
        })) {
            Ok(subscription) => Some(subscription),
            Err(error) => {
                operit_util::AppLogger::AppLogger::w("RuntimePeerService", &format!("Automatic LAN discovery unavailable: {error}"));
                None
            }
        }
    }

    /// An explicit scan includes every source. Relay maintenance alone
    /// must not restart LAN discovery when all peers already have channels.
    pub(super) async fn refreshDiscovery(&self, timeoutMs: u64, retrySubscription: bool) -> DiscoveryRefresh {
        self.refreshSources(timeoutMs, retrySubscription, true, false).await
    }

    pub(super) async fn refreshSources(&self, timeoutMs: u64, retrySubscription: bool,
        scanLan: bool, background: bool) -> DiscoveryRefresh {
        let lanScan = async {
            if !scanLan { return Ok(DiscoveryRefresh { subscription: None, scan: Ok(()) }); }
            let budget = if background && !retrySubscription { timeoutMs.min(750) } else { timeoutMs };
            self.refreshLanDiscovery(budget, retrySubscription).await
        };
        #[cfg(feature = "peer-directory")]
        let (lan, directory, relay) = tokio::join!(
            lanScan,
            self.refreshDirectory(timeoutMs),
            self.refreshRelayDiscovery(timeoutMs)
        );
        #[cfg(not(feature = "peer-directory"))]
        let (lan, relay) = tokio::join!(
            lanScan,
            self.refreshRelayDiscovery(timeoutMs)
        );
        #[allow(unused_mut)]
        let mut refresh = lan.unwrap_or_else(|failure| DiscoveryRefresh {
            subscription: None,
            scan: Err(failure),
        });
        if let Err(failure) = &refresh.scan {
            operit_util::AppLogger::AppLogger::w("RuntimePeerService", &format!("LAN discovery unavailable: {failure}"));
        }
        #[cfg(feature = "peer-directory")]
        match directory {
            Ok(true) => refresh.scan = Ok(()),
            Ok(false) => {}
            Err(failure) => {
                operit_util::AppLogger::AppLogger::w(
                    "RuntimePeerService",
                    &format!("Directory discovery failed: {failure}"),
                );
                if refresh.scan.is_err() {
                    refresh.scan = Err(failure);
                }
            }
        }
        // Unexpired hints remain useful through a temporary directory outage.
        #[cfg(feature = "peer-directory")]
        if refresh.scan.is_err() {
            // Prune leases before deciding whether a failed query can use cached directory hints.
            self.discoveryRecords();
            if self
                .state
                .discovery
                .records.load()
                .values()
                .any(|entry| entry.expires.is_some())
            {
                refresh.scan = Ok(());
            }
        }
        match relay {
            Ok(true) => refresh.scan = Ok(()),
            Ok(false) => {},
            Err(failure) => refresh.scan = Err(failure),
        }
        refresh
    }
    async fn refreshLanDiscovery(&self, timeoutMs: u64, retrySubscription: bool) -> Result<DiscoveryRefresh, CoreLinkError> {
        let host = self.state.host.serviceDiscoveryHost.clone()
            .ok_or_else(|| error("Discovery Host is not installed"))?;
        let scheduler = self.state.host.hostRuntimeTaskSchedulerHost.as_ref()
            .ok_or_else(|| error("Host scheduler is not installed"))?;
        let service = self.clone();
        let (subscribed, subscription) = tokio::sync::oneshot::channel();
        let (mut sender, receiver) = tokio::sync::oneshot::channel();
        let tasks = scheduler.clone();
        scheduler.scheduleHostRuntimeBlockingAsyncTask("peer-rediscovery", Box::new(move || Box::pin(async move {
            if subscribed.is_closed() { return; }
            let subscription = if retrySubscription { service.subscribeDiscovery() } else { None };
            if subscribed.send(subscription).is_err() || sender.is_closed() { return; }
            // Only measure the Host calls. The collection window yields the worker to other tasks.
            let scan = async {
                let snapshot = operit_host_api::anr::run("peer.discover", || {
                    host.startDiscovery("_operit-link._tcp.local.")
                })?;
                tasks.waitForHostRuntimeDelay(timeoutMs).await?;
                operit_host_api::anr::run("peer.discover.snapshot", snapshot)
            };
            tokio::select! {
                biased;
                _ = sender.closed() => {},
                records = scan => { let _ = sender.send(records); }
            }
        }))).map_err(|failure| error(failure.to_string()))?;
        // Keep a retried subscription with its owner so stopping releases it immediately.
        let subscription = subscription.await.map_err(|_| error("Background subscription cancelled"))?;
        let records = receiver.await.map_err(|_| error("Background discovery cancelled"))?;
        let scan = records.map_err(|failure| error(failure.to_string())).map(|records| {
            self.rememberDiscoveryRecords(&records);
            operit_util::AppLogger::AppLogger::trace_detail("RuntimePeerService", &format!(
                "Background LAN discovery refreshed records={}", records.len()));
        });
        Ok(DiscoveryRefresh { subscription, scan })
    }
    /// Resolves untrusted coordinates by stable identity, including devices hidden from Add device.
    pub(super) fn discoveredPeerEndpoints(&self, node: &str) -> Vec<(String, PeerTransport)> {
        let mut endpoints: Vec<_> = self.relayDiscoveryPeers().into_iter()
            .filter(|peer| peer.nodeId == node).map(|peer| (peer.address, PeerTransport::Relay)).collect();
        for peer in discoveredEndpoints(self.discoveryRecords(), &self.state.nodeId, &BTreeSet::new())
            .into_iter().filter(|peer| peer.nodeId == node) {
            let mode = match url::Url::parse(&peer.address).ok().map(|url| url.scheme().to_owned()).as_deref() {
                Some("http" | "https") => PeerTransport::Http,
                Some("ws" | "wss") => PeerTransport::WebSocket,
                _ => PeerTransport::Tcp,
            };
            endpoints.push((peer.address, mode));
        }
        endpoints
    }

    /// Lets authenticated pairings cross local and relay carriers without replacing their credentials.
    pub(super) fn reconnectionEndpoints(
        &self,
        node: &str,
        record: &StoredOutbound,
    ) -> Result<Vec<(String, PeerTransport)>, CoreLinkError> {
        let transport = parseTransport(&record.transport)?;
        if isDomainEndpoint(&record.endpoint, transport) {
            return Ok(vec![(record.endpoint.clone(), transport)]);
        }
        let mut endpoints = if isDiscoverableTransport(transport) || transport == PeerTransport::Ice {
            self.discoveredPeerEndpoints(node)
        } else {
            Vec::new()
        };
        let saved = (record.endpoint.clone(), transport);
        if transport != PeerTransport::Ice && !endpoints.contains(&saved) {
            endpoints.push(saved);
        }
        if endpoints.is_empty() {
            return Err(CoreLinkError::new("PAIRING_QR_REQUIRED", "Exchange new cross-network codes to reconnect"));
        }
        Ok(endpoints)
    }
    /// Commits only an authenticated address, without restoring removed or replaced credentials.
    pub(super) fn saveAuthenticatedEndpoint(&self, node: &str, original: &StoredOutbound, address: &str, transport: PeerTransport) -> Result<(), CoreLinkError> {
        let _guard = self.state.mutation.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let current = self.outbound(node)?;
        if current.sessionId != original.sessionId || current.sessionSecret != original.sessionSecret {
            return Err(CoreLinkError::new("PEER_PAIRING_CHANGED", "Pairing changed while authenticating the discovered endpoint"));
        }
        // A concurrent operator edit takes precedence over a connection already in flight.
        if current.endpoint != original.endpoint || current.transport != original.transport { return Ok(()); }
        // DNS remains the durable dial identity across discovery updates and changing A/AAAA records.
        if isDomainEndpoint(&current.endpoint, parseTransport(&current.transport)?) { return Ok(()); }
        if current.endpoint == address && current.transport == transportName(transport) { return Ok(()); }
        let endpoint = OperatorEndpoint { rendered: address.into(), transport: Some(transport) };
        self.updateOutboundEndpointLocked(node, &endpoint, None)?;
        drop(_guard);
        operit_util::AppLogger::AppLogger::i("RuntimePeerService", &format!(
            "Authenticated pairing endpoint refreshed peer={node} endpoint={address}"));
        self.changed();
        Ok(())
    }
}
