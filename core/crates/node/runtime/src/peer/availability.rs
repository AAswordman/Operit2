//! Connection discovery is separate from liveness, which belongs to authenticated channels.
use super::*;
use futures_util::{future::LocalBoxFuture, stream::FuturesUnordered, StreamExt};
use operit_store::NetworkControlStore::NetworkControlStore;
use tokio::sync::oneshot;

const DISCOVERY_INTERVAL_MS: u64 = 3_000;
/// One shared active query recovers missed announcements without scanning for healthy peers.
const DISCOVERY_REFRESH_INTERVAL_MS: u64 = 15_000;
const MAX_CONNECTING_PEERS: usize = 4;
/// Policy rejections (`PEER_CONNECTION_REVOKED`) are deterministic until an admin
/// admits the peer again, so probing them at the discovery interval is pure waste.
const POLICY_REVOKED_BACKOFF_MS: u64 = 60_000;

pub(super) struct AvailabilityWorker {
    stop: oneshot::Sender<()>,
    done: oneshot::Receiver<()>,
}

impl HostRuntimePeerService {
    /// Reuses a known protocol rejection without opening another transport connection.
    pub(super) fn requirePeerProtocolAllowed(&self, node: &str) -> Result<(), CoreLinkError> {
        match self.state.protocolFailures.lock().unwrap_or_else(|p| p.into_inner()).get(node) {
            Some(failure) => Err(failure.clone()),
            None => Ok(()),
        }
    }

    /// Retains only outbound negotiation failures; live authenticated channels remain authoritative.
    pub(super) fn recordPeerProtocolFailure(&self, node: &str, failure: &CoreLinkError) {
        if !crate::PeerProtocol::PeerProtocol::rejectsConnection(failure) { return; }
        let mut failures = self.state.protocolFailures.lock().unwrap_or_else(|p| p.into_inner());
        if self.hasLiveChannel(node) { return; }
        failures.insert(node.to_owned(), failure.clone());
        drop(failures);
        self.changed();
    }

    /// Allows a new negotiation after an explicit retry or a successful incoming handshake.
    pub(super) fn clearPeerProtocolFailure(&self, node: &str) {
        let removed = self.state.protocolFailures.lock().unwrap_or_else(|p| p.into_inner()).remove(node);
        if removed.is_some() { self.changed(); }
    }

    /// Rejects transport use forbidden by the current shared Space policy.
    pub(super) fn requirePeerConnectionAllowed(&self, node: &str) -> Result<(), CoreLinkError> {
        let storage = self.state.host.runtimeStorageHost.clone()
            .ok_or_else(|| error("Runtime storage Host is not installed"))?;
        let control = if self.router()?.nodeLocalControlProjection() {
            NetworkControlStore::newNodeLocal(storage)
        } else {
            NetworkControlStore::new(storage)
        }.map_err(error)?;
        if control.nodeIsDisconnected(node).map_err(error)? {
            return Err(CoreLinkError::new("PEER_CONNECTION_REVOKED", "Peer is disconnected by current Space policy"));
        }
        Ok(())
    }

    /// Starts bounded, independent connection attempts; established channels monitor themselves.
    pub(super) fn startAvailabilityWorker(&self) -> Result<(), CoreLinkError> {
        let mut worker = self.state.availability.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if worker.is_some() { return Ok(()); }
        let scheduler = self.state.host.hostRuntimeTaskSchedulerHost.clone()
            .ok_or_else(|| error("Host scheduler is not installed"))?;
        let tasks = scheduler.clone();
        let state = Arc::downgrade(&self.state);
        let (stop, mut stopped) = oneshot::channel();
        let (done, finished) = oneshot::channel();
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
                    _ = &mut stopped => break,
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
                                topology.push(Box::pin(async move { publisher.synchronizeConnectionTopology().await }));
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
                        let mut needsDiscovery = service.needsRemoteDiscoveryRefresh();
                        for peer in peers {
                            if policyRevokedUntil.contains_key(&peer.nodeId) { continue; }
                            if service.requirePeerConnectionAllowed(&peer.nodeId).is_err() {
                                service.refreshPeerAvailability(&peer.nodeId);
                                continue;
                            }
                            if !peer.outbound || service.hasLiveChannel(&peer.nodeId) { continue; }
                            if service.requirePeerProtocolAllowed(&peer.nodeId).is_err() { continue; }
                            if service.outbound(&peer.nodeId).ok().and_then(|record| parseTransport(&record.transport).ok())
                                .is_some_and(isDiscoverableTransport) { needsDiscovery = true; }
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
                        if needsDiscovery && (service.state.host.serviceDiscoveryHost.is_some() || service.needsRemoteDiscoveryRefresh())
                            && discoveryRefresh.is_empty() && now >= nextDiscoveryRefresh {
                            nextDiscoveryRefresh = now.saturating_add(DISCOVERY_REFRESH_INTERVAL_MS);
                            let retrySubscription = discovery.is_none();
                            discoveryRefresh.push(Box::pin(async move {
                                service.refreshDiscovery(3_000, retrySubscription).await
                            }));
                        }
                    }
                }
            }
            drop(discoveryRefresh);
            drop(pending);
            let _ = done.send(());
        }))).map_err(|e| error(e.to_string()))?;
        *worker = Some(AvailabilityWorker { stop, done: finished });
        Ok(())
    }

    /// Cancels connection establishment and waits without retaining the worker state lock.
    pub(super) async fn stopAvailabilityWorker(&self) {
        let worker = self.state.availability.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).take();
        if let Some(AvailabilityWorker { stop, done }) = worker {
            let _ = stop.send(());
            let _ = done.await;
        }
    }
}
