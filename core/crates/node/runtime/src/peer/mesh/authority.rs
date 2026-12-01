//! Volatile, member-scoped connection capabilities; manual pairing credentials stay with PeerStateStore.
use super::*;

impl HostRuntimePeerService {
    /// Reserves total connection capacity before opening any new carrier.
    pub(in crate::HostRuntimePeerService) fn reserveConnection(
        &self,
    ) -> Result<OwnedSemaphorePermit, CoreLinkError> {
        self.state
            .connectionSlots
            .clone()
            .try_acquire_owned()
            .map_err(|_| {
                CoreLinkError::new(
                    "PEER_CONNECTION_LIMIT",
                    "The node's connection budget is exhausted",
                )
            })
    }

    /// Requires both endpoints to remain admitted in the same locally replayed Space.
    pub(super) fn requireSpaceScope(&self, node: &str) -> Result<String, CoreLinkError> {
        self.requirePeerConnectionAllowed(node)?;
        let scope = self.router()?.spaceChannelScope(node)?.ok_or_else(|| {
            CoreLinkError::new(
                "SPACE_CONNECTION_REVOKED",
                "Connection requires two active members of the current Space",
            )
        })?;
        if self
            .state
            .store
            .blockedAutomaticConnections(&scope)
            .map_err(error)?
            .contains(node)
        {
            return Err(CoreLinkError::new(
                "SPACE_CONNECTION_BLOCKED",
                "This automatic edge was disabled by the local operator",
            ));
        }
        Ok(scope)
    }

    /// Issues a bounded, one-use handshake capability over the caller's existing Space route.
    pub(in crate::HostRuntimePeerService) async fn createSpaceOffer(
        &self,
        node: &str,
    ) -> Result<SpaceConnectionOffer, CoreLinkError> {
        let spaceId = self.requireSpaceScope(node)?;
        if self.hasLiveChannel(node) {
            return Err(CoreLinkError::new(
                "PEER_CHANNEL_EXISTS",
                "Peer already has an authenticated Link channel",
            ));
        }
        let permit = self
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
        let (sockets, interfaces) = self.listenerCoordinates().await?;
        let mut addresses = if sockets.is_empty() {
            Vec::new()
        } else {
            crate::PeerConnectionCode::connectionAddresses(&sockets, &interfaces)?
        };
        if self.state.store.relayConfig().map_err(error)?.is_some() {
            addresses.extend(self.pairingAddresses().await?);
        }
        addresses.sort();
        addresses.dedup();
        addresses.truncate(32);
        if addresses.is_empty() {
            return Err(CoreLinkError::new(
                "SPACE_CONNECTION_UNAVAILABLE",
                "Member has no active listener address",
            ));
        }
        let now = self.discoveryNow()?;
        let token = uuid::Uuid::new_v4().to_string();
        let secret = crypto::random()?.to_vec();
        let offer = SpaceConnectionOffer {
            spaceId: spaceId.clone(),
            nodeId: self.state.nodeId.clone(),
            token: token.clone(),
            secret: BASE64.encode(&secret),
            addresses,
        };
        // Recheck after address enumeration, which may yield to a concurrent Space change.
        if self.requireSpaceScope(node)? != spaceId {
            return Err(error("Space changed during connection negotiation"));
        }
        let mut mesh = self.state.mesh.lock().unwrap_or_else(|p| p.into_inner());
        if mesh.credentials.values().any(|entry| entry.peer == node)
            || (mesh.dialing.contains(node) && self.state.nodeId.as_str() < node)
        {
            return Err(CoreLinkError::new(
                "SPACE_CONNECTION_PENDING",
                "Member already has a reserved connection attempt",
            ));
        }
        mesh.credentials.insert(
            token,
            Credential {
                peer: node.into(),
                spaceId,
                secret,
                expiresAt: now.saturating_add(OFFER_LIFETIME_MS),
                establishedAt: None,
                _permit: permit,
            },
        );
        drop(mesh);
        self.changed();
        Ok(offer)
    }

    /// Reads a pending capability only for its exact member, Space and monotonic lifetime.
    pub(in crate::HostRuntimePeerService) fn spaceHandshakeSecret(
        &self,
        node: &str,
        token: &str,
    ) -> Result<Vec<u8>, CoreLinkError> {
        let scope = self.requireSpaceScope(node)?;
        let now = self.discoveryNow()?;
        let mesh = self.state.mesh.lock().unwrap_or_else(|p| p.into_inner());
        let entry = mesh
            .credentials
            .get(token)
            .ok_or_else(|| error("Unknown Space connection capability"))?;
        if entry.peer != node
            || entry.spaceId != scope
            || entry.establishedAt.is_some()
            || now >= entry.expiresAt
        {
            return Err(error(
                "Space connection capability is expired, consumed or outside its scope",
            ));
        }
        Ok(entry.secret.clone())
    }

    /// Consumes a handshake capability after possession was proved, without creating a pairing.
    pub(in crate::HostRuntimePeerService) fn claimSpaceCredential(
        &self,
        node: &str,
        token: &str,
    ) -> Result<(), CoreLinkError> {
        self.spaceHandshakeSecret(node, token)?;
        let now = self.discoveryNow()?;
        let mut mesh = self.state.mesh.lock().unwrap_or_else(|p| p.into_inner());
        let entry = mesh
            .credentials
            .get_mut(token)
            .ok_or_else(|| error("Space connection capability was revoked"))?;
        if entry.establishedAt.is_some() {
            return Err(error("Space connection capability was already consumed"));
        }
        entry.establishedAt = Some(now);
        entry.secret.clear();
        Ok(())
    }

    /// Revalidates the Space grant at every inbound operation, including open streams.
    pub(in crate::HostRuntimePeerService) fn validateSpaceCredential(
        &self,
        node: &str,
        token: &str,
    ) -> Result<(), CoreLinkError> {
        let scope = self.requireSpaceScope(node)?;
        let mesh = self.state.mesh.lock().unwrap_or_else(|p| p.into_inner());
        match mesh.credentials.get(token) {
            Some(entry)
                if entry.peer == node
                    && entry.spaceId == scope
                    && entry.establishedAt.is_some() =>
            {
                Ok(())
            }
            _ => Err(CoreLinkError::new(
                "SPACE_CONNECTION_REVOKED",
                "Space connection authority was revoked",
            )),
        }
    }

    /// Returns actual automatic channels without inferring manual pairing from connectivity.
    pub(in crate::HostRuntimePeerService) fn automaticPeers(&self) -> BTreeSet<String> {
        let peers = self
            .state
            .mesh
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .credentials
            .values()
            .filter(|entry| entry.establishedAt.is_some())
            .map(|entry| entry.peer.clone())
            .collect::<BTreeSet<_>>();
        peers
            .into_iter()
            .filter(|node| self.hasLiveChannel(node))
            .collect()
    }

    /// Projects only currently reserved outgoing and incoming automatic attempts.
    pub(in crate::HostRuntimePeerService) fn connectingSpacePeers(&self) -> BTreeSet<String> {
        let now = match self.discoveryNow() {
            Ok(now) => now,
            Err(_) => return BTreeSet::new(),
        };
        let mesh = self.state.mesh.lock().unwrap_or_else(|p| p.into_inner());
        mesh.dialing
            .iter()
            .cloned()
            .chain(
                mesh.credentials
                    .values()
                    .filter(|entry| entry.establishedAt.is_none() && entry.expiresAt > now)
                    .map(|entry| entry.peer.clone()),
            )
            .collect()
    }
}
