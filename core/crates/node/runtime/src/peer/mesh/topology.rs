//! Live connection announcements and quality exchange, independent of business replication.
use super::*;

impl HostRuntimePeerService {
    /// Schedules the next topology publication immediately after a carrier changes state.
    pub(in crate::HostRuntimePeerService) fn invalidateConnectionTopology(&self) {
        self.state
            .mesh
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .nextTopologyAt = 0;
    }
    /// Selects the owning store's projection mode without platform branches or duplicated wire code.
    pub(super) fn meshSpaceStore(
        &self,
    ) -> Result<operit_store::CoreSpaceStore::CoreSpaceStore, CoreLinkError> {
        let storage = self
            .state
            .host
            .runtimeStorageHost
            .clone()
            .ok_or_else(|| error("Storage Host is not installed"))?;
        Ok(if self.router()?.nodeLocalControlProjection() {
            operit_store::CoreSpaceStore::CoreSpaceStore::newNodeLocal(storage)
        } else {
            operit_store::CoreSpaceStore::CoreSpaceStore::new(storage)
        })
    }

    /// Publishes live adjacency and measured latency independently of business data replication.
    pub(in crate::HostRuntimePeerService) fn publishConnectionTopology(
        &self,
    ) -> Result<bool, CoreLinkError> {
        let now = self.discoveryNow()?;
        let (publish, exchange) = {
            let mut mesh = self.state.mesh.lock().unwrap_or_else(|p| p.into_inner());
            let publish = now >= mesh.nextTopologyAt;
            let exchange = publish || mesh.topologyDirty;
            mesh.topologyDirty = false;
            if publish {
                mesh.nextTopologyAt = now.saturating_add(15_000);
            }
            (publish, exchange)
        };
        if !publish {
            return Ok(exchange);
        }
        let store = self.meshSpaceStore()?;
        let router = self.router()?;
        let active = self
            .activePeerNodeIds()?
            .into_iter()
            .filter_map(|node| match router.spaceChannelScope(&node) {
                Ok(Some(_)) => Some(Ok(node)),
                Ok(None) => None,
                Err(e) => Some(Err(e)),
            })
            .collect::<Result<Vec<_>, _>>()?;
        store
            .publishLocalAdjacency(active.clone(), 45_000, 20_000)
            .map_err(CoreLinkError::internal)?;
        let mut hints = self
            .state
            .mesh
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .dialHints
            .clone();
        for peer in self.pairedPeers()? {
            if !peer.outbound {
                continue;
            }
            let record = self.outbound(&peer.nodeId)?;
            let transport = parseTransport(&record.transport)?;
            if isNetworkTransport(transport) || transport == PeerTransport::Relay {
                hints.insert(
                    peer.nodeId,
                    vec![connectionAddressFor(&record.endpoint, transport)],
                );
            }
        }
        // Listener coordinates may be shared; URL-carried credentials remain node-local.
        for addresses in hints.values_mut() {
            addresses.retain(|address| shareableAddress(address));
        }
        hints.retain(|_, addresses| !addresses.is_empty());
        store
            .publishLocalConnectionMetadata(&self.automaticPeers(), hints)
            .map_err(CoreLinkError::internal)?;
        for peer in active {
            let Some(channel) = self.peerChannel(&peer) else {
                continue;
            };
            let Some(rtt) = channel.smoothedRttMs() else {
                continue;
            };
            let timestamp = currentTimeMillis();
            store
                .publishLocalLinkAdvertisement(
                    operit_store::CoreSpaceStore::CoreSpaceLinkAdvertisement {
                        targetNodeId: peer,
                        channelEpoch: channel.generation().to_string(),
                        sequence: now.saturating_add(1),
                        measuredAt: timestamp,
                        expiresAt: timestamp.saturating_add(45_000),
                        smoothedRttMs: rtt,
                        lossPermille: 0,
                        congestionPermille: 0,
                    },
                )
                .map_err(CoreLinkError::internal)?;
        }
        self.changed();
        Ok(exchange)
    }

    /// Imports a bounded, admitted-Space topology snapshot and returns the current projection.
    pub(in crate::HostRuntimePeerService) fn exchangeConnectionTopology(
        &self,
        peer: &str,
        value: CoreValue,
    ) -> Result<CoreValue, CoreLinkError> {
        let scope = self.requireSpaceScope(peer)?;
        let incoming: TopologyExchange =
            fromCoreValue(value).map_err(|e| CoreLinkError::internal(e.to_string()))?;
        if incoming.spaceId != scope || incoming.records.len() > 256 {
            return Err(error(
                "Topology exchange has an invalid Space or record budget",
            ));
        }
        let store = self.meshSpaceStore()?;
        let previous = store.topologyRecords().map_err(CoreLinkError::internal)?;
        store
            .importTopologyRecords(incoming.records)
            .map_err(CoreLinkError::internal)?;
        let current = store.topologyRecords().map_err(CoreLinkError::internal)?;
        if current != previous {
            self.state
                .mesh
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .topologyDirty = true;
            self.changed();
        }
        toCoreValue(TopologyExchange {
            spaceId: scope,
            records: current.into_values().collect(),
        })
        .map_err(|e| CoreLinkError::internal(e.to_string()))
    }

    /// Propagates topology over existing neighbors without waiting for blobs or persistence receipts.
    pub(in crate::HostRuntimePeerService) async fn synchronizeConnectionTopology(
        &self,
    ) -> Result<(), CoreLinkError> {
        use futures_util::{stream, StreamExt};
        let store = self.meshSpaceStore()?;
        let space = store.space().map_err(CoreLinkError::internal)?;
        let records = store
            .topologyRecords()
            .map_err(CoreLinkError::internal)?
            .into_values()
            .collect::<Vec<_>>();
        if records.len() > 256 {
            return Err(error("Topology exchange exceeds its record budget"));
        }
        let args = toCoreValue(TopologyExchange {
            spaceId: space.spaceId.clone(),
            records,
        })
        .map_err(|e| CoreLinkError::internal(e.to_string()))?;
        let results = stream::iter(self.activePeerNodeIds()?.into_iter())
            .map(|node| {
                let spaceId = space.spaceId.clone();
                let args = args.clone();
                async move {
                    if self.router()?.spaceChannelScope(&node)?.as_ref() != Some(&spaceId) {
                        return Ok(());
                    }
                    let request = RoutedCoreRequest {
                        spaceId,
                        originNodeId: self.state.nodeId.clone(),
                        targetNodeId: node.clone(),
                        ttl: 0,
                        routeKind: RoutedCoreRequestKind::Target,
                        payload: CoreCallRequest::new(
                            nextCoreRouteRequestId("space-topology"),
                            crate::PeerRouter::SPACE_CONNECTION_TARGET,
                            "topology",
                            args,
                        ),
                    };
                    let response = self
                        .timeout(std::time::Duration::from_secs(5), self.call(&node, request))
                        .await
                        .map_err(|_| error("Topology exchange timed out"))?;
                    let _: CoreValue = self.exchangeConnectionTopology(&node, response.result?)?;
                    Ok::<(), CoreLinkError>(())
                }
            })
            .buffer_unordered(self.state.limits.concurrentProbes)
            .collect::<Vec<_>>()
            .await;
        for result in results {
            result?;
        }
        Ok(())
    }
}

/// Rejects credential-bearing URLs without rewriting operator-supplied endpoints.
fn shareableAddress(address: &str) -> bool {
    match url::Url::parse(address) {
        Ok(url) => {
            url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
        }
        Err(_) => false,
    }
}
