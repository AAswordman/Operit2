#![allow(non_snake_case)]

use crate::EdgeNode;
use operit_edge_contract::EDGE_WATCH_PET_OBJECT_ID;
use async_trait::async_trait;
use operit_link::{
    CoreCallRequest, CoreCallResponse, CoreEvent, CoreEventStream, CoreLinkError,
    CoreLinkPushSession, CoreLinkSharedClient, CoreWatchRequest, RoutedCoreRequest,
    RoutedCoreRequestKind,
};
use operit_node_runtime::NodeSpaceService::{
    acceptSpaceControlCall, NodeSpaceContext, NodeSpaceService, NODE_SPACE_APPROVAL_TARGET,
    NODE_SPACE_CONTROL_TARGET, NODE_SPACE_TARGET,
};
use operit_node_runtime::PeerRouter::PeerRouter;
use std::sync::{Arc, OnceLock};

/// The Edge adapter uses the shared authenticated session engine and only
/// supplies local device-service execution. It has no second pairing protocol.
pub struct EdgePeerRouter {
    nodeId: String,
    node: OnceLock<Arc<dyn CoreLinkSharedClient + Send + Sync>>,
    space: OnceLock<Arc<NodeSpaceService>>,
}
impl EdgePeerRouter {
    pub fn new(nodeId: String) -> Arc<Self> {
        Arc::new(Self {
            nodeId,
            node: OnceLock::new(),
            space: OnceLock::new(),
        })
    }
    pub fn install(&self, node: Arc<EdgeNode>) -> Result<(), String> {
        self.installClient(node)
    }
    /// Installs the product's local Link services behind the same authorization router.
    /// A renderer can supply native services without constructing unused GPIO services.
    pub fn installClient(&self, node: Arc<dyn CoreLinkSharedClient + Send + Sync>) -> Result<(), String> {
        self.node
            .set(node)
            .map_err(|_| "Edge node already installed".into())
    }
    pub fn installSpace(&self, space: Arc<NodeSpaceService>) -> Result<(), String> {
        self.space
            .set(space)
            .map_err(|_| "Edge Space services already installed".into())
    }
    fn node(&self) -> Result<Arc<dyn CoreLinkSharedClient + Send + Sync>, CoreLinkError> {
        self.node
            .get()
            .cloned()
            .ok_or_else(|| CoreLinkError::internal("Edge services are not installed"))
    }
    fn check(&self, request: &RoutedCoreRequest<impl Clone>) -> Result<(), CoreLinkError> {
        if request.targetNodeId != self.nodeId {
            return Err(CoreLinkError::new(
                "EDGE_ROUTE_TARGET_MISMATCH",
                "Edge request targets a different node",
            ));
        }
        if request.routeKind != RoutedCoreRequestKind::Target {
            return Err(CoreLinkError::new(
                "EDGE_ROUTE_UNSUPPORTED",
                "Standalone Edge only accepts target routes",
            ));
        }
        Ok(())
    }
    fn checkSpaceOrigin(&self, previous: &str, request: &RoutedCoreRequest<CoreCallRequest>) -> Result<(), CoreLinkError> {
        if request.originNodeId != previous || (request.payload.target == NODE_SPACE_TARGET && request.ttl != 0) {
            return Err(CoreLinkError::new("PEER_DIRECT_CALL_REQUIRED", "Edge Space calls cannot be relayed"));
        }
        Ok(())
    }

    /// Requires a live direct pairing and current shared membership for watch preferences.
    fn checkWatchManagement(&self, previous: &str, request: &RoutedCoreRequest<CoreCallRequest>) -> Result<(), CoreLinkError> {
        self.checkSpaceOrigin(previous, request)?;
        if self.spaceChannelScope(previous)?.as_deref() != Some(request.spaceId.as_str()) {
            return Err(CoreLinkError::new(
                "EDGE_WATCH_SPACE_REQUIRED",
                "The controller and watch must be admitted to the same Space",
            ));
        }
        Ok(())
    }

}
#[async_trait(?Send)]
impl PeerRouter for EdgePeerRouter {
    /// Lightweight endpoints select member candidates through their admitted Core entries.
    fn spaceConnectionCandidates(&self) -> Result<Vec<operit_node_runtime::PeerRouter::SpaceConnectionCandidate>, CoreLinkError> {
        let Some(space) = self.space.get() else { return Ok(Vec::new()); };
        let peers = space.peers().map_err(CoreLinkError::internal)?;
        if peers.activePeerNodeIds()?.is_empty() { return Ok(Vec::new()); }
        let current = space.spaceStore().space().map_err(CoreLinkError::internal)?;
        let mut candidates = Vec::new();
        for node in current.members {
            if self.spaceChannelScope(&node)?.is_some() {
                candidates.push(operit_node_runtime::PeerRouter::SpaceConnectionCandidate { nodeId: node, hops: 2 });
            }
        }
        Ok(candidates)
    }

