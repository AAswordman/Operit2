//! Connection discovery is separate from liveness, which belongs to authenticated channels.
use super::*;
use futures_util::{future::LocalBoxFuture, stream::FuturesUnordered, StreamExt};
use tokio::sync::watch;

const DISCOVERY_INTERVAL_MS: u64 = 3_000;
/// One shared active query recovers missed announcements without scanning for healthy peers.
const DISCOVERY_REFRESH_INTERVAL_MS: u64 = 15_000;
const MAX_CONNECTING_PEERS: usize = 4;
/// Policy rejections (`PEER_CONNECTION_REVOKED`) are deterministic until an admin
/// admits the peer again, so probing them at the discovery interval is pure waste.
const POLICY_REVOKED_BACKOFF_MS: u64 = 60_000;
/// Protocol rejections pause automatic dialing with a bounded backoff so an
/// upgraded peer can be renegotiated without requiring an operator restart.
const PROTOCOL_RETRY_BASE_MS: u64 = 30_000;
const PROTOCOL_RETRY_MAX_MS: u64 = 300_000;

pub(super) struct AvailabilityWorker {
    stop: watch::Sender<()>,
    done: watch::Receiver<()>,
}

impl HostRuntimePeerService {
    /// Uses one monotonic clock for every protocol retry window.
    fn protocolNowMillis(&self) -> u64 {
        self.state.host.hostRuntimeTaskSchedulerHost.as_ref()
            .and_then(|scheduler| scheduler.monotonicTimeMillis().ok())
            .unwrap_or(0)
    }

    /// Reuses a known protocol rejection until its bounded retry window elapses.
    pub(super) fn requirePeerProtocolAllowed(&self, node: &str) -> Result<(), CoreLinkError> {
        let now = self.protocolNowMillis();
        let previous = self.state.protocolFailures.rcu(|current| {
            if !current.get(node).is_some_and(|e| e.retryAt != 0 && e.retryAt <= now) {
                return current.clone();
            }
            let mut next = (**current).clone();
            if let Some(entry) = next.get_mut(node) { entry.retryAt = 0; }
            Arc::new(next)
        });
        if let Some(entry) = previous.get(node) {
            if entry.retryAt > now { return Err(entry.failure.clone()); }
            if entry.retryAt != 0 { self.changed(); }
        }
        Ok(())
    }

    /// Retains outbound negotiation failures and grows their retry delay; live channels stay authoritative.
    pub(super) fn recordPeerProtocolFailure(&self, node: &str, failure: &CoreLinkError) {
        if !crate::PeerProtocol::PeerProtocol::rejectsConnection(failure) { return; }
        let now = self.protocolNowMillis();
        let mut recorded = false;
        self.state.protocolFailures.rcu(|current| {
            recorded = !self.hasLiveChannel(node);
            if !recorded { return current.clone(); }
            let mut failures = (**current).clone();
            let consecutive = failures.get(node)
                .map(|entry| entry.consecutive.saturating_add(1)).unwrap_or(1);
            let retryDelay = PROTOCOL_RETRY_BASE_MS
                .saturating_mul(1_u64 << consecutive.saturating_sub(1).min(5))
                .min(PROTOCOL_RETRY_MAX_MS);
            failures.insert(node.to_owned(), super::ProtocolFailure {
                failure: failure.clone(),
                retryAt: now.saturating_add(retryDelay),
                consecutive,
            });
            Arc::new(failures)
        });
        if recorded { self.changed(); }
    }

    /// Allows a new negotiation after an explicit retry or a successful incoming handshake.
    pub(super) fn clearPeerProtocolFailure(&self, node: &str) {
        let previous = self.state.protocolFailures.rcu(|current| {
            let mut next = (**current).clone();
            next.remove(node);
            Arc::new(next)
        });
        if previous.contains_key(node) { self.changed(); }
    }

    /// Exposes only rejections whose retry window is still pending.
    pub(super) fn activePeerProtocolFailures(&self) -> BTreeMap<String, CoreLinkError> {
        let now = self.protocolNowMillis();
        self.state.protocolFailures.load().iter()
            .filter(|(_, entry)| entry.retryAt > now)
            .map(|(node, entry)| (node.clone(), entry.failure.clone()))
            .collect()
    }

