//! Shared authenticated peer-session routing boundary.
//! The pairing/session implementation calls this boundary; Core and Edge provide
//! different local execution backends without duplicating the access protocol.
use async_trait::async_trait;
use operit_link::{
    CoreCallRequest, CoreCallResponse, CoreEvent, CoreEventStream, CoreLinkError,
    CoreLinkPushSession, CorePushRequest, CoreWatchRequest, RoutedCoreRequest,
};

/// A short-lived, receiver-issued capability delivered over an admitted Space route.
/// This is volatile connection authority, never a manual pairing credential.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct SpaceConnectionOffer {
    pub spaceId: String,
    pub nodeId: String,
    pub token: String,
    pub secret: String,
    pub addresses: Vec<String>,
}

/// Same-Space connection negotiation uses ordinary routed Calls, independently of sync.
pub const SPACE_CONNECTION_TARGET: &str = "node.space.connections";

/// Peer storage streams share this routing target across Core and the session writer.
pub(crate) const NODE_SYNC_TARGET: &str = "$node.sync";

/// A reachable member and the cost of its current route, used to select useful new edges.
pub struct SpaceConnectionCandidate {
    pub nodeId: String,
    pub hops: u32,
}

#[async_trait(?Send)]
pub trait PeerRouter: Send + Sync {
    /// Proves that retiring an edge leaves its member reachable through the remaining graph.
    fn canRetireSpaceConnection(&self, _node: &str) -> Result<bool, CoreLinkError> { Ok(false) }
    fn localNodeId(&self) -> String;
    /// Declares whether connection policy is owned by an endpoint projection rather than a Core journal.
    fn nodeLocalControlProjection(&self) -> bool { false }
    /// Reads revocation through the router's authority backend. Endpoint
    /// adapters reuse their installed node-local projection instead of linking
    /// Core's replicated preference backend into the shared session engine.
    #[cfg(feature = "peer-runtime")]
    fn peerConnectionRevoked(
        &self, storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>, node: &str,
    ) -> Result<bool, String> {
        use operit_store::NetworkControlStore::NetworkControlStore;
        let control = if self.nodeLocalControlProjection() {
            NetworkControlStore::newNodeLocal(storage)
        } else {
            NetworkControlStore::new(storage)
        }?;
        control.nodeIsDisconnected(node)
    }
    async fn routedCall(
        &self,
        previousNodeId: String,
        request: RoutedCoreRequest<CoreCallRequest>,
    ) -> CoreCallResponse;
    /// Optional standard encoded reply for bounded local handlers. Returning
    /// None uses ordinary dispatch. This runs after the same channel validation;
    /// implementations must retain their ordinary route and business checks.
    async fn prepareRoutedCall(
        &self, _previousNodeId: &str, _request: &RoutedCoreRequest<CoreCallRequest>,
    ) -> Option<Result<Vec<u8>, CoreLinkError>> { None }
    /// Optional ingress for an owned standard encoded Call. Returning None must
    /// leave the bytes unchanged; a handled Call may release them after decoding. Validation
    /// and response transmission keep the same shared channel boundaries.
    async fn prepareEncodedCall(&self, _previousNodeId: &str, _bytes: &mut Vec<u8>) -> Option<Result<Vec<u8>, CoreLinkError>> { None }
    async fn routedWatchSnapshot(
        &self,
        previousNodeId: String,
        request: RoutedCoreRequest<CoreWatchRequest>,
    ) -> Result<CoreEvent, CoreLinkError>;
    async fn routedWatch(
        &self,
        previousNodeId: String,
        request: RoutedCoreRequest<CoreWatchRequest>,
    ) -> Result<CoreEventStream, CoreLinkError>;
    async fn routedOpenPush(
        &self,
        previousNodeId: String,
        request: RoutedCoreRequest<CorePushRequest>,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError>;
    /// Returns the current Space scope for a directly paired peer. `None` is
    /// the normal answer for a standalone Edge that has no Space membership.
    fn spaceChannelScope(&self, peerNodeId: &str) -> Result<Option<String>, CoreLinkError>;

    /// Lists eligible members reachable through the existing authenticated graph.
    fn spaceConnectionCandidates(&self) -> Result<Vec<SpaceConnectionCandidate>, CoreLinkError> {
        Ok(Vec::new())
    }

    /// Requests a receiver-issued connection capability through an existing Space route.
    async fn requestSpaceConnection(&self, _node: &str) -> Result<SpaceConnectionOffer, CoreLinkError> {
        Err(CoreLinkError::new("SPACE_CONNECTION_UNAVAILABLE", "This router cannot negotiate Space connections"))
    }
}
