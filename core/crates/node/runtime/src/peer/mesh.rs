//! Space-scoped topology maintenance. Pairing storage never contains these grants.
//! Routes negotiate capabilities; the existing authenticated Link owns every carrier.
use super::*;
use crate::PeerRouter::{SpaceConnectionCandidate, SpaceConnectionOffer};
use tokio::sync::OwnedSemaphorePermit;

const OFFER_LIFETIME_MS: u64 = 30_000;
const MIN_CONNECTION_LIFETIME_MS: u64 = 120_000;
const PROBE_INTERVAL_MS: u64 = 30_000;
const MAX_PROBE_BACKOFF_MS: u64 = 300_000;

#[derive(Clone)]
struct Credential {
    peer: String,
    spaceId: String,
    secret: Vec<u8>,
    expiresAt: u64,
    establishedAt: Option<u64>,
    // The receiver reserves its automatic budget before issuing a capability.
    _permit: Arc<OwnedSemaphorePermit>,
}

#[derive(Clone, Default)]
struct Probe {
    attemptedAt: u64,
    nextAt: u64,
    failures: u32,
}

#[derive(Clone, Default)]
pub(super) struct MeshState {
    credentials: BTreeMap<String, Arc<Credential>>,
    dialing: BTreeSet<String>,
    probes: BTreeMap<String, Probe>,
    nextTopologyAt: u64,
    pub(super) topologyDirty: bool,
    dialHints: BTreeMap<String, Vec<String>>,
}

impl State {
    /// Commits a pure mesh edit and returns the result belonging to the published snapshot.
    pub(super) fn updateMesh<R>(&self, edit: impl Fn(&mut MeshState) -> R) -> R {
        loop {
            let current = self.mesh.load_full();
            let mut next = (*current).clone();
            let result = edit(&mut next);
            if Arc::ptr_eq(&current, &self.mesh.compare_and_swap(&current, Arc::new(next))) {
                return result;
            }
        }
    }
}

/// Exchanges the same bounded Space topology projection used by ordinary synchronization.
#[derive(Serialize, Deserialize)]
struct TopologyExchange {
    spaceId: String,
    records: Vec<operit_store::CoreSpaceStore::CoreSpaceTopologyRecord>,
}

/// Releases a dial reservation even when the availability worker is cancelled.
struct DialAttempt {
    state: Weak<State>,
    peer: String,
}
impl Drop for DialAttempt {
    /// Removes only this attempt; established connection capabilities retain their own budget.
    fn drop(&mut self) {
        if let Some(state) = self.state.upgrade() {
            state.updateMesh(|mesh| { mesh.dialing.remove(&self.peer); });
            let _ = state.changes.send(());
        }
    }
}

#[path = "mesh/authority.rs"]
mod authority;
#[path = "mesh/topology.rs"]
mod topology;