    /// Rejects transport use forbidden by the current shared Space policy.
    pub(super) fn requirePeerConnectionAllowed(&self, node: &str) -> Result<(), CoreLinkError> {
        let storage = self.state.host.runtimeStorageHost.clone()
            .ok_or_else(|| error("Runtime storage Host is not installed"))?;
        if self.router()?.peerConnectionRevoked(storage, node).map_err(error)? {
            return Err(CoreLinkError::new("PEER_CONNECTION_REVOKED", "Peer is disconnected by current Space policy"));
        }
        Ok(())
    }

    /// Starts bounded, independent connection attempts; established channels monitor themselves.
    pub(super) fn startAvailabilityWorker(&self) -> Result<(), CoreLinkError> {
        if self.state.availability.load().is_some() { return Ok(()); }
        let scheduler = self.state.host.hostRuntimeTaskSchedulerHost.clone()
            .ok_or_else(|| error("Host scheduler is not installed"))?;
        let tasks = scheduler.clone();
        let reconnect = self.state.reconnect.clone();
        let state = Arc::downgrade(&self.state);
        let (stop, mut stopped) = watch::channel(());
        let (done, finished) = watch::channel(());
        scheduler.scheduleHostRuntimeAsyncTask("peer-availability", Box::new(move || Box::pin(async move {
            // The subscription shares the Host browser with manual scans and lives only as long as this worker.
            let mut discovery = state.upgrade().and_then(|state| HostRuntimePeerService { state }.subscribeDiscovery());
            let mut pending = FuturesUnordered::<LocalBoxFuture<'static, (String, Result<(), CoreLinkError>)>>::new();
            let mut discoveryRefresh = FuturesUnordered::<LocalBoxFuture<'static, discovery::DiscoveryRefresh>>::new();
            let mut topology = FuturesUnordered::<LocalBoxFuture<'static, Result<(), CoreLinkError>>>::new();
            let mut nextDiscoveryRefresh = 0;
            let mut connecting = BTreeSet::new();
            let mut policyRevokedUntil = BTreeMap::<String, u64>::new();
            let mut tick = tasks.waitForHostRuntimeDelay(0);
            let mut lastPeer = None;
            loop {
                tokio::select! {
                    biased;
                    _ = stopped.changed() => break,
                    _ = reconnect.notified() => {
                        // A live carrier disappeared. Recheck cached routes and refresh discovery together.
                        nextDiscoveryRefresh = 0;
                        tick = tasks.waitForHostRuntimeDelay(0);
                    }
                    result = discoveryRefresh.next(), if !discoveryRefresh.is_empty() => {
                        let failure = match result {
                            Some(refresh) => {
                                if let Some(subscription) = refresh.subscription { discovery = Some(subscription); }
                                refresh.scan.err()
                            }
                            None => None,
                        };
                        if let Some(failure) = failure {
                            operit_util::AppLogger::AppLogger::w("RuntimePeerService", &format!(
                                "Background device discovery refresh failed: {failure}"));
                        }
                    }
                    Some(result) = topology.next(), if !topology.is_empty() => {
                        if let Err(failure) = result {
                            operit_util::AppLogger::AppLogger::v_with_level("RuntimePeerService", &format!(
                                "Connection topology exchange failed: {failure}"), operit_util::AppLogger::VERBOSE_LEVEL_3);
                        }
                    }
                    result = pending.next(), if !pending.is_empty() => {
                        if let Some((node, result)) = result {
                            connecting.remove(&node);
                            if let Err(error) = result {
                                if error.code == "PEER_CONNECTION_REVOKED" {
                                    policyRevokedUntil.insert(node.clone(), tasks.monotonicTimeMillis().unwrap_or(0).saturating_add(POLICY_REVOKED_BACKOFF_MS));
                                }
                                if let Some(state) = state.upgrade() {
                                    HostRuntimePeerService { state }.refreshPeerAvailability(&node);
                                }
                                operit_util::AppLogger::AppLogger::v_with_level("RuntimePeerService", &format!("Peer connection attempt failed peer={node} error={error}"), operit_util::AppLogger::VERBOSE_LEVEL_3);
                            }
                        }
                    }
                    _ = &mut tick => {
                        tick = tasks.waitForHostRuntimeDelay(DISCOVERY_INTERVAL_MS);
                        let Some(state) = state.upgrade() else { break; };
                        let service = HostRuntimePeerService { state };
                        match service.publishConnectionTopology() {
                            Ok(true) if topology.is_empty() => {
                                let publisher = service.clone();
                                topology.push(Box::pin(async move {
                                    let (topology, enrollment, receiver) = tokio::join!(
                                        publisher.synchronizeConnectionTopology(),
                                        publisher.enrollRelayFromPairedPeer(),
                                        publisher.ensureSavedRelayReceiver(),
                                    );
                                    topology.and(enrollment).and(receiver)
                                }));
                            },
                            Ok(_) => {},
                            Err(failure) => { operit_util::AppLogger::AppLogger::w("RuntimePeerService", &format!(
                                "Connection topology publication failed: {failure}")); },
                        }
                        let peers = match service.pairedPeers() {
                            Ok(peers) => peers,
                            Err(error) => {
                                operit_util::AppLogger::AppLogger::w("RuntimePeerService", &error.to_string());
                                continue;
                            }
                        };
                        let now = tasks.monotonicTimeMillis().unwrap_or(0);
                        policyRevokedUntil.retain(|_, until| *until > now);
                        // Round-robin admission prevents unreachable peers from monopolizing dial slots.
                        let mut peers = peers;
                        peers.sort_by(|left, right| left.nodeId.cmp(&right.nodeId));
                        let split = peers.partition_point(|peer| lastPeer.as_ref().is_some_and(|last| &peer.nodeId <= last));
                        peers.rotate_left(split);
                        let mut needsLan = false;
                        for peer in peers {
                            if policyRevokedUntil.contains_key(&peer.nodeId) { continue; }
                            if service.requirePeerConnectionAllowed(&peer.nodeId).is_err() {
                                service.refreshPeerAvailability(&peer.nodeId);
                                continue;
                            }
                            if !peer.outbound || service.hasLiveChannel(&peer.nodeId) { continue; }
                            if service.requirePeerProtocolAllowed(&peer.nodeId).is_err() { continue; }
                            if service.outbound(&peer.nodeId).ok().and_then(|record| parseTransport(&record.transport).ok())
                                .is_some_and(isDiscoverableTransport) { needsLan = true; }
                            if connecting.contains(&peer.nodeId) { continue; }
                            if connecting.len() >= MAX_CONNECTING_PEERS.min(service.state.limits.concurrentProbes) { continue; }
                            let node = peer.nodeId;
                            lastPeer = Some(node.clone());
                            connecting.insert(node.clone());
                            let service = service.clone();
                            pending.push(Box::pin(async move {
                                // The acquisition carries its own connect deadline.
                                let result = crate::fault_isolation::link(
                                    &format!("connect peer={node}"), service.acquireChannel(&node),
                                ).await.map(drop);
                                (node, result)
                            }));
                        }
                        let capacity = MAX_CONNECTING_PEERS.min(service.state.limits.concurrentProbes).saturating_sub(connecting.len());
                        match service.spaceDialCandidates(capacity).await {
                            Ok(candidates) => for node in candidates {
                                if !connecting.insert(node.clone()) { continue; }
                                let mesh = service.clone();
                                pending.push(Box::pin(async move {
                                    let result = crate::fault_isolation::link(
                                        &format!("connect Space member={node}"), mesh.connectSpacePeer(&node)).await;
                                    (node, result)
                                }));
                            },
                            Err(failure) => { operit_util::AppLogger::AppLogger::w("RuntimePeerService", &format!(
                                "Space topology maintenance failed: {failure}")); },
                        }
                        // Manual direct-link scans already restart this same browser. Do that
                        // automatically for offline network pairings, with one bounded scan for all peers.
                        if ((needsLan && service.state.host.serviceDiscoveryHost.is_some()) || service.needsRemoteDiscoveryRefresh())
                            && discoveryRefresh.is_empty() && now >= nextDiscoveryRefresh {
                            nextDiscoveryRefresh = now.saturating_add(DISCOVERY_REFRESH_INTERVAL_MS);
                            let retrySubscription = discovery.is_none();
                            discoveryRefresh.push(Box::pin(async move {
                                service.refreshSources(3_000, retrySubscription, needsLan, true).await
                            }));
                        }
                    }
                }
            }
            drop(discoveryRefresh);
            drop(pending);
            let _ = done.send(());
        }))).map_err(|e| error(e.to_string()))?;
        self.state.availability.store(Some(Arc::new(AvailabilityWorker { stop, done: finished })));
        Ok(())
    }

    /// Cancels connection establishment and waits without retaining the worker state lock.
    pub(super) async fn stopAvailabilityWorker(&self) {
        if let Some(worker) = self.state.availability.swap(None) {
            let mut done = worker.done.clone();
            let _ = worker.stop.send(());
            let _ = done.changed().await;
        }
    }
}