    /// Sends the same Space connection request through an existing admitted entry.
    async fn requestSpaceConnection(&self, node: &str) -> Result<operit_node_runtime::PeerRouter::SpaceConnectionOffer, CoreLinkError> {
        let space = self.space.get().ok_or_else(|| CoreLinkError::internal("Edge Space services are not installed"))?;
        let peers = space.peers().map_err(CoreLinkError::internal)?;
        let current = space.spaceStore().space().map_err(CoreLinkError::internal)?;
        let mut entry = None;
        for peer in peers.activePeerNodeIds()? {
            if self.spaceChannelScope(&peer)?.is_some() { entry = Some(peer); break; }
        }
        let entry = entry.ok_or_else(|| CoreLinkError::new("SPACE_CONNECTION_UNAVAILABLE", "No admitted Space entry is connected"))?;
        let ttl = u32::try_from(current.members.len()).map_err(|e| CoreLinkError::internal(e.to_string()))?;
        let request = RoutedCoreRequest { spaceId: current.spaceId, originNodeId: self.nodeId.clone(),
            targetNodeId: node.into(), ttl, routeKind: RoutedCoreRequestKind::Target,
            payload: CoreCallRequest::new(operit_link::nextCoreRouteRequestId("edge-space-connection"),
                operit_node_runtime::PeerRouter::SPACE_CONNECTION_TARGET, "offer", operit_link::CoreValue::Null) };
        let response = peers.call(&entry, request).await;
        operit_link::fromCoreValue(response.result?).map_err(|e| CoreLinkError::internal(e.to_string()))
    }
    /// Edge permission reads use the node-local authority installed by NodeSpaceService.
    fn nodeLocalControlProjection(&self) -> bool { true }
    fn peerConnectionRevoked(
        &self, _storage: Arc<dyn operit_host_api::RuntimeStorageHost>, node: &str,
    ) -> Result<bool, String> {
        self.space.get().ok_or("Edge Space services are not installed")?
            .networkControlStore().nodeIsDisconnected(node)
    }
    fn localNodeId(&self) -> String {
        self.nodeId.clone()
    }
    async fn routedCall(
        &self,
        previous: String,
        request: RoutedCoreRequest<CoreCallRequest>,
    ) -> CoreCallResponse {
        let id = request.payload.requestId.clone();
        if let Err(e) = self.check(&request) {
            return CoreCallResponse::err(id, e);
        }
        if request.payload.target == operit_node_runtime::PeerRouter::SPACE_CONNECTION_TARGET {
            let result = async {
                if request.payload.methodName != "offer" || request.payload.args != operit_link::CoreValue::Null
                    || self.spaceChannelScope(&previous)?.as_ref() != Some(&request.spaceId)
                    || self.spaceChannelScope(&request.originNodeId)?.as_ref() != Some(&request.spaceId) {
                    return Err(CoreLinkError::new("SPACE_CONNECTION_INVALID_REQUEST", "Connection negotiation requires admitted Space members"));
                }
                let space = self.space.get().ok_or_else(|| CoreLinkError::internal("Edge Space services are not installed"))?;
                let peers = space.peers().map_err(CoreLinkError::internal)?;
                operit_link::toCoreValue(peers.issueSpaceConnection(&request.originNodeId).await?)
                    .map_err(|e| CoreLinkError::internal(e.to_string()))
            }.await;
            return CoreCallResponse { requestId: id, result };
        }
        if request.payload.target == EDGE_WATCH_PET_OBJECT_ID {
            if let Err(error) = self.checkWatchManagement(&previous, &request) {
                return CoreCallResponse::err(id, error);
            }
        }
        if request.payload.target == NODE_SPACE_TARGET
            || request.payload.target == NODE_SPACE_APPROVAL_TARGET
            || request.payload.target == NODE_SPACE_CONTROL_TARGET
        {
            // Authenticate the direct origin, not the remaining routing budget.
            // Core's same-Space control/reviewer calls carry a positive TTL even
            // on a direct connection. Pre-admission calls remain zero-hop only.
            if let Err(error) = self.checkSpaceOrigin(&previous, &request) {
                return CoreCallResponse::err(id, error);
            }
            let Some(space) = self.space.get() else {
                return CoreCallResponse::err(
                    id,
                    CoreLinkError::new(
                        "EDGE_SPACE_UNAVAILABLE",
                        "Edge Space services are not installed",
                    ),
                );
            };
            if request.payload.target == NODE_SPACE_APPROVAL_TARGET
                || request.payload.target == NODE_SPACE_CONTROL_TARGET
            {
                match space.spaceStore().space() {
                    Ok(current) if request.spaceId == current.spaceId => {}
                    Ok(_) => {
                        return CoreCallResponse::err(
                            id,
                            CoreLinkError::new(
                                "SPACE_ID_MISMATCH",
                                "Approval traffic must belong to the current Space",
                            ),
                        )
                    }
                    Err(error) => return CoreCallResponse::err(id, CoreLinkError::internal(error)),
                }
            }
            let result = if request.payload.target == NODE_SPACE_TARGET {
                space.acceptPeerSpaceCall(&previous, request.payload)
            } else if request.payload.target == NODE_SPACE_CONTROL_TARGET {
                acceptSpaceControlCall(space.as_ref(), &previous, request.payload)
            } else {
                space
                    .acceptSpaceApprovalCall(&previous, request.payload)
                    .await
            }
            .map_err(operit_node_runtime::NodeSpaceService::spaceCallError);
            return CoreCallResponse {
                requestId: id,
                result,
            };
        }
        match self.node() {
            Ok(node) => node.call(request.payload).await,
            Err(e) => CoreCallResponse::err(id, e),
        }
    }
    fn prepareRoutedCall(&self, previous: &str, request: &RoutedCoreRequest<CoreCallRequest>) -> Option<Result<Vec<u8>, CoreLinkError>> {
        if request.payload.target != NODE_SPACE_TARGET || request.payload.methodName != "snapshot" { return None; }
        let prepare = || {
            self.check(request)?;
            self.checkSpaceOrigin(previous, request)?;
            self.space.get().ok_or_else(|| CoreLinkError::new("EDGE_SPACE_UNAVAILABLE", "Edge Space services are not installed"))
        };
        let result = match prepare() {
            Ok(space) => space.encodePeerSpaceSnapshotReply(previous, &request.payload.requestId).map_err(CoreLinkError::internal),
            Err(error) => operit_link::encodeLink(operit_link::CoreLinkResponse::Call(CoreCallResponse::err(request.payload.requestId.clone(), error)))
                .map_err(|error| CoreLinkError::internal(error.to_string())),
        };
        Some(result)
    }
    /// Dispatches authenticated Space payloads directly to their typed command decoder.
    fn prepareEncodedCall(&self, previous: &str, bytes: &mut Vec<u8>) -> Option<Result<Vec<u8>, CoreLinkError>> {
        let (id, request) = operit_node_runtime::NodeSpaceService::encodedSpaceCallHeader(bytes)?;
        let control = request.payload.target == NODE_SPACE_CONTROL_TARGET
            && matches!(request.payload.methodName.as_str(), "exchange" | "exchangeBounded");
        let bounded = request.payload.methodName == "exchangeBounded";
        let applicant = request.payload.target == NODE_SPACE_TARGET
            && matches!(request.payload.methodName.as_str(), "requestJoin" | "cancelJoin" | "joinStatus");
        if !control && !applicant && (request.payload.target != NODE_SPACE_TARGET || request.payload.methodName != "observeSpaceSnapshot") { return None; }
        let prepare = || {
            if request.payload.requestId != id { return Err(CoreLinkError::new("PEER_SECURITY", "Routed correlation mismatch")); }
            self.check(&request)?;
            self.checkSpaceOrigin(previous, &request)?;
            let space = self.space.get().ok_or_else(|| CoreLinkError::new("EDGE_SPACE_UNAVAILABLE", "Edge Space services are not installed"))?;
            if control && request.spaceId != space.spaceStore().space().map_err(CoreLinkError::internal)?.spaceId {
                return Err(CoreLinkError::new("SPACE_ID_MISMATCH", "Approval traffic must belong to the current Space"));
            }
            Ok(space)
        };
        Some(match prepare() {
            Ok(space) => if control {
                if bounded { space.encodePeerSpaceBoundedControlReply(previous, bytes, id) }
                else { space.encodePeerSpaceControlReply(previous, bytes, id) }
            } else if applicant { space.encodePeerSpaceJoinReply(previous, bytes, id, &request.payload.methodName) }
            else { space.encodePeerSpaceObservationReply(previous, bytes, id) }.map_err(CoreLinkError::internal),
            Err(error) => operit_link::encodeLink(operit_link::CoreLinkResponse::Call(CoreCallResponse::err(id, error)))
                .map_err(|error| CoreLinkError::internal(error.to_string())),
        })
    }
    async fn routedWatchSnapshot(
        &self,
        _previous: String,
        request: RoutedCoreRequest<CoreWatchRequest>,
    ) -> Result<CoreEvent, CoreLinkError> {
        self.check(&request)?;
        self.node()?.watchSnapshot(request.payload).await
    }
    async fn routedWatch(
        &self,
        _previous: String,
        request: RoutedCoreRequest<CoreWatchRequest>,
    ) -> Result<CoreEventStream, CoreLinkError> {
        self.check(&request)?;
        self.node()?.watch(request.payload).await
    }
    async fn routedOpenPush(
        &self,
        _previous: String,
        request: RoutedCoreRequest<operit_link::CorePushRequest>,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        self.check(&request)?;
        self.node()?.openPush(request.payload).await
    }
    fn spaceChannelScope(&self, peerNodeId: &str) -> Result<Option<String>, CoreLinkError> {
        match self.space.get() {
            Some(space) => space.spaceChannelScope(peerNodeId),
            None => Ok(None),
        }
    }
}