impl HostRuntimePeerService {
    /// Reaps obsolete grants and closes revoked channels before choosing more network edges.
    pub(super) async fn spaceDialCandidates(
        &self,
        availableDials: usize,
    ) -> Result<Vec<String>, CoreLinkError> {
        let now = self.discoveryNow()?;
        let router = self.router()?;
        let credentials = self
            .state
            .mesh.load()
            .credentials
            .iter()
            .map(|(token, entry)| {
                (
                    token.clone(),
                    entry.peer.clone(),
                    entry.spaceId.clone(),
                    entry.establishedAt,
                    entry.expiresAt,
                )
            })
            .collect::<Vec<_>>();
        for (token, node, space, established, expires) in credentials {
            let revoked = router.spaceChannelScope(&node)?.as_ref() != Some(&space)
                || self
                    .state
                    .store
                    .blockedAutomaticConnections(&space)
                    .map_err(error)?
                    .contains(&node);
            let stale = revoked
                || if let Some(started) = established {
                    !self.hasLiveChannel(&node) && now.saturating_sub(started) >= OFFER_LIFETIME_MS
                } else {
                    now >= expires
                };
            if stale {
                if revoked && established.is_some() {
                    self.disconnectPeer(&node).await?;
                }
                self.state.updateMesh(|mesh| { mesh.credentials.remove(&token); });
            }
        }
        let paired = self
            .pairedPeers()?
            .into_iter()
            .map(|peer| peer.nodeId)
            .collect::<BTreeSet<_>>();
        let spaceId = self
            .meshSpaceStore()?
            .space()
            .map_err(CoreLinkError::internal)?
            .spaceId;
        let blocked = self
            .state
            .store
            .blockedAutomaticConnections(&spaceId)
            .map_err(error)?;
        let mut candidates = router.spaceConnectionCandidates()?;
        let members = candidates
            .iter()
            .map(|candidate| candidate.nodeId.clone())
            .collect::<BTreeSet<_>>();
        {
            self.state.updateMesh(|mesh| {
                mesh.dialHints.retain(|node, _| members.contains(node));
                mesh.probes.retain(|node, _| members.contains(node));
                for candidate in &candidates {
                    mesh.probes
                        .entry(candidate.nodeId.clone())
                        .or_insert_with(|| Probe {
                            nextAt: if self.state.nodeId < candidate.nodeId {
                                now
                            } else {
                                now.saturating_add(9_000)
                            },
                            ..Probe::default()
                        });
                }
            });
            let mesh = self.state.mesh.load();
            candidates.retain(|candidate| {
                !paired.contains(&candidate.nodeId)
                    && !blocked.contains(&candidate.nodeId)
                    && !self.hasLiveChannel(&candidate.nodeId)
                    && !mesh.dialing.contains(&candidate.nodeId)
                    && !mesh
                        .credentials
                        .values()
                        .any(|entry| entry.peer == candidate.nodeId)
                    && mesh
                        .probes
                        .get(&candidate.nodeId)
                        .is_none_or(|probe| now >= probe.nextAt)
            });
            rankCandidates(&mut candidates, &mesh.probes);
        }
        // Keep one automatic slot available for measured exploration when the budget permits it.
        let live = self.automaticPeers();
        let steadyLimit = self
            .state
            .limits
            .automaticConnections
            .saturating_sub(1)
            .max(1);
        if live.len() > steadyLimit && !candidates.is_empty() {
            let removable = {
                let mesh = self.state.mesh.load();
                mesh.credentials
                    .values()
                    .filter_map(|entry| {
                        if paired.contains(&entry.peer) {
                            return None;
                        }
                        let established = entry.establishedAt?;
                        let channel = self.peerChannel(&entry.peer)?;
                        if now.saturating_sub(established) < MIN_CONNECTION_LIFETIME_MS
                            || !channel.isIdleForOptimization(now)
                        {
                            return None;
                        }
                        Some((
                            channel.smoothedRttMs().unwrap_or(u64::MAX),
                            entry.peer.clone(),
                        ))
                    })
                    .max()
            };
            if let Some((_, peer)) = removable {
                if router.canRetireSpaceConnection(&peer)? {
                    self.disconnectPeer(&peer).await?;
                    self.state.updateMesh(|mesh| {
                        mesh.credentials.retain(|_, entry| entry.peer != peer);
                        mesh.probes.entry(peer.clone()).or_default().nextAt =
                            now.saturating_add(MIN_CONNECTION_LIFETIME_MS);
                    });
                }
            }
        }
        let count = availableDials
            .min(self.state.automaticSlots.available_permits())
            .min(self.state.connectionSlots.available_permits());
        Ok(candidates
            .into_iter()
            .take(count)
            .map(|candidate| candidate.nodeId)
            .collect())
    }

    /// Reserves both endpoint budgets before dialing and records bounded probe backoff.
    pub(super) async fn connectSpacePeer(&self, node: &str) -> Result<(), CoreLinkError> {
        let now = self.discoveryNow()?;
        operit_util::AppLogger::AppLogger::i(
            "RuntimePeerService",
            &format!(
                "space_connection.start local={} peer={node}",
                self.state.nodeId
            ),
        );
        {
            self.state.updateMesh(|mesh| {
                if !mesh.dialing.insert(node.into()) {
                    return Err(error("Space connection attempt is already running"));
                }
                mesh.probes.entry(node.into()).or_default().attemptedAt = now;
                Ok(())
            })?;
        }
        let _attempt = DialAttempt {
            state: Arc::downgrade(&self.state),
            peer: node.into(),
        };
        self.changed();
        let result = self
            .timeout(
                std::time::Duration::from_millis(CONNECT_DEADLINE_MS),
                self.establishSpaceChannel(node),
            )
            .await
            .map_err(|_| {
                CoreLinkError::new(
                    "PEER_CONNECT_TIMEOUT",
                    "Space connection negotiation timed out",
                )
            })
            .and_then(|result| result);
        match &result {
            Ok(()) => {
                operit_util::AppLogger::AppLogger::i(
                    "RuntimePeerService",
                    &format!(
                        "space_connection.established local={} peer={node}",
                        self.state.nodeId
                    ),
                );
            }
            Err(failure) => {
                operit_util::AppLogger::AppLogger::i(
                    "RuntimePeerService",
                    &format!(
                        "space_connection.failed local={} peer={node} code={} error={failure}",
                        self.state.nodeId, failure.code
                    ),
                );
            }
        }
        self.state.updateMesh(|mesh| {
            let probe = mesh.probes.entry(node.into()).or_default();
            probe.failures = if result.is_ok() {
                0
            } else {
                probe.failures.saturating_add(1)
            };
            probe.nextAt = now.saturating_add(
                PROBE_INTERVAL_MS
                    .saturating_mul(1_u64 << probe.failures.min(4))
                    .min(MAX_PROBE_BACKOFF_MS),
            );
        });
        result
    }

