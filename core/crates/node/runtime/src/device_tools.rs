//! Authenticated device tool entrypoint, shared by direct and relayed watches.
use super::*;
use operit_rslink_runtime::{decode_core_arg, object_args};
use operit_tools::tools::DeviceTools::{DeviceToolService, DEVICE_TOOL_TARGET};

impl CoreNodeRouter {
    /// Opens the end-to-end peer channel, including a negotiated relay carrier.
    /// The request is never delivered by a forwarding Core on behalf of its origin.
    pub async fn watchAuthenticatedPeer(
        &self,
        node: String,
        request: CoreWatchRequest,
    ) -> Result<CoreEventStream, CoreLinkError> {
        let mut route = self.initialRoute(node.clone(), request)?;
        route.ttl = 0;
        let peers = self.connectAuthenticatedPeer(&node).await?;
        peers.watch(&node, route).await
    }

    pub(super) async fn connectAuthenticatedPeer(
        &self,
        node: &str,
    ) -> Result<Arc<dyn RuntimePeerService>, CoreLinkError> {
        let peers = self.nodeServices().map_err(CoreLinkError::internal)?.peers();
        peers.connectPeer(node).await.map_err(|error| {
            CoreLinkError::new(
                "CODEX_PEER_UNAVAILABLE",
                format!("Device connection unavailable ({})", error.code),
            )
        })?;
        Ok(peers)
    }

    pub(super) fn codexWindowKey(method: &str, args: &CoreValue) -> Result<Option<String>, CoreLinkError> {
        if !matches!(method, "captureDeviceFrame" | "submitDeviceInputs") {
            return Ok(None);
        }
        let id: Option<String> = decode_core_arg(&mut object_args(args.clone())?, "windowId")?;
        Ok(id.filter(|id| id.starts_with("moss-codex:")))
    }

    pub(super) fn requireCodexWindowPeer(
        previous: &str,
        origin: &str,
        key: &str,
    ) -> Result<(), CoreLinkError> {
        use operit_runtime::services::RuntimeDeviceSurfaceService::codexWindowAllowsPeer;
        if previous != origin || !codexWindowAllowsPeer(key, origin) {
            return Err(CoreLinkError::new("ROUTE_PERMISSION_DENIED", "Codex desktop access ended."));
        }
        Ok(())
    }

    pub fn bindDeviceToolService(&self, service: Arc<dyn DeviceToolService>) -> Result<(), String> {
        self.deviceToolService
            .set(service)
            .map_err(|_| "Device tool service is already initialized".into())
    }

    fn requireDeviceToolMember(&self, origin: &str) -> Result<(), CoreLinkError> {
        let policy = RoutingPolicy::load(&self.networkControlStore)
            .map_err(CoreLinkError::internal)?;
        requireRouteMember(
            policy.space.members.iter().any(|node| node == origin), &policy.blocked, origin,
            RouteParticipant::Origin,
        )?;
        requireRouteMember(
            policy.space.members.contains(&self.localNodeId), &policy.blocked, &self.localNodeId,
            RouteParticipant::Target,
        )
    }

    /// This surface accepts only explicit Target routing; it never falls back to another device.
    pub fn openDeviceToolWatch(
        &self,
        request: CoreWatchRequest,
        origin: String,
        kind: RoutedCoreRequestKind,
    ) -> Result<CoreEventStream, CoreLinkError> {
        if request.target != DEVICE_TOOL_TARGET || kind != RoutedCoreRequestKind::Target {
            return Err(CoreLinkError::new(
                "DEVICE_TOOL_ROUTE_INVALID",
                "Device tools require explicit Target routing",
            ));
        }
        self.requireDeviceToolMember(&origin)?;
        self.deviceToolService
            .get()
            .ok_or_else(|| {
                CoreLinkError::new(
                    "DEVICE_TOOLS_UNAVAILABLE",
                    "This device has no Core tool service",
                )
            })?
            .open(request, origin)
    }
}