    /// Authenticates a new carrier using a capability delivered through the existing Space graph.
    async fn establishSpaceChannel(&self, node: &str) -> Result<(), CoreLinkError> {
        let lock = self.connectionLock(node);
        let _connect = lock.lock().await;
        if self.hasLiveChannel(node) {
            return Ok(());
        }
        let space = self.requireSpaceScope(node)?;
        let permit = self.reserveConnection()?;
        let automatic = self
            .state
            .automaticSlots
            .clone()
            .try_acquire_owned()
            .map_err(|_| {
                CoreLinkError::new(
                    "SPACE_CONNECTION_LIMIT",
                    "The node's automatic connection budget is exhausted",
                )
            })?;
        let offer = self.router()?.requestSpaceConnection(node).await?;
        if offer.nodeId != node
            || offer.spaceId != space
            || offer.token.is_empty()
            || offer.addresses.len() > 32
        {
            return Err(error(
                "Invalid Space connection offer identity or address budget",
            ));
        }
        let secret = BASE64
            .decode(&offer.secret)
            .map_err(|_| error("Invalid Space connection secret"))?;
        if secret.len() != 32 {
            return Err(error("Invalid Space connection secret length"));
        }
        let mut endpoints = self.discoveredPeerEndpoints(node);
        let topology = self
            .meshSpaceStore()?
            .topologyRecords()
            .map_err(CoreLinkError::internal)?;
        let addresses = topology
            .values()
            .flat_map(|record| record.connectionAddresses(node).iter().cloned())
            .chain(offer.addresses);
        for address in addresses.take(32) {
            let transport = resolvePairingTransport(&self.state.host, &address)
                .await
                .map_err(error)?;
            let endpoint = (address, transport);
            if !endpoints.contains(&endpoint) {
                endpoints.push(endpoint);
            }
        }
        endpoints.truncate(32);
        let ((channel, _, _, _, _), raw, address, transport) = self
            .tryPeerEndpoints(node, &endpoints, |raw| {
                self.handshake(raw, "space", &offer.token, Some(&secret), None, None)
            })
            .await?;
        if self.requireSpaceScope(node)? != space {
            raw.close().await;
            return Err(error("Space changed during connection authentication"));
        }
        let now = self.discoveryNow()?;
        let credential = Arc::new(Credential {
            peer: node.into(), spaceId: space, secret: Vec::new(), expiresAt: 0,
            establishedAt: Some(now), _permit: Arc::new(automatic),
        });
        let hint = connectionAddressFor(&address, transport);
        self.state.updateMesh(|mesh| {
            mesh.credentials.insert(offer.token.clone(), credential.clone());
            mesh.dialHints.insert(node.into(), vec![hint.clone()]);
        });
        self.track(node, &raw);
        match self
            .startPeerChannel(
                node,
                channel,
                offer.token.clone(),
                dispatch::Authorization::Space,
                permit,
            )
            .await
        {
            Ok(_) => Ok(()),
            Err(failure) => {
                self.state.updateMesh(|mesh| { mesh.credentials.remove(&offer.token); });
                raw.close().await;
                Err(failure)
            }
        }
    }
}

/// Carries the known transport in shared coordinates without changing stored pairing addresses.
fn connectionAddressFor(address: &str, transport: PeerTransport) -> String {
    if transport == PeerTransport::Tcp && address.split_once("://").is_none() {
        format!("tcp://{address}")
    } else {
        pairingAddressFor(address, transport)
    }
}

/// Prioritizes untested and long multi-hop paths without letting one failing member monopolize probes.
fn rankCandidates(candidates: &mut [SpaceConnectionCandidate], probes: &BTreeMap<String, Probe>) {
    candidates.sort_by(|left, right| {
        let attempted = |node: &str| probes.get(node).map(|probe| probe.attemptedAt).unwrap_or(0);
        attempted(&left.nodeId)
            .cmp(&attempted(&right.nodeId))
            .then_with(|| right.hops.cmp(&left.hops))
            .then_with(|| left.nodeId.cmp(&right.nodeId))
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Advertised coordinates preserve the known carrier for IPv4, IPv6 and explicit URLs.
    #[test]
    fn dial_coordinates_include_the_known_transport() {
        for (address, transport, expected) in [
            (
                "192.0.2.4:37195",
                PeerTransport::Tcp,
                "tcp://192.0.2.4:37195",
            ),
            (
                "[2001:db8::4]:37195",
                PeerTransport::Tcp,
                "tcp://[2001:db8::4]:37195",
            ),
            (
                "192.0.2.4:37195",
                PeerTransport::Http,
                "http://192.0.2.4:37195/link",
            ),
            (
                "wss://peer.example/link",
                PeerTransport::WebSocket,
                "wss://peer.example/link",
            ),
        ] {
            let rendered = connectionAddressFor(address, transport);
            assert_eq!(rendered, expected);
            assert!(url::Url::parse(&rendered).is_ok());
        }
    }

    /// Pending, established and cancelled work all share the same atomic automatic budget.
    #[test]
    fn capacity_is_reserved_before_negotiation_and_released_on_drop() {
        let service = super::super::single_channel_tests::service();
        let mut connections = (0..service.state.limits.maxConnections)
            .map(|_| service.reserveConnection().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            service.reserveConnection().unwrap_err().code,
            "PEER_CONNECTION_LIMIT"
        );
        connections.pop();
        assert!(service.reserveConnection().is_ok());
        let budget = service.state.automaticSlots.clone();
        let mut reservations = (0..service.state.limits.automaticConnections)
            .map(|_| budget.clone().try_acquire_owned().unwrap())
            .collect::<Vec<_>>();
        assert!(budget.clone().try_acquire_owned().is_err());
        let permit = reservations.pop().unwrap();
        let entry = Credential {
            peer: "peer".into(),
            spaceId: "test-space".into(),
            secret: vec![1; 32],
            expiresAt: 30_000,
            establishedAt: None,
            _permit: Arc::new(permit),
        };
        assert_eq!(budget.available_permits(), 0);
        drop(entry);
        assert_eq!(budget.available_permits(), 1);
    }

    /// Capabilities cannot be reused, substituted between peers or replayed after their deadline.
    #[test]
    fn space_capability_is_bound_to_member_scope_lifetime_and_one_handshake() {
        let service = super::super::single_channel_tests::service();
        let now = service.discoveryNow().unwrap();
        let permit = service
            .state
            .automaticSlots
            .clone()
            .try_acquire_owned()
            .unwrap();
        let ticket = Arc::new(Credential {
                peer: "peer".into(),
                spaceId: "test-space".into(),
                secret: vec![7; 32],
                expiresAt: now.saturating_add(OFFER_LIFETIME_MS),
                establishedAt: None,
                _permit: Arc::new(permit),
        });
        service.state.updateMesh(|mesh| { mesh.credentials.insert("ticket".into(), ticket.clone()); });
        assert_eq!(
            service.spaceHandshakeSecret("peer", "ticket").unwrap(),
            vec![7; 32]
        );
        assert!(service.spaceHandshakeSecret("other", "ticket").is_err());
        service.claimSpaceCredential("peer", "ticket").unwrap();
        assert!(service.spaceHandshakeSecret("peer", "ticket").is_err());
        service.validateSpaceCredential("peer", "ticket").unwrap();
        assert!(service.validateSpaceCredential("other", "ticket").is_err());
        service.state.updateMesh(|mesh| {
            let entry = Arc::make_mut(mesh.credentials.get_mut("ticket").unwrap());
            entry.establishedAt = None;
            entry.expiresAt = 0;
        });
        assert!(service.spaceHandshakeSecret("peer", "ticket").is_err());
    }

    /// Exploration is fair across members and starts with useful multi-hop shortcuts.
    #[test]
    fn candidate_ranking_explores_untried_long_paths_before_retrying_failures() {
        let mut candidates = vec![
            SpaceConnectionCandidate {
                nodeId: "retried".into(),
                hops: 5,
            },
            SpaceConnectionCandidate {
                nodeId: "near".into(),
                hops: 2,
            },
            SpaceConnectionCandidate {
                nodeId: "far".into(),
                hops: 4,
            },
        ];
        let probes = BTreeMap::from([(
            "retried".into(),
            Probe {
                attemptedAt: 10,
                ..Probe::default()
            },
        )]);
        rankCandidates(&mut candidates, &probes);
        assert_eq!(
            candidates
                .iter()
                .map(|candidate| candidate.nodeId.as_str())
                .collect::<Vec<_>>(),
            ["far", "near", "retried"]
        );
    }
}
