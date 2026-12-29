use crate::PeerSync::{PeerSyncMethod, NODE_SYNC_TARGET};
use async_trait::async_trait;
use operit_link::{RoutedCoreRequest, RoutedCoreRequestKind};
use crate::RuntimePeerService::RuntimePeerService;
use crate::NodeServices::{NodeServices, PairingDirection};
use crate::space_policy::RoutingPolicy;
use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::RuntimeStorageHost;
use operit_link::route_runtime::CoreRouteRuntime;
use operit_link::{CoreCallRequest, CoreCallResponse, CoreEvent, CoreEventKind, CoreEventStream, CoreLinkClient, CoreLinkError, CoreLinkPushSession, CoreLinkSharedClient, CorePushItem, CorePushRequest, CoreValue, CoreWatchRequest, CORE_INTERNAL_TARGET, CORE_ROUTE_STREAM_SOURCE_ARGS_ARGUMENT, CORE_ROUTE_STREAM_SOURCE_METHOD_ARGUMENT, CORE_ROUTE_STREAM_SOURCE_MODE_ARGUMENT, CORE_STREAM_TARGET};
use operit_store::CoreNodeBindingStore::{CoreNodeBindingRecord, CoreNodeBindingStore};
use operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore;
use operit_store::CoreSpaceStore::{CoreSpace, CoreSpaceRoutePlan, CoreSpaceStore};
use operit_store::NetworkControlStore::NetworkControlStore;
use operit_store::PreferencesDataStore::StateFlow;
use operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID;
use serde::{Deserialize, Serialize};
use operit_tools::runtime_support::{CoreNodeToolRuntime, RuntimeCoreNodeRouteState, RuntimeCoreNodeStatus};
use operit_util::AppLogger::{AppLogger, VERBOSE_LEVEL_5, VERBOSE_LEVEL_6};
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tokio::sync::{oneshot, Mutex};

use crate::GeneratedCoreRoute;
use crate::RuntimeRemoteLinkService::{
    RuntimeRemoteLinkService, NODE_SPACE_APPROVAL_TARGET, NODE_SPACE_TARGET,
};

#[path = "peer/sync_dispatch.rs"]
mod sync_dispatch;
#[path = "peer/receipt.rs"]
mod receipt;
#[path = "route_forwarding.rs"]
mod route_forwarding;
#[path = "watch_distribution.rs"]
mod watch_distribution;
use route_forwarding::{requireNonStreamRoute, requireRouteMember, requireRoutableTarget, RouteParticipant};
#[path = "device_tools.rs"]
mod device_tools;
use operit_tools::tools::DeviceTools::{DeviceToolService, DEVICE_TOOL_TARGET};

/// Reports both persisted ownership and the device currently selected by routing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BindingRouteStatus {
    pub ownerNodeId: String,
    pub ownerPlatform: String,
    pub ownerIsLocal: bool,
    pub ownerReachable: bool,
    pub activeNodeId: String,
    pub activeIsLocal: bool,
    pub generation: i64,
}

/// Stores one push session whose CoreNode route is fixed when the stream opens.
#[derive(Clone)]
pub struct CoreNodePushTarget {
    pushId: String,
    state: Arc<Mutex<CoreNodePushState>>,
}
/// Stores the mutable sequence and session state for one routed push.
struct CoreNodePushState {
    session: Option<Box<dyn CoreLinkPushSession>>,
    nextSequence: u64,
}

/// Routes incoming Core Link traffic through CoreNode Binding and Space routing state.
#[derive(Clone)]
pub struct CoreNodeRouter {
    watches: watch_distribution::WatchDistribution,
    receipts: Arc<receipt::Channels>,
    deviceToolService: Arc<std::sync::OnceLock<Arc<dyn DeviceToolService>>>,
    peerServices: Arc<std::sync::OnceLock<NodeServices>>,
    localCore: Arc<CoreNodeLocalRuntime>,
    bindingStore: Arc<dyn CoreNodeBindingRuntime>,
    localNodeId: String,
    spaceStore: CoreSpaceStore,
    networkControlStore: NetworkControlStore,
}

/// Carries local Core capabilities into the server-side Space router.
#[derive(Clone)]
pub struct CoreNodeLocalRuntime {
    peerServices: Arc<std::sync::OnceLock<NodeServices>>,
    sharedClient: Arc<dyn CoreLinkSharedClient + Send + Sync>,
    applicationClient: Arc<dyn CoreLinkSharedClient + Send + Sync>,
    runtimeStorageHost: Arc<dyn RuntimeStorageHost>,
    targetForSchema: Arc<dyn Fn(&str) -> Option<&'static str> + Send + Sync>,
    bindCoreNodeToolRuntime:
        Arc<dyn Fn(Arc<dyn CoreNodeToolRuntime>) -> Result<(), CoreLinkError> + Send + Sync>,
    openPush: Arc<
        dyn Fn(CorePushRequest) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError>
            + Send
            + Sync,
    >,
    spaceRuntime: Arc<dyn CoreLinkSharedClient + Send + Sync>,
}

impl CoreNodeLocalRuntime {
    /// Creates the server-side capability container for one local Core.
    pub fn new(
        sharedClient: Arc<dyn CoreLinkSharedClient + Send + Sync>,
        applicationClient: Arc<dyn CoreLinkSharedClient + Send + Sync>,
        runtimeStorageHost: Arc<dyn RuntimeStorageHost>,
        targetForSchema: Arc<dyn Fn(&str) -> Option<&'static str> + Send + Sync>,
        bindCoreNodeToolRuntime: Arc<
            dyn Fn(Arc<dyn CoreNodeToolRuntime>) -> Result<(), CoreLinkError> + Send + Sync,
        >,
        openPush: Arc<
            dyn Fn(CorePushRequest) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError>
                + Send
                + Sync,
        >,
        spaceRuntime: Arc<dyn CoreLinkSharedClient + Send + Sync>,
    ) -> Self {
        Self {
            peerServices: Arc::new(std::sync::OnceLock::new()),
            sharedClient,
            applicationClient,
            runtimeStorageHost,
            targetForSchema,
            bindCoreNodeToolRuntime,
            openPush,
            spaceRuntime,
        }
    }

    /// 生成 Proxy 和应用 Router 共享已注入的通信实例；不新建会话仓库。
    pub fn withPeerServices(mut self, services: Arc<std::sync::OnceLock<NodeServices>>) -> Self {
        self.peerServices = services;
        self
    }

    /// Returns the storage host owned by the local Core.
    #[allow(non_snake_case)]
    pub fn runtimeStorageHost(&self) -> Arc<dyn RuntimeStorageHost> {
        self.runtimeStorageHost.clone()
    }

    /// Facades share execution state only within the same application instance.
    pub(crate) fn sharesApplicationWith(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.applicationClient, &other.applicationClient)
    }

    /// Resolves one generated Core schema to the local numeric object ID.
    #[allow(non_snake_case)]
    pub fn targetForSchema(&self, schema: &str) -> Option<&'static str> {
        (self.targetForSchema)(schema)
    }

    /// Installs the routing capability used by built-in tools.
    #[allow(non_snake_case)]
    fn bindCoreNodeToolRuntime(
        &self,
        runtime: Arc<dyn CoreNodeToolRuntime>,
    ) -> Result<(), CoreLinkError> {
        (self.bindCoreNodeToolRuntime)(runtime)
    }

    /// Executes one local Core call through the local shared client.
    pub async fn call(&self, request: CoreCallRequest) -> CoreCallResponse {
        let context = format!("Space request {}::{} [{}]", request.target, request.methodName, request.requestId.0);
        let correlation = request.requestId.clone();
        crate::fault_isolation::call(&context, correlation, async {
        self.sharedClient.call(request).await

        }).await
    }

    /// Executes one local application call without entering the Core service dispatcher.
    pub async fn callApplication(&self, request: CoreCallRequest) -> CoreCallResponse {
        let context = format!("Space request {}::{} [{}]", request.target, request.methodName, request.requestId.0);
        let correlation = request.requestId.clone();
        crate::fault_isolation::call(&context, correlation, async {
        self.applicationClient.call(request).await

        }).await
    }

    /// Reads one local Core watch snapshot through the local shared client.
    #[allow(non_snake_case)]
    async fn watchSnapshot(&self, request: CoreWatchRequest) -> Result<CoreEvent, CoreLinkError> {
        let context = format!("Space request {}::{} [{}]", request.target, request.propertyName, request.requestId.0);
        crate::fault_isolation::link(&context, async {
        self.sharedClient.watchSnapshot(request).await

        }).await
    }

    /// Opens one local Core watch through the local shared client.
    async fn watch(&self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        let context = format!("Space request {}::{} [{}]", request.target, request.propertyName, request.requestId.0);
        crate::fault_isolation::link(&context, async {
        self.sharedClient.watch(request).await

        }).await
    }

    /// Opens one local Core push through the supplied capability.
    #[allow(non_snake_case)]
    pub fn openPush(
        &self,
        request: CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        (self.openPush)(request)
    }

    /// Executes one Space call in the server-owned Space route namespace.
    pub(crate) async fn callSpace(&self, request: CoreCallRequest) -> CoreCallResponse {
        let context = format!("Space request {}::{} [{}]", request.target, request.methodName, request.requestId.0);
        let correlation = request.requestId.clone();
        crate::fault_isolation::call(&context, correlation, async {
        self.spaceRuntime.call(request).await

        }).await
    }

    /// Reads one Space watch snapshot in the server-owned Space route namespace.
    async fn watchSpaceSnapshot(
        &self,
        request: CoreWatchRequest,
    ) -> Result<CoreEvent, CoreLinkError> {
        let context = format!("Space request {}::{} [{}]", request.target, request.propertyName, request.requestId.0);
        crate::fault_isolation::link(&context, async {
        self.spaceRuntime.watchSnapshot(request).await

        }).await
    }

    /// Opens one Space watch in the server-owned Space route namespace.
    async fn watchSpace(
        &self,
        request: CoreWatchRequest,
    ) -> Result<CoreEventStream, CoreLinkError> {
        let context = format!("Space request {}::{} [{}]", request.target, request.propertyName, request.requestId.0);
        crate::fault_isolation::link(&context, async {
        self.spaceRuntime.watch(request).await

        }).await
    }

    /// Opens one Space push in the server-owned Space route namespace.
    async fn openSpacePush(
        &self,
        request: CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        self.spaceRuntime.openPush(request).await
    }
}

/// Exposes opaque persistent Binding operations required by CoreNode routing.
trait CoreNodeBindingRuntime: Send + Sync {
    /// Returns the complete Binding currently selected for one key.
    #[allow(non_snake_case)]
    fn binding(&self, key: &str) -> Result<CoreNodeBindingRecord, CoreLinkError>;

    /// Returns the CoreNode currently selected by one Binding key.
    #[allow(non_snake_case)]
    fn bindingNodeId(&self, key: &str) -> Result<String, CoreLinkError>;
}

impl CoreNodeBindingRuntime for CoreNodeBindingStore {
    /// Returns the complete persisted Binding record.
    #[allow(non_snake_case)]
    fn binding(&self, key: &str) -> Result<CoreNodeBindingRecord, CoreLinkError> {
        match CoreNodeBindingStore::bindingOptional(self, key) {
            Ok(Some(binding)) => Ok(binding),
            Ok(None) => Err(CoreLinkError::new(
                "CORE_BINDING_NOT_FOUND",
                format!("Binding does not exist: {key}"),
            )),
            Err(error) => Err(CoreLinkError::new("CORE_BINDING_READ_FAILED", error)),
        }
    }

    /// Returns the persisted CoreNode for one Binding key.
    #[allow(non_snake_case)]
    fn bindingNodeId(&self, key: &str) -> Result<String, CoreLinkError> {
        CoreNodeBindingRuntime::binding(self, key).map(|binding| binding.nodeId)
    }
}

impl CoreNodeRouter {
    /// 由应用装配一次；所有 Router 克隆与外围共享同一个节点服务。
    pub fn installNodeServices(&self, services: NodeServices) -> Result<(), String> {
        self.peerServices.set(services).map_err(|_| "Node services are already installed".into())
    }


    /// 同步和业务服务读取同一节点服务；未装配时明确报错，不退回旧全局连接表。
    pub fn nodeServices(&self) -> Result<&NodeServices, String> {
        self.peerServices.get().ok_or_else(|| "Node services are not installed".into())
    }

    /// Largest encoded Link message one direct peer connection can carry.
    /// Callers that build their own payloads size them against this ceiling;
    /// an uninstalled peer service falls back to the documented default.
    pub fn maxPeerMessageBytes(&self) -> usize {
        self.nodeServices()
            .map(|services| services.peers().maxMessageBytes())
            .unwrap_or(operit_peer_link::DEFAULT_MAX_PEER_MESSAGE_BYTES)
    }

    /// Creates a router over the local Core and its runtime-owned Link Access records.
    pub fn new(localCore: CoreNodeLocalRuntime) -> Result<Self, String> {
        let bindingStore = Arc::new(
            CoreNodeBindingStore::new(localCore.runtimeStorageHost())? ,
        );
        bindingStore.prepareRouting()?;
        Self::newWithRuntime(Arc::new(localCore), bindingStore)
    }

    /// Creates a router over one concrete local Core runtime implementation.
    #[allow(non_snake_case)]
    fn newWithRuntime(
        localCore: Arc<CoreNodeLocalRuntime>,
        bindingStore: Arc<dyn CoreNodeBindingRuntime>,
    ) -> Result<Self, String> {
        let localNodeId = CoreNodeIdentityStore::new(localCore.runtimeStorageHost())
            .initialize()?
            .nodeId;
        let spaceStore = CoreSpaceStore::new(localCore.runtimeStorageHost());
        let networkControlStore = NetworkControlStore::withLocalNodeId(localCore.runtimeStorageHost(), localNodeId.clone());
        if let Err(error) = crate::fault_isolation::run("initialize Space membership", || spaceStore.initialize().map(|_| ())) {
            AppLogger::w("CoreNodeRouter", &error);
        }
        let peerServices = localCore.peerServices.clone();
        localCore
            .bindCoreNodeToolRuntime(Arc::new(CoreNodeToolRouteRuntime {
                peerServices: peerServices.clone(),
                localNodeId: localNodeId.clone(),
                spaceStore: spaceStore.clone(),
                networkControlStore: networkControlStore.clone(),
            }))
            .map_err(|error| error.to_string())?;
        let router = Self {
            watches: Default::default(),
            receipts: Default::default(),
            deviceToolService: Arc::new(std::sync::OnceLock::new()),
            peerServices,
            localCore,
            bindingStore,
            localNodeId,
            spaceStore,
            networkControlStore,
        };
        operit_link::installCoreRouteRuntime(Arc::new(router.clone()));
        Ok(router)
    }

    /// Returns the stable identity of the CoreNode that owns this router.
    #[allow(non_snake_case)]
    pub fn localNodeId(&self) -> String {
        self.localNodeId.clone()
    }

    /// Resolves one generated Core schema through the owning local runtime.
    #[allow(non_snake_case)]
    pub fn targetForSchema(&self, schema: &str) -> Option<&'static str> {
        self.localCore.targetForSchema(schema)
    }

    /// Test support: installs a minimal application call client so contract
    /// fixtures can exercise persistence synchronization without the full
    /// application runtime. Must run before the router is wired into endpoints.
    #[cfg(test)]
    pub(crate) fn installTestApplicationClient(
        &mut self,
        client: Arc<dyn operit_link::CoreLinkSharedClient + Send + Sync>,
    ) {
        let runtime = Arc::make_mut(&mut self.localCore);
        runtime.targetForSchema = Arc::new(|schema: &str| {
            if schema == "application" { Some("core/server.application") } else { None }
        });
        runtime.applicationClient = client;
    }

    /// Opens a push stream whose CoreNode route remains fixed for its lifetime.
    #[allow(non_snake_case)]
    pub async fn openPush(
        &self,
        request: CorePushRequest,
    ) -> Result<CoreNodePushTarget, CoreLinkError> {
        let pushId = request.requestId.0.clone();
        let session = self.openPushSession(request).await?;
        Ok(CoreNodePushTarget {
            pushId,
            state: Arc::new(Mutex::new(CoreNodePushState {
                session: Some(session),
                nextSequence: 0,
            })),
        })
    }

    /// Sends one ordered item through a previously opened CoreNode push route.
    #[allow(non_snake_case)]
    pub async fn pushItem(
        &self,
        target: &CoreNodePushTarget,
        item: CorePushItem,
    ) -> Result<(), CoreLinkError> {
        if item.pushId != target.pushId {
            return Err(CoreLinkError::new(
                "PUSH_ID_MISMATCH",
                "push item does not belong to the opened CoreNode route",
            ));
        }
        let mut state = target.state.lock().await;
        if item.sequence != state.nextSequence {
            return Err(CoreLinkError::new(
                "PUSH_SEQUENCE_MISMATCH",
                format!(
                    "CoreNode push sequence is {}, expected {}",
                    item.sequence, state.nextSequence
                ),
            ));
        }
        state
            .session
            .as_mut()
            .ok_or_else(|| CoreLinkError::new("PUSH_CLOSED", "CoreNode push is already closed"))?
            .send(item.args)
            .await?;
        state.nextSequence += 1;
        Ok(())
    }

    /// Closes one CoreNode push route and waits for its target method to finish.
    #[allow(non_snake_case)]
    pub async fn closePush(&self, target: CoreNodePushTarget) -> Result<(), CoreLinkError> {
        let session =
            target.state.lock().await.session.take().ok_or_else(|| {
                CoreLinkError::new("PUSH_CLOSED", "CoreNode push is already closed")
            })?;
        session.close().await
    }

    /// Resolves generated request metadata to one concrete CoreNode id.
    async fn routeNodeId(&self, route: GeneratedCoreRoute) -> Result<String, CoreLinkError> {
        match route {
            GeneratedCoreRoute::Local => Ok(self.localNodeId.clone()),
            GeneratedCoreRoute::Node { nodeId } => Ok(nodeId),
            GeneratedCoreRoute::Binding { key, .. } => self.bindingRouteNodeId(&key),
        }
    }

    /// Resolves one Binding to its reachable owner or the local execution source.
    #[allow(non_snake_case)]
    fn bindingRouteNodeId(&self, key: &str) -> Result<String, CoreLinkError> {
        let targetNodeId = self.effectiveBinding(key)?.nodeId;
        operit_util::AppLogger::AppLogger::trace(
            "CoreNodeRouteTrace",
            &format!(
                "binding_target_resolve key={} local={} selected={}",
                key, self.localNodeId, targetNodeId
            ),
        );
        Ok(targetNodeId)
    }

    /// Selects local execution while the bound owner is unavailable without mutating ownership.
    fn effectiveBinding(&self, key: &str) -> Result<CoreNodeBindingRecord, CoreLinkError> {
        let mut binding = self.bindingStore.binding(key)?;
        if !self.nodeIsReachable(&binding.nodeId).map_err(CoreLinkError::internal)? {
            binding.nodeId = self.localNodeId.clone();
        }
        Ok(binding)
    }

    /// Returns persisted ownership and the effective route for an opaque binding key.
    pub fn bindingRouteStatus(&self, key: String) -> Result<BindingRouteStatus, String> {
        let binding = self.bindingStore.binding(&key).map_err(|error| error.to_string())?;
        let ownerReachable = self.nodeIsReachable(&binding.nodeId)?;
        let profiles = self.spaceStore.deviceProfiles()?;
        let profile = profiles.get(&binding.nodeId).ok_or_else(|| {
            format!("Binding owner device profile is missing: {}", binding.nodeId)
        })?;
        let ownerIsLocal = binding.nodeId == self.localNodeId;
        let activeIsLocal = key == MOSS_CHAT_ID || ownerIsLocal || !ownerReachable;
        Ok(BindingRouteStatus {
            activeNodeId: if activeIsLocal { self.localNodeId.clone() } else { binding.nodeId.clone() },
            activeIsLocal,
            ownerNodeId: binding.nodeId,
            ownerPlatform: profile.platform.clone(),
            ownerIsLocal,
            ownerReachable,
            generation: binding.generation,
        })
    }

    /// Observes generic binding and reachability changes; None marks invalid route metadata.
    pub fn bindingRouteStatusFlow(&self, key: String) -> Result<StateFlow<Option<BindingRouteStatus>>, String> {
        let (changes, mut changed) = tokio::sync::mpsc::channel(1);
        let subscription = operit_store::SyncOperationStore::subscribeSyncMutations(move || {
            let _ = changes.try_send(());
        });
        let mut peers = self.nodeServices()?.peers().subscribePeerChanges();
        let state = StateFlow::new(Some(self.bindingRouteStatus(key.clone())?));
        let (stop, mut stopped) = oneshot::channel::<()>();
        let observed = state.map(move |value| { let _keepAlive = &stop; value });
        let router = self.clone();
        defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeAsyncTask(
            "binding-route-status-watch", Box::new(move || Box::pin(async move {
                let _subscription = subscription;
                loop {
                    tokio::select! {
                        biased;
                        _ = &mut stopped => break,
                        change = changed.recv() => { if change.is_none() { break; } },
                        change = peers.recv() => {
                            if matches!(change, Err(tokio::sync::broadcast::error::RecvError::Closed)) { break; }
                        },
                    }
                    match router.bindingRouteStatus(key.clone()) {
                        Ok(status) => state.set_value(Some(status)),
                        Err(error) => {
                            state.set_value(None);
                            AppLogger::w("CoreNodeRouter", &format!("Binding status invalid: {error}"));
                        },
                    }
                }
            })),
        ).map_err(|error| error.to_string())?;
        Ok(observed)
    }

    /// Enforces the capability declared by one generated Space route.
    fn requireRoutePermission(
        &self,
        route: &crate::GeneratedSpaceRoute,
        callerNodeId: &str,
        targetNodeId: &str,
    ) -> Result<(), CoreLinkError> {
        let capability = route.permissionCapability;
        if capability.is_empty() { return Ok(()); }
        let (subject, subjectNodeId) = match route.permissionScope {
            crate::GeneratedRoutePermissionSubject::Caller => ("caller", callerNodeId),
            crate::GeneratedRoutePermissionSubject::Target => ("target", targetNodeId),
        };
        if self
            .networkControlStore
            .nodeHasCapability(subjectNodeId, capability, None)
            .map_err(CoreLinkError::internal)?
        {
            return Ok(());
        }
        AppLogger::w(
            "CoreNodeRouter",
            &format!(
                "route permission denied method={} subject={} capability={} caller={} target={}",
                route.methodName, subject, capability, callerNodeId, targetNodeId
            ),
        );
        Err(CoreLinkError::withDetails(
            "ROUTE_PERMISSION_DENIED",
            format!(
                "Space route {} requires capability {} on {} {}",
                route.methodName, capability, subject, subjectNodeId
            ),
            CoreValue::Map(BTreeMap::from([
                (
                    "method".to_string(),
                    CoreValue::String(route.methodName.to_string()),
                ),
                (
                    "subject".to_string(),
                    CoreValue::String(subject.to_string()),
                ),
                (
                    "requiredCapability".to_string(),
                    CoreValue::String(capability.to_string()),
                ),
                (
                    "callerNodeId".to_string(),
                    CoreValue::String(callerNodeId.to_string()),
                ),
                (
                    "targetNodeId".to_string(),
                    CoreValue::String(targetNodeId.to_string()),
                ),
            ])),
        ))
    }

    /// Ordinary peer calls do not carry the local user's A2A authorization.
    /// Inspect shared management APIs only when their actual target is A2A.
    fn require_peer_application_call(request: &CoreCallRequest) -> Result<(), CoreLinkError> {
        use operit_rslink_runtime::{decode_core_arg, object_args};
        use operit_runtime::core::application::ExtensionCatalogSupport::ExtensionCatalogDiagnostic;
        use operit_tools::tools::a2a::A2ARepository::PACKAGE_PREFIX;
        use operit_tools::tools::packTool::RuntimePackageManager::ToolPkgLoadIssue;
        use operit_tools::ToolExecutionManager::{AITool, ToolCall};

        let args = || object_args(request.args.clone());
        let package = |key: &str| -> Result<bool, CoreLinkError> {
            let name: String = decode_core_arg(&mut args()?, key)?;
            Ok(name.trim().starts_with(PACKAGE_PREFIX))
        };
        let restricted = match request.methodName.as_str() {
            "importA2AConfig" | "getA2AConfig" | "discoverA2AAgent" | "setA2AEnabled"
            | "deleteA2A" | "invokeA2A" => true,
            "executeTool" => {
                let tool: AITool = decode_core_arg(&mut args()?, "tool")?;
                return operit_tools::tools::DeviceTools::require_peer_tool(&ToolCall::from(&tool));
            }
            "setExtensionScope" | "getExtensionScopes" => {
                let kind: String = decode_core_arg(&mut args()?, "kind")?;
                kind == "a2a" || (kind == "package" && request.methodName == "setExtensionScope"
                    && package("id")?)
            }
            "enablePackage" | "disablePackage" | "deletePackage" | "setPackageScope" => {
                package("packageName")?
            }
            "enableToolPkgContainer" | "disableToolPkgContainer" => package("containerPackageName")?,
            "deleteToolPkgLoadIssue" => {
                let issue: ToolPkgLoadIssue = decode_core_arg(&mut args()?, "issue")?;
                issue.packageKind == "a2a"
            }
            "deleteExtensionCatalogDiagnostic" => {
                let diagnostic: ExtensionCatalogDiagnostic = decode_core_arg(&mut args()?, "diagnostic")?;
                diagnostic.package_kind == "a2a"
            }
            _ => false,
        };
        if restricted {
            return Err(CoreLinkError::new(
                "ROUTE_PERMISSION_DENIED", "A2A connection access belongs to the local client",
            ));
        }
        Ok(())
    }

    /// Enforces the declared permission for one routed call request.
    fn requireCallPermission(
        &self,
        request: &CoreCallRequest,
        callerNodeId: &str,
        targetNodeId: &str,
    ) -> Result<(), CoreLinkError> {
        let route = crate::generated_space_call_route(request).ok_or_else(|| {
            CoreLinkError::new("SPACE_ROUTE_NOT_FOUND", "Space call route is not registered")
        })?;
        self.requireRoutePermission(&route, callerNodeId, targetNodeId)
    }

    /// Enforces the declared permission for one routed watch request.
    fn requireWatchPermission(
        &self,
        request: &CoreWatchRequest,
        callerNodeId: &str,
        targetNodeId: &str,
    ) -> Result<(), CoreLinkError> {
        let route = if request.target == CORE_STREAM_TARGET {
            embeddedStreamSourceRoute(request)?
        } else {
            crate::generated_space_watch_route(request).ok_or_else(|| {
                CoreLinkError::new("SPACE_ROUTE_NOT_FOUND", "Space watch route is not registered")
            })?
        };
        self.requireRoutePermission(&route, callerNodeId, targetNodeId)
    }

    /// Enforces the declared permission for one routed push request.
    fn requirePushPermission(
        &self,
        request: &CorePushRequest,
        callerNodeId: &str,
        targetNodeId: &str,
    ) -> Result<(), CoreLinkError> {
        let Some(route) = crate::generated_space_push_route(request) else {
            return Ok(());
        };
        self.requireRoutePermission(&route, callerNodeId, targetNodeId)
    }
    /// A transport grant is usable only after both memberships have been
    /// admitted by the current Space control log; mere pairing is insufficient.
    pub(crate) fn spaceChannelScope(&self, peer: &str) -> Result<Option<String>, CoreLinkError> {
        crate::space_policy::spaceChannelScope(&self.networkControlStore, &self.localNodeId, peer)
    }

    /// Reports whether the active Peer Link graph currently proves one device reachable.
    #[allow(non_snake_case)]
    pub fn nodeIsReachable(&self, targetNodeId: &str) -> Result<bool, String> {
        if targetNodeId == self.localNodeId { return Ok(true); }
        let peers = self.nodeServices()?.peers().activePeerNodeIds().map_err(|error| error.to_string())?;
        coreNodeIsReachableThroughPeers(
            &self.localNodeId,
            &self.spaceStore,
            &self.networkControlStore,
            targetNodeId,
            &peers,
        )
    }

    /// Resolves the multi-hop route plan this device would use for one Space member.
    ///
    /// `None` covers the local device itself, a policy-disconnected member, a node outside
    /// the current Space, and any member the active Peer Link graph cannot reach.
    #[allow(non_snake_case)]
    pub fn nodeRoutePlan(&self, targetNodeId: &str) -> Result<Option<CoreSpaceRoutePlan>, String> {
        if targetNodeId == self.localNodeId { return Ok(None); }
        let peers = self.nodeServices()?.peers().activePeerNodeIds().map_err(|error| error.to_string())?;
        coreNodeRoutePlanThroughPeers(
            &self.localNodeId,
            &self.spaceStore,
            &self.networkControlStore,
            targetNodeId,
            &peers,
        )
    }

    /// Opens the generic push session selected by generated CoreNode routing metadata.
    #[allow(non_snake_case)]
    async fn openPushSession(
        &self,
        request: CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        let route = crate::generated_core_push_route(&request)?;
        if matches!(route, GeneratedCoreRoute::Node { .. }) {
            let metadata = crate::generated_space_route_for_method(&request.methodName)
                .expect("annotated node push has route metadata");
            let mut request = request;
            request.target = metadata.routeId.to_string();
            return self.openSpacePush(request).await;
        }
        let targetNodeId = self.routeNodeId(route).await?;
        self.requirePushPermission(&request, &self.localNodeId, &targetNodeId)?;
        if targetNodeId == self.localNodeId {
            return self.localCore.openPush(request);
        }
        self.openPushNode(targetNodeId, request).await
    }

    /// Builds the initial routed envelope for one explicit remote CoreNode.
    fn initialRoute<T>(
        &self,
        targetNodeId: String,
        payload: T,
    ) -> Result<RoutedCoreRequest<T>, CoreLinkError> {
        self.initialRouteWithOrigin(targetNodeId, payload, self.localNodeId.clone())
    }

    /// Builds one routed envelope while preserving its original caller identity.
    fn initialRouteWithOrigin<T>(
        &self,
        targetNodeId: String,
        payload: T,
        originNodeId: String,
    ) -> Result<RoutedCoreRequest<T>, CoreLinkError> {
        if targetNodeId == self.localNodeId {
            return Err(CoreLinkError::new(
                "CORE_NODE_TARGET_LOCAL",
                "Explicit routed target is the local CoreNode",
            ));
        }
        let policy = RoutingPolicy::load(&self.networkControlStore).map_err(CoreLinkError::internal)?;
        let space = &policy.space;
        requireRouteMember(space.members.contains(&targetNodeId), &policy.blocked, &targetNodeId, RouteParticipant::Target)?;
        let ttl = routeTtl(space)?;
        Ok(RoutedCoreRequest {
            spaceId: space.spaceId.clone(),
            originNodeId,
            targetNodeId,
            ttl,
            routeKind: RoutedCoreRequestKind::Target,
            payload,
        })
    }

    /// Builds one Space route envelope while preserving its original caller identity.
    fn initialSpaceRouteWithOrigin<T>(
        &self,
        targetNodeId: String,
        payload: T,
        originNodeId: String,
    ) -> Result<RoutedCoreRequest<T>, CoreLinkError> {
        let mut route = self.initialRouteWithOrigin(targetNodeId, payload, originNodeId)?;
        route.routeKind = RoutedCoreRequestKind::SpaceRoute;
        Ok(route)
    }

    /// Resolves one routed hop while excluding peers already proven unable to reach the target.
    #[allow(non_snake_case)]
    fn forwardRouteAvoiding<T>(
        &self,
        previousNodeId: Option<&str>,
        excludedPeerNodeIds: &BTreeSet<String>,
        mut request: RoutedCoreRequest<T>,
    ) -> Result<(Arc<dyn RuntimePeerService>, String, RoutedCoreRequest<T>), CoreLinkError> {
        let policy = RoutingPolicy::load(&self.networkControlStore).map_err(CoreLinkError::internal)?;
        Self::requireRouteSpace(&request.spaceId, &policy.space.spaceId)?;
        requireRouteMember(policy.space.members.contains(&request.targetNodeId), &policy.blocked,
            &request.targetNodeId, RouteParticipant::Target)?;
        if request.ttl == 0 {
            return Err(CoreLinkError::new(
                "CORE_NODE_ROUTE_TTL_EXHAUSTED",
                "Routed Core request TTL is exhausted",
            ));
        }
        let nextNodeId = self.nextActiveHopAvoiding(
            request.targetNodeId.clone(),
            previousNodeId,
            excludedPeerNodeIds,
            &policy,
        )?;
        request.ttl -= 1;
        let services = self.peerServices.get().ok_or_else(||
            CoreLinkError::new("PEER_SERVICE_UNAVAILABLE", "RuntimePeerService has not been installed"))?;
        Ok((services.peers(), nextNodeId, request))
    }

    /// Resolves one active first hop after removing previous and failed adjacent devices.
    #[allow(non_snake_case)]
    fn nextActiveHopAvoiding(
        &self,
        targetNodeId: String,
        previousNodeId: Option<&str>,
        excludedPeerNodeIds: &BTreeSet<String>,
        policy: &RoutingPolicy,
    ) -> Result<String, CoreLinkError> {
        let mut peers = self.nodeServices().map_err(CoreLinkError::internal)?.peers().activePeerNodeIds()?;
        if let Some(previousNodeId) = previousNodeId {
            peers.remove(previousNodeId);
        }
        for peerNodeId in excludedPeerNodeIds {
            peers.remove(peerNodeId);
        }
        let activePeers = peers.iter().cloned().collect::<Vec<_>>();
        let nextHop = policy.routePlan(&self.localNodeId, &self.spaceStore, &targetNodeId, &peers)
            .map_err(CoreLinkError::internal)?.map(|plan| plan.firstHop().to_owned());
        if nextHop.is_none() {
            AppLogger::v_with_level(
                "CoreNodeRouter",
                &format!(
                    "no active route source={} target={} previous={:?} peers={:?}",
                    self.localNodeId, targetNodeId, previousNodeId, activePeers
                ),
                VERBOSE_LEVEL_6,
            );
        }
        nextHop.ok_or_else(|| {
            CoreLinkError::new(
                "CORE_NODE_UNREACHABLE",
                format!("Device is not reachable in the current device space: {targetNodeId}"),
            )
        })
    }

    /// Checks the envelope against the current local Space identity.
    fn requireRouteSpace(spaceId: &str, currentSpaceId: &str) -> Result<(), CoreLinkError> {
        if spaceId != currentSpaceId {
            return Err(CoreLinkError::new(
                "SPACE_ID_MISMATCH",
                format!("Routed request targets Space {spaceId}, local Space is {currentSpaceId}"),
            ));
        }
        Ok(())
    }

    /// Validates an incoming routed envelope and reports whether this CoreNode is the target.
    fn validateIncomingRoute<T>(
        &self,
        previousNodeId: &str,
        request: &RoutedCoreRequest<T>,
    ) -> Result<bool, CoreLinkError> {
        self.networkControlStore.withCurrentSpaceIdState(|spaceId, policy| {
            Self::requireRouteSpace(&request.spaceId, spaceId)?;
            for (node, role) in [
                (previousNodeId, RouteParticipant::Previous),
                (request.originNodeId.as_str(), RouteParticipant::Origin),
                (request.targetNodeId.as_str(), RouteParticipant::Target),
            ] {
                let member = self.spaceStore.containsInSpace(node, spaceId).map_err(CoreLinkError::internal)?;
                requireRouteMember(member, &policy.disconnectedNodeIds, node, role)?;
            }
            Ok(request.targetNodeId == self.localNodeId)
        }).map_err(CoreLinkError::internal)?
    }

    /// Executes one call on an explicit target CoreNode.
    #[allow(non_snake_case)]
    pub async fn callNode(
        &self,
        targetNodeId: String,
        request: CoreCallRequest,
    ) -> CoreCallResponse {
        if request.target == NODE_SPACE_TARGET {
            let requestId = request.requestId.clone();
            if let Err(error) = self.requireSpaceProtocolPeer(&targetNodeId, &request.methodName) {
                return CoreCallResponse::err(requestId, error);
            }
            let spaceId = match self.spaceStore.initializeSpaceId() {
                Ok(spaceId) => spaceId,
                Err(error) => return CoreCallResponse::err(requestId, CoreLinkError::internal(error)),
            };
            let peers = match self.nodeServices() {
                Ok(services) => services.peers(),
                Err(error) => return CoreCallResponse::err(requestId, CoreLinkError::internal(error)),
            };
            return peers.call(&targetNodeId, RoutedCoreRequest {
                spaceId,
                originNodeId: self.localNodeId.clone(),
                targetNodeId: targetNodeId.clone(),
                ttl: 0,
                routeKind: RoutedCoreRequestKind::Target,
                payload: request,
            }).await;
        }
        self.callNodeWithKind(targetNodeId, request, RoutedCoreRequestKind::Target)
            .await
    }

    /// Executes one Space route call on an explicit target CoreNode.
    #[allow(non_snake_case)]
    pub async fn callNodeSpace(
        &self,
        targetNodeId: String,
        request: CoreCallRequest,
    ) -> CoreCallResponse {
        self.callNodeWithKind(targetNodeId, request, RoutedCoreRequestKind::SpaceRoute)
            .await
    }

    /// Executes one call on an explicit CoreNode with a selected request namespace.
    async fn callNodeWithKind(
        &self,
        targetNodeId: String,
        request: CoreCallRequest,
        routeKind: RoutedCoreRequestKind,
    ) -> CoreCallResponse {
        self.callNodeWithKindAndOrigin(
            targetNodeId,
            request,
            routeKind,
            self.localNodeId.clone(),
        )
        .await
    }

    /// Executes one call while preserving the original caller identity.
    async fn callNodeWithKindAndOrigin(
        &self,
        targetNodeId: String,
        request: CoreCallRequest,
        routeKind: RoutedCoreRequestKind,
        originNodeId: String,
    ) -> CoreCallResponse {
        let requestId = request.requestId.clone();
        let mut route = match if routeKind == RoutedCoreRequestKind::SpaceRoute {
            self.initialSpaceRouteWithOrigin(targetNodeId, request, originNodeId)
        } else {
            self.initialRouteWithOrigin(targetNodeId, request, originNodeId)
        } {
            Ok(value) => value,
            Err(error) => return CoreCallResponse::err(requestId, error),
        };
        match Self::codexWindowKey(&route.payload.methodName, &route.payload.args) {
            Ok(Some(_)) if route.originNodeId == self.localNodeId => {
                route.ttl = 0;
                let target = route.targetNodeId.clone();
                return match self.connectAuthenticatedPeer(&target).await {
                    Ok(peer) => peer.call(&target, route).await,
                    Err(error) => CoreCallResponse::err(requestId, error),
                };
            }
            Err(error) => return CoreCallResponse::err(requestId, error),
            _ => {}
        }
        if route.payload.target == NODE_SYNC_TARGET {
            match PeerSyncMethod::named(&route.payload.methodName) {
                Ok(method @ (PeerSyncMethod::SyncClock | PeerSyncMethod::SyncOperationsSince)) => {
                    let result = Box::pin(self.sendReceipt(method, route)).await;
                    return CoreCallResponse { requestId, result };
                }
                Err(error) => return CoreCallResponse::err(requestId, error),
                _ => {}
            }
        }
        self.forwardCall(None, route).await
    }

    /// Executes one annotation-addressed Space call through Binding-selected routing.
    pub async fn callSpace(&self, request: CoreCallRequest) -> CoreCallResponse {
        self.callSpaceWithOrigin(request, self.localNodeId.clone()).await
    }

    /// Sends one best-effort same-Space envelope along an explicitly chosen first hop.
    ///
    /// Removal notices are the only caller. After one removal the target may
    /// already be outside this device's membership view, and the hop may have
    /// lost its transit licence while it still holds the links this device no
    /// longer resolves. Every receiving node keeps its normal per-hop checks:
    /// the envelope still carries this device as the origin, and each hop
    /// validates the previous device against its own Space policy.
    #[allow(non_snake_case)]
    pub(crate) async fn sendSpaceEnvelopeAlongHop(
        &self,
        firstHop: &str,
        targetNodeId: &str,
        request: CoreCallRequest,
    ) -> CoreCallResponse {
        let requestId = request.requestId.clone();
        let space = match self.spaceStore.initialize() {
            Ok(space) => space,
            Err(error) => return CoreCallResponse::err(requestId, CoreLinkError::internal(error)),
        };
        let ttl = match routeTtl(&space) {
            Ok(ttl) => ttl,
            Err(error) => return CoreCallResponse::err(requestId, error),
        };
        let route = RoutedCoreRequest {
            spaceId: space.spaceId,
            originNodeId: self.localNodeId.clone(),
            targetNodeId: targetNodeId.to_string(),
            ttl,
            routeKind: RoutedCoreRequestKind::Target,
            payload: request,
        };
        match self.nodeServices() {
            Ok(services) => services.peers().call(firstHop, route).await,
            Err(error) => CoreCallResponse::err(requestId, CoreLinkError::internal(error)),
        }
    }

    /// Allocate bindings only for explicit creation commands on a capable executor.
    async fn prepareCreationBinding(&self, route: &crate::GeneratedSpaceRoute, key: &str,
        origin: &str) -> Result<(), CoreLinkError> {
        if route.createBindingCapability.is_empty() { return Ok(()); }
        self.requireRoutePermission(route, origin, &self.localNodeId)?;
        let profiles = self.spaceStore.deviceProfiles().map_err(CoreLinkError::internal)?;
        let bindings = CoreNodeBindingStore::new(self.localCore.runtimeStorageHost()).map_err(CoreLinkError::internal)?;
        let commit = if let Some(binding) = bindings.bindingOptional(key).map_err(CoreLinkError::internal)? {
            if !profiles.get(&binding.nodeId).is_some_and(|profile| profile.coreVersion.is_some())
                || !self.networkControlStore.nodeHasCapability(&binding.nodeId, route.createBindingCapability, None).map_err(CoreLinkError::internal)? {
                return Err(CoreLinkError::new("ROUTE_UNAVAILABLE", "Binding target cannot host Core execution"));
            }
            bindings.compareAndSet(key, &binding.nodeId, &binding.nodeId).map_err(CoreLinkError::internal)?
        } else {
            let mut members = self.spaceStore.space().map_err(CoreLinkError::internal)?.members;
            members.sort_by_key(|id| (id != &self.localNodeId, id.clone()));
            let mut selected = None;
            for member in members {
                if profiles.get(&member).is_some_and(|profile| profile.coreVersion.is_some())
                    && self.networkControlStore.nodeHasCapability(&member, route.createBindingCapability, None).map_err(CoreLinkError::internal)?
                    && (member == self.localNodeId || self.nodeIsReachable(&member).map_err(CoreLinkError::internal)?) {
                    selected = Some(member); break;
                }
            }
            let target = selected.ok_or_else(|| CoreLinkError::new("ROUTE_UNAVAILABLE", "No reachable node has the required execution capability"))?;
            bindings.create(key, &target).map_err(CoreLinkError::internal)?
        };
        if commit.binding.nodeId != self.localNodeId {
            let args = operit_link::toCoreValue(serde_json::json!({"operation": commit.operation}))
                .map_err(|error| CoreLinkError::internal(error.to_string()))?;
            let request = PeerSyncMethod::SyncApplyImmediateBindingOperation.request(
                operit_link::nextCoreRouteRequestId("binding-install"), args,
            );
            Box::pin(self.callNode(commit.binding.nodeId, request)).await.result?;
        }
        Ok(())
    }

    /// Executes one Space call while preserving its original caller identity.
    async fn callSpaceWithOrigin(
        &self,
        request: CoreCallRequest,
        originNodeId: String,
    ) -> CoreCallResponse {
        let requestId = request.requestId.clone();
        let route = match crate::generated_space_call_route(&request) {
            Some(route) => route,
            None => {
                return CoreCallResponse::err(
                    requestId,
                    CoreLinkError::new(
                        "SPACE_ROUTE_NOT_FOUND",
                        "Space call route is not registered",
                    ),
                )
            }
        };
        let address = match crate::generated_core_call_route(&request) {
            Ok(address) => address,
            Err(error) => return CoreCallResponse::err(requestId, error),
        };
        if let GeneratedCoreRoute::Binding { key, .. } = &address {
            if let Err(error) = self.prepareCreationBinding(&route, key, &originNodeId).await {
                return CoreCallResponse::err(requestId, error);
            }
        }
        let targetNodeId = match self.routeNodeId(address).await {
            Ok(value) => value,
            Err(error) => return CoreCallResponse::err(requestId, error),
        };
        if let Err(error) = self.requireRoutePermission(&route, &originNodeId, &targetNodeId) {
            return CoreCallResponse::err(requestId, error);
        }
        if targetNodeId == self.localNodeId {
            return self.localCore.callSpace(request).await;
        }
        self.callNodeWithKindAndOrigin(
            targetNodeId,
            request,
            RoutedCoreRequestKind::SpaceRoute,
            originNodeId,
        )
        .await
    }

    /// Reads one watch snapshot on an explicit target CoreNode.
    #[allow(non_snake_case)]
    pub async fn watchNodeSnapshot(
        &self,
        targetNodeId: String,
        request: CoreWatchRequest,
    ) -> Result<CoreEvent, CoreLinkError> {
        self.watchNodeSnapshotWithOrigin(targetNodeId, request, self.localNodeId.clone())
            .await
    }

    /// Reads one watch snapshot while preserving its original caller identity.
    async fn watchNodeSnapshotWithOrigin(
        &self,
        targetNodeId: String,
        request: CoreWatchRequest,
        originNodeId: String,
    ) -> Result<CoreEvent, CoreLinkError> {
        let route = self.initialRouteWithOrigin(targetNodeId, request, originNodeId)?;
        self.forwardWatchSnapshot(None, route).await
    }

    /// Opens one watch on an explicit target CoreNode.
    #[allow(non_snake_case)]
    pub async fn watchNode(
        &self,
        targetNodeId: String,
        request: CoreWatchRequest,
    ) -> Result<CoreEventStream, CoreLinkError> {
        self.watchNodeWithOrigin(targetNodeId, request, self.localNodeId.clone())
            .await
    }

    /// Opens one watch while preserving its original caller identity.
    async fn watchNodeWithOrigin(
        &self,
        targetNodeId: String,
        request: CoreWatchRequest,
        originNodeId: String,
    ) -> Result<CoreEventStream, CoreLinkError> {
        let route = self.initialRouteWithOrigin(targetNodeId, request, originNodeId)?;
        self.forwardWatch(None, route).await
    }

    /// Reads one annotation-addressed Space watch snapshot through Binding routing.
    pub async fn watchSpaceSnapshot(
        &self,
        request: CoreWatchRequest,
    ) -> Result<CoreEvent, CoreLinkError> {
        self.watchSpaceSnapshotWithOrigin(request, self.localNodeId.clone())
            .await
    }

    /// Reads one Space watch snapshot while preserving its original caller identity.
    async fn watchSpaceSnapshotWithOrigin(
        &self,
        request: CoreWatchRequest,
        originNodeId: String,
    ) -> Result<CoreEvent, CoreLinkError> {
        let route = crate::generated_space_watch_route(&request).ok_or_else(|| {
            CoreLinkError::new(
                "SPACE_ROUTE_NOT_FOUND",
                "Space watch route is not registered",
            )
        })?;
        let address = crate::resolveRouteArgument(&request.args, route.bindingArgument, route.nodeAddressed)?;
        let targetNodeId = self.routeNodeId(address).await?;
        self.requireRoutePermission(&route, &originNodeId, &targetNodeId)?;
        if targetNodeId == self.localNodeId {
            return self.localCore.watchSpaceSnapshot(request).await;
        }
        self.watchNodeSnapshotSpaceWithOrigin(targetNodeId, request, originNodeId)
            .await
    }

    /// Opens one annotation-addressed Space watch through Binding routing.
    pub async fn watchSpace(
        &self,
        request: CoreWatchRequest,
    ) -> Result<CoreEventStream, CoreLinkError> {
        self.watchSpaceWithOrigin(request, self.localNodeId.clone()).await
    }

    /// Opens one Space watch while preserving its original caller identity.
    async fn watchSpaceWithOrigin(
        &self,
        request: CoreWatchRequest,
        originNodeId: String,
    ) -> Result<CoreEventStream, CoreLinkError> {
        if request.target == CORE_STREAM_TARGET {
            return self.watchSpaceEmbeddedStreamWithOrigin(request, originNodeId).await;
        }
        let route = crate::generated_space_watch_route(&request).ok_or_else(|| {
            CoreLinkError::new(
                "SPACE_ROUTE_NOT_FOUND",
                "Space watch route is not registered",
            )
        })?;
        if route.nodeAddressed {
            let address = crate::resolveRouteArgument(&request.args, route.bindingArgument, true)?;
            let targetNodeId = self.routeNodeId(address).await?;
            self.requireRoutePermission(&route, &originNodeId, &targetNodeId)?;
            return if targetNodeId == self.localNodeId {
                self.localCore.watchSpace(request).await
            } else {
                self.watchNodeSpaceWithOrigin(targetNodeId, request, originNodeId).await
            };
        }
        let bindingKey = route.bindingKey(&request.args)?;
        if matches!(crate::resolveRouteArgument(&request.args, route.bindingArgument, false)?, GeneratedCoreRoute::Local) {
            self.requireRoutePermission(&route, &originNodeId, &self.localNodeId)?;
            return self.localCore.watchSpace(request).await;
        }
        let targetNodeId = self
            .routeNodeId(GeneratedCoreRoute::Binding {
                scope: 0,
                key: bindingKey.clone(),
            })
            .await?;
        self.requireRoutePermission(&route, &originNodeId, &targetNodeId)?;
        self.watchBindingFlow(bindingKey, request, originNodeId, None)
    }

    /// Opens one embedded stream on the CoreNode selected by its producing route.
    #[allow(non_snake_case)]
    async fn watchSpaceEmbeddedStream(
        &self,
        request: CoreWatchRequest,
    ) -> Result<CoreEventStream, CoreLinkError> {
        self.watchSpaceEmbeddedStreamWithOrigin(request, self.localNodeId.clone()).await
    }

    /// Opens one embedded stream while preserving its original caller identity.
    async fn watchSpaceEmbeddedStreamWithOrigin(
        &self,
        request: CoreWatchRequest,
        originNodeId: String,
    ) -> Result<CoreEventStream, CoreLinkError> {
        let arguments = embeddedStreamArguments(&request)?;
        let streamId = embeddedStreamStringArgument(arguments, "streamId")?;
        let sourceMethod =
            embeddedStreamStringArgument(arguments, CORE_ROUTE_STREAM_SOURCE_METHOD_ARGUMENT)?;
        let sourceMode =
            embeddedStreamStringArgument(arguments, CORE_ROUTE_STREAM_SOURCE_MODE_ARGUMENT)?;
        let sourceArgs = embeddedStreamSourceArgs(&request)?;
        let route = embeddedStreamSourceRoute(&request)?;
        let bindingKey = route.bindingKey(sourceArgs)?;
        operit_util::AppLogger::AppLogger::trace(
            "CoreNodeRouteTrace",
            &format!(
                "embedded_route_resolve requestId={} streamId={} sourceMode={} sourceMethod={} routeId={} routeMethod={} key={} local={}",
                request.requestId.0,
                streamId,
                sourceMode,
                sourceMethod,
                route.routeId,
                route.methodName,
                bindingKey,
                self.localNodeId
            ),
        );
        // Embedded stream IDs belong to the producing Core's process. A local
        // persisted snapshot cannot host a remote generation's physical stream.
        if matches!(crate::resolveRouteArgument(sourceArgs, route.bindingArgument, route.nodeAddressed)?, GeneratedCoreRoute::Local) {
            self.requireRoutePermission(&route, &originNodeId, &self.localNodeId)?;
            return self.localCore.watchSpace(request).await;
        }
        let binding = self.bindingStore.binding(&bindingKey)?;
        operit_util::AppLogger::AppLogger::trace(
            "CoreNodeRouteTrace",
            &format!(
                "embedded_route_target requestId={} streamId={} routeMethod={} local={} target={}",
                request.requestId.0, streamId, route.methodName, self.localNodeId, binding.nodeId
            ),
        );
        // Preserve transport EOF and opening errors for the observer. A fresh
        // message descriptor can reopen the source without restarting generation.
        self.watchBindingNode(&binding, request, originNodeId).await
    }

    /// Opens one push on an explicit target CoreNode.
    #[allow(non_snake_case)]
    pub async fn openPushNode(
        &self,
        targetNodeId: String,
        request: CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        let route = self.initialRoute(targetNodeId, request)?;
        self.forwardPush(None, route).await
    }

    /// Reads one Space watch snapshot while preserving its original caller identity.
    async fn watchNodeSnapshotSpaceWithOrigin(
        &self,
        targetNodeId: String,
        request: CoreWatchRequest,
        originNodeId: String,
    ) -> Result<CoreEvent, CoreLinkError> {
        let route = self.initialSpaceRouteWithOrigin(targetNodeId, request, originNodeId)?;
        self.forwardWatchSnapshot(None, route).await
    }

    /// Opens one Space watch while preserving its original caller identity.
    async fn watchNodeSpaceWithOrigin(
        &self,
        targetNodeId: String,
        request: CoreWatchRequest,
        originNodeId: String,
    ) -> Result<CoreEventStream, CoreLinkError> {
        let route = self.initialSpaceRouteWithOrigin(targetNodeId, request, originNodeId)?;
        self.forwardWatch(None, route).await
    }

    /// Opens one Space push on an explicit CoreNode while preserving its caller.
    async fn openPushNodeSpaceWithOrigin(
        &self,
        targetNodeId: String,
        request: CorePushRequest,
        originNodeId: String,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        let mut route = self.initialSpaceRouteWithOrigin(targetNodeId, request, originNodeId)?;
        if route.originNodeId == self.localNodeId
            && Self::codexWindowKey(&route.payload.methodName, &route.payload.args)?.is_some()
        {
            route.ttl = 0;
            let target = route.targetNodeId.clone();
            return self.connectAuthenticatedPeer(&target).await?.openPush(&target, route).await;
        }
        self.forwardPush(None, route).await
    }

    /// Opens one annotation-addressed Space push through Binding routing.
    pub async fn openSpacePush(
        &self,
        request: CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        self.openSpacePushWithOrigin(request, self.localNodeId.clone())
            .await
    }

    /// Opens one Space push while preserving its original caller identity.
    async fn openSpacePushWithOrigin(
        &self,
        request: CorePushRequest,
        originNodeId: String,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        let route = crate::generated_space_push_route(&request).ok_or_else(|| {
            CoreLinkError::new(
                "SPACE_ROUTE_NOT_FOUND",
                "Space push route is not registered",
            )
        })?;
        let address = crate::resolveRouteArgument(&request.args, route.bindingArgument, route.nodeAddressed)?;
        let targetNodeId = self.routeNodeId(address).await?;
        self.requireRoutePermission(&route, &originNodeId, &targetNodeId)?;
        if targetNodeId == self.localNodeId {
            return self.localCore.openSpacePush(request).await;
        }
        self.openPushNodeSpaceWithOrigin(targetNodeId, request, originNodeId)
            .await
    }

    /// Executes one generated call directly on this CoreNode after Binding validation.
    #[allow(non_snake_case)]
    async fn executeLocalCall(&self, request: CoreCallRequest) -> CoreCallResponse {
        let requestId = request.requestId.clone();
        if request.target == DEVICE_TOOL_TARGET {
            return CoreCallResponse::err(requestId, CoreLinkError::new("DEVICE_TOOL_MODE_INVALID", "Device tools require a cancellable watch"));
        }
        let applicationObjectId = self.localCore.targetForSchema("application");
        let isApplicationCall =
            applicationObjectId.is_some_and(|objectId| objectId == request.target);
        let response = if request.target == NODE_SPACE_APPROVAL_TARGET {
            let result = RuntimeRemoteLinkService::newWithRouter((*self.localCore).clone(), self.clone())
                .acceptSpaceApprovalCall(&self.localNodeId, request).await.map_err(CoreLinkError::internal);
            CoreCallResponse { requestId: requestId.clone(), result }
        } else if isApplicationCall {
            self.localCore.callApplication(request).await
        } else {
            operit_link::withCoreForceLocal(self.localCore.call(request)).await
        };
        if response.requestId != requestId {
            return CoreCallResponse::err(
                requestId,
                CoreLinkError::new(
                    "CORE_REQUEST_ID_MISMATCH",
                    "Local Core response request id mismatch",
                ),
            );
        }
        response
    }

    /// Opens one Binding watch segment on an explicit CoreNode.
    #[allow(non_snake_case)]
    async fn watchBindingNode(
        &self,
        binding: &CoreNodeBindingRecord,
        request: CoreWatchRequest,
        originNodeId: String,
    ) -> Result<CoreEventStream, CoreLinkError> {
        let targetNodeId = binding.nodeId.clone();
        if request.target == CORE_STREAM_TARGET || crate::generated_space_watch_route(&request).is_some() {
            self.requireWatchPermission(&request, &originNodeId, &targetNodeId)?;
            if targetNodeId == self.localNodeId {
                return self.localCore.watchSpace(request).await;
            }
            let mut route = self.initialSpaceRouteWithOrigin(targetNodeId, request, originNodeId)?;
            route.routeKind = RoutedCoreRequestKind::BindingWatch { generation: binding.generation };
            return self.forwardWatch(None, route).await;
        }
        if targetNodeId == self.localNodeId {
            return operit_link::withCoreForceLocal(self.localCore.watch(request)).await;
        }
        self.watchNodeWithOrigin(targetNodeId, request, originNodeId)
            .await
    }

    /// Opens a long-lived logical Binding Flow over replaceable physical watch segments.
    #[allow(non_snake_case)]
    fn watchBindingFlow(
        &self,
        bindingKey: String,
        request: CoreWatchRequest,
        originNodeId: String,
        localStream: Option<CoreEventStream>,
    ) -> Result<CoreEventStream, CoreLinkError> {
        let peerChanges = self.nodeServices().map_err(CoreLinkError::internal)?.peers().subscribePeerChanges();
        let (sender, receiver) = CoreEventStream::channel();
        let (cancelSender, cancelReceiver) = oneshot::channel();
        let router = self.clone();
        defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeAsyncTask(
                "core-node-route-binding-flow",
                Box::new(move || {
                    Box::pin(async move {
                        router
                            .pumpBindingFlow(
                                bindingKey,
                                request,
                                sender,
                                cancelReceiver,
                                originNodeId,
                                localStream,
                                peerChanges,
                            )
                            .await;
                    })
                }),
            )
            .map_err(|error| CoreLinkError::internal(error.to_string()))?;
        Ok(receiver.withOnClose(move || {
            let _ = cancelSender.send(());
        }))
    }

    /// Continuously forwards the current Binding owner into one stable outer Flow stream.
    #[allow(non_snake_case)]
    async fn pumpBindingFlow(
        &self,
        bindingKey: String,
        request: CoreWatchRequest,
        sender: tokio::sync::mpsc::UnboundedSender<CoreEvent>,
        mut cancelReceiver: oneshot::Receiver<()>,
        originNodeId: String,
        mut initialLocalStream: Option<CoreEventStream>,
        mut peerChanges: tokio::sync::broadcast::Receiver<()>,
    ) {
        let requestId = request.requestId.0.clone();
        let propertyName = request.propertyName.clone();
        let mut segmentCount = 0_u64;
        let mut initialSnapshotForwarded = false;
        let (changes, mut routeChanges) = tokio::sync::mpsc::channel(1);
        let _subscription = operit_store::SyncOperationStore::subscribeSyncMutations(move || {
            let _ = changes.try_send(());
        });
        'outer: loop {
            let binding = match self.effectiveBinding(&bindingKey) {
                Ok(binding) => binding,
                Err(error) => {
                    operit_util::AppLogger::AppLogger::e(
                        "CoreNodeRouteTrace",
                        &format!(
                            "binding_flow_binding_missing requestId={} property={} key={} error={}",
                            requestId, propertyName, bindingKey, error
                        ),
                    );
                    break;
                }
            };
            segmentCount += 1;
            let useInitialLocalStream =
                binding.nodeId == self.localNodeId && initialLocalStream.is_some();
            if binding.nodeId != self.localNodeId {
                initialLocalStream = None;
            }
            AppLogger::v_with_level(
                "CoreNodeRouteTrace",
                &format!(
                    "binding_flow_segment_open requestId={} property={} key={} segment={} owner={} generation={} localSource={}",
                    requestId,
                    propertyName,
                    bindingKey,
                    segmentCount,
                    binding.nodeId,
                    binding.generation,
                    useInitialLocalStream
                ),
                VERBOSE_LEVEL_5,
            );
            AppLogger::trace(
                "CoreNodeRouter",
                &format!(
                    "binding watch segment open requestId={} property={} owner={} generation={} localSource={}",
                    requestId,
                    propertyName,
                    binding.nodeId,
                    binding.generation,
                    useInitialLocalStream
                ),
            );
            let mut stream = if useInitialLocalStream {
                initialLocalStream
                    .take()
                    .expect("initial local stream must be present")
            } else {
                match self
                    .watchBindingNode(
                        &binding,
                        request.clone(),
                        originNodeId.clone(),
                    )
                    .await
                {
                    Ok(stream) => stream,
                    Err(error) => {
                        AppLogger::e(
                            "CoreNodeRouter",
                            &format!(
                                "binding watch segment failed requestId={} property={} owner={} generation={} error={}",
                                requestId, propertyName, binding.nodeId, binding.generation, error
                            ),
                        );
                        AppLogger::v_with_level(
                            "CoreNodeRouteTrace",
                            &format!(
                                "binding_flow_segment_open_failed requestId={} property={} key={} owner={} generation={} error={}",
                                requestId,
                                propertyName,
                                bindingKey,
                                binding.nodeId,
                                binding.generation,
                                error
                            ),
                            VERBOSE_LEVEL_6,
                        );
                        if self
                            .waitForBindingFlowRetryOrCancel(&mut cancelReceiver, &mut routeChanges, &mut peerChanges)
                            .await
                        {
                            break;
                        }
                        continue;
                    }
                }
            };
            AppLogger::trace(
                "CoreNodeRouter",
                &format!(
                    "binding watch segment stream opened requestId={} property={} owner={} generation={}",
                    requestId, propertyName, binding.nodeId, binding.generation
                ),
            );
            let mut firstEventLogged = false;

            loop {
                tokio::select! {
                    biased;
                    _ = &mut cancelReceiver => {
                        break 'outer;
                    }
                    // Check routing evidence before queued events; unchanged segments
                    // must drain without repeating persistent route reads per event.
                    routeChange = routeChanges.recv() => {
                        if routeChange.is_none() { break 'outer; }
                        if !self.bindingStillCurrent(&bindingKey, &binding) {
                            break;
                        }
                    }
                    peerChange = peerChanges.recv() => {
                        if matches!(peerChange, Err(tokio::sync::broadcast::error::RecvError::Closed)) {
                            break 'outer;
                        }
                        // Lagged notifications also require a fresh route check.
                        if !self.bindingStillCurrent(&bindingKey, &binding) {
                            break;
                        }
                    }
                    maybeEvent = stream.recv() => {
                        let Some(mut event) = maybeEvent else {
                            if !firstEventLogged {
                                AppLogger::e(
                                    "CoreNodeRouter",
                                    &format!(
                                        "binding watch segment closed before event requestId={} property={} owner={} generation={}",
                                        requestId, propertyName, binding.nodeId, binding.generation
                                    ),
                                );
                            }
                            AppLogger::v_with_level(
                                "CoreNodeRouteTrace",
                                &format!(
                                    "binding_flow_segment_closed requestId={} property={} key={} segment={} owner={} generation={}",
                                    requestId,
                                    propertyName,
                                    bindingKey,
                                    segmentCount,
                                    binding.nodeId,
                                    binding.generation
                                ),
                                VERBOSE_LEVEL_5,
                            );
                            break;
                        };
                        if !firstEventLogged {
                            firstEventLogged = true;
                            AppLogger::trace(
                                "CoreNodeRouter",
                                &format!(
                                    "binding watch first event requestId={} property={} owner={} generation={} kind={:?}",
                                    requestId, propertyName, binding.nodeId, binding.generation, event.kind
                                ),
                            );
                        }
                        if event.kind == CoreEventKind::Completed {
                            AppLogger::e(
                                "CoreNodeRouter",
                                &format!(
                                    "binding watch completed requestId={} property={} owner={} generation={}",
                                    requestId, propertyName, binding.nodeId, binding.generation
                                ),
                            );
                            break;
                        }
                        if initialSnapshotForwarded && event.kind == CoreEventKind::Snapshot {
                            event.kind = CoreEventKind::Changed;
                        }
                        AppLogger::v_with_level(
                            "CoreNodeRouteTrace",
                            &format!(
                                "binding_flow.forwarded requestId={} property={} key={} segment={} owner={} generation={} kind={:?}",
                                requestId,
                                propertyName,
                                bindingKey,
                                segmentCount,
                                binding.nodeId,
                                binding.generation,
                                event.kind
                            ),
                            VERBOSE_LEVEL_6,
                        );
                        if event.kind == CoreEventKind::Snapshot {
                            AppLogger::trace(
                                "CoreNodeRouter",
                                &format!(
                                    "binding watch snapshot forwarded requestId={} property={} owner={} generation={}",
                                    requestId, propertyName, binding.nodeId, binding.generation
                                ),
                            );
                        }
                        if event.kind == CoreEventKind::Snapshot {
                            initialSnapshotForwarded = true;
                        }
                        if sender.send(event).is_err() {
                            AppLogger::v_with_level(
                                "CoreNodeRouteTrace",
                                &format!(
                                    "binding_flow.receiver_closed requestId={} property={} key={} segment={}",
                                    requestId,
                                    propertyName,
                                    bindingKey,
                                    segmentCount
                                ),
                                VERBOSE_LEVEL_5,
                            );
                            break 'outer;
                        }
                    }

                }
            }
            if self.bindingStillCurrent(&bindingKey, &binding)
                && self
                    .waitForBindingFlowRetryOrCancel(&mut cancelReceiver, &mut routeChanges, &mut peerChanges)
                    .await
            {
                break;
            }
        }
    }

    /// Waits for routing evidence before reopening a failed physical segment.
    #[allow(non_snake_case)]
    async fn waitForBindingFlowRetryOrCancel(
        &self,
        cancelReceiver: &mut oneshot::Receiver<()>,
        routeChanges: &mut tokio::sync::mpsc::Receiver<()>,
        peerChanges: &mut tokio::sync::broadcast::Receiver<()>,
    ) -> bool {
        tokio::select! {
            biased;
            _ = &mut *cancelReceiver => true,
            event = routeChanges.recv() => event.is_none(),
            event = peerChanges.recv() => matches!(event, Err(tokio::sync::broadcast::error::RecvError::Closed)),
        }
    }

    /// Reports whether a Binding record still selects the same physical watch segment.
    #[allow(non_snake_case)]
    fn bindingStillCurrent(&self, bindingKey: &str, previous: &CoreNodeBindingRecord) -> bool {
        self.effectiveBinding(bindingKey)
            .map(|current| {
                current.nodeId == previous.nodeId && current.generation == previous.generation
            })
            .unwrap_or(false)
    }
}

/// Supplies built-in tools with the same live reachability view used by the router.
struct CoreNodeToolRouteRuntime {
    peerServices: Arc<std::sync::OnceLock<NodeServices>>,
    localNodeId: String,
    spaceStore: CoreSpaceStore,
    networkControlStore: NetworkControlStore,
}

impl CoreNodeToolRuntime for CoreNodeToolRouteRuntime {
    /// Returns every device-space member with current route reachability.
    #[allow(non_snake_case)]
    fn coreNodeRouteState(&self) -> Result<RuntimeCoreNodeRouteState, String> {
        let space = self.spaceStore.initialize()?;
        let profiles = self.spaceStore.deviceProfiles()?;
        let peers = self.peerServices.get()
            .ok_or_else(|| "Node services are not installed".to_string())?
            .peers().activePeerNodeIds().map_err(|error| error.to_string())?;
        let policy = RoutingPolicy::load(&self.networkControlStore)?;
        let mut nodes = Vec::with_capacity(space.members.len());
        for nodeId in space.members {
            let profile = profiles.get(&nodeId).ok_or_else(|| {
                format!("Device profile is missing in the current device space: {nodeId}")
            })?;
            let plan = policy.routePlan(&self.localNodeId, &self.spaceStore, &nodeId, &peers)?;
            // Any resolved plan proves reachability, including the single-hop
            // plan of a directly paired peer; relay metadata stays multi-hop only.
            let reachable = nodeId == self.localNodeId || plan.is_some();
            let (relayHops, relayPath) = match plan {
                Some(plan) if plan.hops() > 1 => {
                    (Some(plan.hops()), Some(plan.path.clone()))
                }
                _ => (None, None),
            };
            nodes.push(RuntimeCoreNodeStatus {
                displayName: profile.displayName.clone(),
                userName: profile.userName.clone(),
                platform: profile.platform.clone(),
                model: profile.model.clone(),
                reachable,
                canExecute: profile.coreVersion.is_some()
                    && self.networkControlStore.nodeHasCapability(&nodeId, "runtime.execute", None)?,
                relayHops,
                relayPath,
                nodeId,
            });
        }
        Ok(RuntimeCoreNodeRouteState {
            currentNodeId: self.localNodeId.clone(),
            nodes,
        })
    }
}

/// Reports device reachability through one fixed active Peer Link snapshot.
#[allow(non_snake_case)]
fn coreNodeIsReachableThroughPeers(
    localNodeId: &str,
    spaceStore: &CoreSpaceStore,
    networkControlStore: &NetworkControlStore,
    targetNodeId: &str,
    peers: &BTreeSet<String>,
) -> Result<bool, String> {
    if targetNodeId == localNodeId {
        return Ok(true);
    }
    Ok(coreNodeRoutePlanThroughPeers(
        localNodeId,
        spaceStore,
        networkControlStore,
        targetNodeId,
        peers,
    )?
    .is_some())
}

/// Resolves the multi-hop route plan reachable through one fixed active Peer Link snapshot.
#[allow(non_snake_case)]
fn coreNodeRoutePlanThroughPeers(
    localNodeId: &str,
    spaceStore: &CoreSpaceStore,
    networkControlStore: &NetworkControlStore,
    targetNodeId: &str,
    peers: &BTreeSet<String>,
) -> Result<Option<CoreSpaceRoutePlan>, String> {
    RoutingPolicy::load(networkControlStore)?.routePlan(localNodeId, spaceStore, targetNodeId, peers)
}

/// Resolves the route that produced one embedded stream descriptor.
#[allow(non_snake_case)]
fn embeddedStreamSourceRoute(
    request: &CoreWatchRequest,
) -> Result<crate::GeneratedSpaceRoute, CoreLinkError> {
    let arguments = embeddedStreamArguments(request)?;
    let sourceMethod =
        embeddedStreamStringArgument(arguments, CORE_ROUTE_STREAM_SOURCE_METHOD_ARGUMENT)?;
    let sourceMode =
        embeddedStreamStringArgument(arguments, CORE_ROUTE_STREAM_SOURCE_MODE_ARGUMENT)?;
    let sourceArgs = embeddedStreamSourceArgs(request)?;
    match sourceMode.as_str() {
        "call" => crate::generated_space_call_route(&CoreCallRequest {
            requestId: request.requestId.clone(),
            target: CORE_INTERNAL_TARGET.to_string(),
            methodName: sourceMethod,
            args: sourceArgs.clone(),
        }),
        "watch" => crate::generated_space_watch_route(&CoreWatchRequest {
            requestId: request.requestId.clone(),
            target: CORE_INTERNAL_TARGET.to_string(),
            propertyName: sourceMethod,
            args: sourceArgs.clone(),
        }),
        _ => {
            return Err(CoreLinkError::new(
                "INVALID_ARGS",
                "embedded stream source mode is not supported",
            ))
        }
    }
    .ok_or_else(|| {
        CoreLinkError::new(
            "SPACE_ROUTE_NOT_FOUND",
            "Embedded stream source route is not registered",
        )
    })
}

/// Reads the route arguments that produced one embedded stream descriptor.
#[allow(non_snake_case)]
fn embeddedStreamSourceArgs(request: &CoreWatchRequest) -> Result<&CoreValue, CoreLinkError> {
    embeddedStreamArguments(request)?
        .get(CORE_ROUTE_STREAM_SOURCE_ARGS_ARGUMENT)
        .ok_or_else(|| {
            CoreLinkError::new(
                "CORE_BINDING_KEY_REQUIRED",
                "Embedded stream source arguments are missing",
            )
        })
}

/// Reads the argument map carried by one embedded stream open request.
#[allow(non_snake_case)]
fn embeddedStreamArguments(
    request: &CoreWatchRequest,
) -> Result<&BTreeMap<String, CoreValue>, CoreLinkError> {
    let CoreValue::Map(arguments) = &request.args else {
        return Err(CoreLinkError::new(
            "INVALID_ARGS",
            "Embedded stream route arguments must be a map",
        ));
    };
    Ok(arguments)
}

/// Reads one string argument from an embedded stream open request.
#[allow(non_snake_case)]
fn embeddedStreamStringArgument(
    arguments: &BTreeMap<String, CoreValue>,
    name: &str,
) -> Result<String, CoreLinkError> {
    match arguments.get(name) {
        Some(CoreValue::String(value)) => Ok(value.clone()),
        Some(_) => Err(CoreLinkError::new(
            "INVALID_ARGS",
            format!("{name} must be a string"),
        )),
        None => Err(CoreLinkError::new(
            "CORE_BINDING_KEY_REQUIRED",
            format!("{name} is missing"),
        )),
    }
}

/// Computes a route TTL that permits one traversal of every Space member.
#[allow(non_snake_case)]
fn routeTtl(space: &CoreSpace) -> Result<u32, CoreLinkError> {
    u32::try_from(space.members.len())
        .map_err(|_| CoreLinkError::new("SPACE_TOO_LARGE", "Space member count exceeds u32"))
}

#[async_trait(?Send)]
impl CoreLinkClient for CoreNodeRouter {
    /// Executes a one-shot request through the route selected by runtime state.
    async fn call(&mut self, request: CoreCallRequest) -> CoreCallResponse {
        CoreLinkSharedClient::call(self, request).await
    }

    /// Reads a watch snapshot through the route selected by runtime state.
    #[allow(non_snake_case)]
    async fn watchSnapshot(
        &mut self,
        request: CoreWatchRequest,
    ) -> Result<CoreEvent, CoreLinkError> {
        CoreLinkSharedClient::watchSnapshot(self, request).await
    }

    /// Opens a watch stream through the route selected by runtime state.
    async fn watch(&mut self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        CoreLinkSharedClient::watch(self, request).await
    }

    /// Opens an input stream through the shared Router implementation.
    #[allow(non_snake_case)]
    async fn openPush(
        &mut self,
        request: CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        CoreLinkSharedClient::openPush(self, request).await
    }
}

// 接收入口只接受 runtime 已鉴权的相邻节点；传输层不能直接把自报身份传进来。
impl CoreNodeRouter {
    /// Space 加入前只要求与对端存在当前配对，不要求配对方向；加入资格
    /// 不取决于配对由谁发起，成员资格仍由对端审批决定。
    fn requireDirectPeer(&self, peerNodeId: &str, direction: PairingDirection) -> Result<(), CoreLinkError> {
        if peerNodeId == self.localNodeId || !self.nodeServices()
            .map_err(CoreLinkError::internal)?.peers().hasPairing(peerNodeId, direction)?
        {
            return Err(CoreLinkError::new("PEER_NOT_AUTHORIZED", "A current direct pairing is required"));
        }
        if self.networkControlStore.nodeIsDisconnected(peerNodeId).map_err(CoreLinkError::internal)? {
            return Err(CoreLinkError::new("CORE_NODE_REVOKED", "Peer is revoked from this Space"));
        }
        Ok(())
    }

    /// Keeps pre-admission methods pairing-only while allowing admitted automatic projection exchange.
    fn requireSpaceProtocolPeer(&self, peer: &str, method: &str) -> Result<(), CoreLinkError> {
        if crate::NodeSpaceService::isSpaceProjectionMethod(method) {
            let peers = self.nodeServices().map_err(CoreLinkError::internal)?.peers();
            if peers.hasAuthenticatedSpacePeer(peer)? && self.spaceChannelScope(peer)?.is_some() { return Ok(()); }
        }
        self.requireDirectPeer(peer, PairingDirection::Either)
    }

    /// The transport authenticates the previous hop. A relayed origin or
    /// command field cannot stand in for a human on an administrator device.
    fn authorize_moss_task(
        &self, previous: &str, origin: &str, args: &mut CoreValue,
    ) -> Result<(), CoreLinkError> {
        use operit_store::NetworkControlStore::NETWORK_DEVICES_VIEW_CAPABILITY;
        let invalid = || CoreLinkError::new("INVALID_ARGS", "Invalid Moss task command");
        let CoreValue::Map(mut fields) = args.clone().materialize().map_err(|_| invalid())? else {
            return Err(invalid());
        };
        let mut command: serde_json::Value = operit_link::fromCoreValue(
            fields.remove("command").ok_or_else(invalid)?
        ).map_err(|_| invalid())?;
        let kind = command["kind"].as_str().ok_or_else(invalid)?;
        let policy = matches!(kind, "execution_policy" | "execution_policy_summary");
        let privileged = matches!(kind, "set_execution_policy" | "external_agents" | "review" | "decide" | "check_external")
            || command.pointer("/route/externalAgent").is_some_and(|value| !value.is_null());
        // Mutation responses include the selected worker's task list.
        let scoped = matches!(kind, "list" | "cancel" | "remove" | "reply" | "full_answer" | "ask_view"
            | "create" | "set_enabled" | "run_now" | "pause" | "resume" | "revise" | "append");
        if kind == "ask" || command.pointer("/route/toolNode").is_some() {
            return Err(CoreLinkError::new("ROUTE_PERMISSION_DENIED", "仅发起端可以绑定工具设备或发起 ASK。"));
        }
        if matches!(kind, "overview" | "usage_diagnostics") {
            return Err(CoreLinkError::new("ROUTE_PERMISSION_DENIED", "请从本机查看 MOSS 任务总览和诊断。"));
        }
        if !policy && !privileged && !scoped { return Ok(()); }

        let (admin, view) = if previous == origin {
            self.networkControlStore.withCurrentSpaceIdState(|_, access| {
                let can = |capability| access.nodeHasCapability(previous, capability, Some(&self.localNodeId));
                Ok::<_, String>((can("*")?, can(NETWORK_DEVICES_VIEW_CAPABILITY)?))
            }).map_err(CoreLinkError::internal)?.map_err(CoreLinkError::internal)?
        } else { (false, false) };
        if admin { return Ok(()); }
        if privileged || (policy && !view) {
            return Err(CoreLinkError::new("ROUTE_PERMISSION_DENIED",
                "请在执行设备或直连的管理员设备上操作。"));
        }
        if policy {
            // Do not pass caller-supplied fields to the read-only projection.
            command = serde_json::json!({"kind":"execution_policy_summary"});
        } else {
            // Only the worker knows the type behind an existing ID. Restrict
            // it inside the same lock that mutates the selected occurrence.
            command["_restrictExternal"] = serde_json::Value::Bool(true);
        }
        fields.insert("command".into(), operit_link::toCoreValue(command).map_err(|_| invalid())?);
        *args = CoreValue::Map(fields);
        Ok(())
    }

    /// Executes or forwards one routed call. previousNodeId must come from runtime authentication,
    /// never from peer endpoint metadata or a request argument.
    #[allow(non_snake_case)]
    pub async fn routedCall(
        &mut self,
        previousNodeId: String,
        mut request: RoutedCoreRequest<CoreCallRequest>,
    ) -> CoreCallResponse {
        let context = format!("Space request {}::{} [{}]", request.payload.target, request.payload.methodName, request.payload.requestId.0);
        let correlation = request.payload.requestId.clone();
        crate::fault_isolation::call(&context, correlation, async {
        let requestId = request.payload.requestId.clone();
        if let Err(error) = requireNonStreamRoute(&request.payload.target, request.routeKind) {
            return CoreCallResponse::err(requestId, error);
        }
        if request.payload.target == NODE_SPACE_TARGET {
            let result = (|| {
                if request.targetNodeId != self.localNodeId
                    || request.originNodeId != previousNodeId
                    || request.ttl != 0
                    || request.routeKind != RoutedCoreRequestKind::Target
                {
                    return Err(CoreLinkError::new("PEER_DIRECT_CALL_REQUIRED", "Node Space calls cannot be relayed"));
                }
                self.requireSpaceProtocolPeer(&previousNodeId, &request.payload.methodName)?;
                RuntimeRemoteLinkService::newWithRouter((*self.localCore).clone(), self.clone())
                    .acceptPeerSpaceCall(&previousNodeId, request.payload)
                    .map_err(crate::NodeSpaceService::spaceCallError)
            })();
            return CoreCallResponse { requestId, result };
        }
        if request.payload.target == NODE_SYNC_TARGET {
            match self.validatePeerSyncRoute(&previousNodeId, &request)
                .and_then(|atTarget| {
                    let method = PeerSyncMethod::fromRequest(&request.payload)?;
                    if method.requiresStorageProvider() {
                        self.requirePeerStorageProviders(&request.originNodeId, &request.targetNodeId)?;
                    }
                    Ok((atTarget, method))
                })
            {
                Err(error) => return CoreCallResponse::err(requestId, error),
                Ok((true, PeerSyncMethod::SyncProgress)) => {
                    let service = crate::SpacePersistenceSyncService::SpacePersistenceSyncService::new(
                        self.localCore.clone(), self.clone(), self.spaceStore.clone());
                    let progress = service.peerProgress(&request.originNodeId);
                    return CoreCallResponse { requestId, result: operit_link::toCoreValue(progress).map_err(|e|CoreLinkError::internal(e.to_string())) };
                }
                Ok((true, PeerSyncMethod::ObservedSyncProgress)) => {
                    let service = crate::SpacePersistenceSyncService::SpacePersistenceSyncService::new(
                        self.localCore.clone(), self.clone(), self.spaceStore.clone());
                    let result = service.observedProgress(&request.originNodeId)
                        .map_err(CoreLinkError::internal)
                        .and_then(|progress| operit_link::toCoreValue(progress)
                            .map_err(|error| CoreLinkError::internal(error.to_string())));
                    return CoreCallResponse { requestId, result };
                }
                Ok((true, PeerSyncMethod::SyncRequest)) => {
                    let result = async {
                        let args: crate::PeerSync::SyncRequest = operit_link::fromCoreValue(request.payload.args).map_err(|e|CoreLinkError::internal(e.to_string()))?;
                        let service = crate::SpacePersistenceSyncService::SpacePersistenceSyncService::new(
                            self.localCore.clone(), self.clone(), self.spaceStore.clone());
                        let status = service.synchronizeRequestedPeer(request.originNodeId, args.limit, args.force).await?;
                        operit_link::toCoreValue(status).map_err(|e|CoreLinkError::internal(e.to_string()))
                    }.await;
                    return CoreCallResponse { requestId, result };
                }
                Ok((true, PeerSyncMethod::SyncSendBlobs)) => {
                    let result = async {
                        let args: crate::PeerSync::SendBlobs = operit_link::fromCoreValue(request.payload.args)
                            .map_err(|e| CoreLinkError::internal(e.to_string()))?;
                        let service = crate::SpacePersistenceSyncService::SpacePersistenceSyncService::new(
                            self.localCore.clone(), self.clone(), self.spaceStore.clone());
                        service.sendBlobsTo(&request.originNodeId, &args.references).await
                            .map_err(CoreLinkError::internal)?;
                        Ok(CoreValue::Null)
                    }.await;
                    return CoreCallResponse { requestId, result };
                }
                Ok((true, method @ (PeerSyncMethod::SyncClock | PeerSyncMethod::SyncOperationsSince))) => {
                    let result = Box::pin(self.receiveReceipt(method, request)).await;
                    return CoreCallResponse { requestId, result };
                }
                Ok((true, method)) => return self.dispatchPeerSyncCall(method, request.payload).await,
                Ok((false, _)) => return self.forwardCall(Some(&previousNodeId), request).await,
            }
        }
        match self.validateIncomingRoute(&previousNodeId, &request) {
            Ok(true) => {
                let window = Self::codexWindowKey(&request.payload.methodName, &request.payload.args)
                    .and_then(|key| match key {
                        Some(key) => Self::requireCodexWindowPeer(&previousNodeId, &request.originNodeId, &key),
                        None => Ok(()),
                    });
                if let Err(error) = window {
                    return CoreCallResponse::err(requestId, error);
                }
                if let Err(error) = Self::require_peer_application_call(&request.payload) {
                    return CoreCallResponse::err(requestId, error);
                }
                if matches!(request.payload.methodName.as_str(), "manageMossNodeSettings" | "submitMossMessage" | "consumeMossAttachments") {
                    return CoreCallResponse::err(requestId, CoreLinkError::new(
                        "ROUTE_PERMISSION_DENIED", "This Moss operation belongs to the local client",
                    ));
                }
                if request.payload.methodName == "manageMossSchedules" {
                    if let Err(error) = self.authorize_moss_task(
                        &previousNodeId, &request.originNodeId, &mut request.payload.args,
                    ) {
                        return CoreCallResponse::err(requestId, error);
                    }
                }
                if request.payload.target == watch_distribution::ADMISSION_TARGET {
                    let result = self.authorizeWatchJoin(request);
                    return CoreCallResponse { requestId, result };
                }
                if request.payload.target == crate::PeerRouter::SPACE_CONNECTION_TARGET {
                    let result = async {
                        if request.routeKind != RoutedCoreRequestKind::Target
                            || request.payload.methodName != "offer" || request.payload.args != CoreValue::Null {
                            return Err(CoreLinkError::new("SPACE_CONNECTION_INVALID_REQUEST", "Connection negotiation requires an explicit member target and an empty offer request"));
                        }
                        let peers = self.nodeServices().map_err(CoreLinkError::internal)?.peers();
                        let offer = peers.issueSpaceConnection(&request.originNodeId).await?;
                        operit_link::toCoreValue(offer).map_err(|e| CoreLinkError::internal(e.to_string()))
                    }.await;
                    return CoreCallResponse { requestId, result };
                }
                if request.payload.target == DEVICE_TOOL_TARGET {
                    return CoreCallResponse::err(requestId, CoreLinkError::new("DEVICE_TOOL_MODE_INVALID", "Device tools require a cancellable watch"));
                }
                if request.payload.target == crate::NodeSpaceService::NODE_SPACE_CONTROL_TARGET {
                    if request.routeKind != RoutedCoreRequestKind::Target {
                        return CoreCallResponse::err(requestId, CoreLinkError::new("CONTROL_ROUTE_INVALID", "Control exchange requires an explicit same-Space target"));
                    }
                    let service = RuntimeRemoteLinkService::newWithRouter((*self.localCore).clone(), self.clone());
                    let result = crate::NodeSpaceService::acceptSpaceControlCall(&service, &request.originNodeId, request.payload)
                        .map_err(crate::NodeSpaceService::spaceCallError);
                    return CoreCallResponse { requestId, result };
                }
                if request.payload.target == NODE_SPACE_APPROVAL_TARGET {
                    if request.routeKind != RoutedCoreRequestKind::Target {
                        return CoreCallResponse::err(requestId, CoreLinkError::new("APPROVAL_ROUTE_INVALID", "Approval requires explicit same-Space routing"));
                    }
                    let result = RuntimeRemoteLinkService::newWithRouter((*self.localCore).clone(), self.clone())
                        .acceptSpaceApprovalCall(&request.originNodeId, request.payload).await.map_err(CoreLinkError::internal);
                    return CoreCallResponse { requestId, result };
                }
                if request.routeKind == RoutedCoreRequestKind::SpaceBinding {
                    return self
                    .callSpaceWithOrigin(request.payload, request.originNodeId)
                    .await;
                }
                if request.routeKind == RoutedCoreRequestKind::SpaceRoute {
                    if let Err(error) =
                        self.requireCallPermission(&request.payload, &request.originNodeId, &self.localNodeId)
                    {
                        return CoreCallResponse::err(requestId, error);
                    }
                    self.localCore.callSpace(request.payload).await
                } else {
                    self.executeLocalCall(request.payload).await
                }
            }
            Ok(false) => self.forwardCall(Some(&previousNodeId), request).await,
            Err(error) => CoreCallResponse::err(requestId, error),
        }

        }).await
    }

    /// Executes or forwards one routed watch snapshot.
    #[allow(non_snake_case)]
    pub async fn routedWatchSnapshot(
        &mut self,
        previousNodeId: String,
        request: RoutedCoreRequest<CoreWatchRequest>,
    ) -> Result<CoreEvent, CoreLinkError> {
        let context = format!("Space request {}::{} [{}]", request.payload.target, request.payload.propertyName, request.payload.requestId.0);
        crate::fault_isolation::link(&context, async {
        // 节点控制 Service 是本机 Proxy 表面；远端只能进入业务路由。
        requireNonStreamRoute(&request.payload.target, request.routeKind)?;

        if self.validateIncomingRoute(&previousNodeId, &request)? {
            if request.routeKind == RoutedCoreRequestKind::SpaceBinding {
                return self
                    .watchSpaceSnapshotWithOrigin(request.payload, request.originNodeId)
                    .await;
            }
            return if request.routeKind == RoutedCoreRequestKind::SpaceRoute {
                self.requireWatchPermission(&request.payload, &request.originNodeId, &self.localNodeId)?;
                self.localCore.watchSpaceSnapshot(request.payload).await
            } else {
                operit_link::withCoreForceLocal(self.localCore.watchSnapshot(request.payload)).await
            };
        }
        self.forwardWatchSnapshot(Some(&previousNodeId), request).await

        }).await
    }

    /// Executes or forwards one routed watch.
    #[allow(non_snake_case)]
    pub async fn routedWatch(
        &mut self,
        previousNodeId: String,
        request: RoutedCoreRequest<CoreWatchRequest>,
    ) -> Result<CoreEventStream, CoreLinkError> {
        let context = format!("Space request {}::{} [{}]", request.payload.target, request.payload.propertyName, request.payload.requestId.0);
        crate::fault_isolation::link(&context, async {
        // 节点控制 Service 是本机 Proxy 表面；远端只能进入业务路由。
        requireRoutableTarget(&request.payload.target)?;

        let atTarget = self.validateIncomingRoute(&previousNodeId, &request)?;
        operit_util::AppLogger::AppLogger::trace(
            "CoreNodeRouteTrace",
            &format!(
                "route_watch_incoming requestId={} property={} object={} previous={} local={} target={} ttl={} routeKind={:?} atTarget={}",
                request.payload.requestId.0,
                request.payload.propertyName,
                request.payload.target,
                previousNodeId,
                self.localNodeId,
                request.targetNodeId,
                request.ttl,
                request.routeKind,
                atTarget
            ),
        );
        if atTarget {
            if request.payload.target == DEVICE_TOOL_TARGET {
                operit_tools::tools::DeviceTools::require_peer_device_tool(&request.payload)?;
                operit_tools::tools::DeviceTools::require_settings_peer(
                    &request.payload, &previousNodeId, &request.originNodeId,
                )?;
                return self.openDeviceToolWatch(request.payload, request.originNodeId, request.routeKind);
            }
            if request.routeKind == RoutedCoreRequestKind::SpaceBinding {
                return self
                    .watchSpaceWithOrigin(request.payload, request.originNodeId)
                    .await;
            }
            return if matches!(request.routeKind, RoutedCoreRequestKind::SpaceRoute | RoutedCoreRequestKind::BindingWatch { .. }) {
                self.requireWatchPermission(&request.payload, &request.originNodeId, &self.localNodeId)?;
                self.localCore.watchSpace(request.payload).await
            } else if request.payload.target == CORE_STREAM_TARGET {
                self.localCore.watchSpace(request.payload).await
            } else {
                operit_link::withCoreForceLocal(self.localCore.watch(request.payload)).await
            };
        }
        self.forwardWatch(Some(&previousNodeId), request).await

        }).await
    }

    /// Executes or forwards one routed push open.
    #[allow(non_snake_case)]
    pub async fn routedOpenPush(
        &mut self,
        previousNodeId: String,
        request: RoutedCoreRequest<CorePushRequest>,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        let context = format!("Space request {}::{} [{}]", request.payload.target, request.payload.methodName, request.payload.requestId.0);
        crate::fault_isolation::link(&context, async {
        // 节点控制 Service 是本机 Proxy 表面；远端只能进入业务路由。
        requireNonStreamRoute(&request.payload.target, request.routeKind)?;

        if request.payload.target == NODE_SYNC_TARGET {
            let atTarget = self.validatePeerSyncRoute(&previousNodeId, &request)?;
            crate::PeerSync::PeerSyncPushMethod::fromRequest(&request.payload)?;
            self.requirePeerStorageProviders(&request.originNodeId, &request.targetNodeId)?;
            if atTarget {
                let inner = self.dispatchPeerSyncPush(request.payload)?;
                return Ok(self.guardPeerSyncPush(request.originNodeId, request.targetNodeId, request.spaceId, inner));
            }
            return self.forwardPush(Some(&previousNodeId), request).await;
        }
        if self.validateIncomingRoute(&previousNodeId, &request)? {
            if let Some(key) = Self::codexWindowKey(&request.payload.methodName, &request.payload.args)? {
                Self::requireCodexWindowPeer(&previousNodeId, &request.originNodeId, &key)?;
            }
            if request.routeKind == RoutedCoreRequestKind::SpaceBinding {
                return self
                    .openSpacePushWithOrigin(request.payload, request.originNodeId)
                    .await;
            }
            return if request.routeKind == RoutedCoreRequestKind::SpaceRoute {
                self.requirePushPermission(&request.payload, &request.originNodeId, &self.localNodeId)?;
                self.localCore.openSpacePush(request.payload).await
            } else {
                self.localCore.openPush(request.payload)
            };
        }
        self.forwardPush(Some(&previousNodeId), request).await

        }).await
    }
}

#[async_trait(?Send)]
impl CoreLinkSharedClient for CoreNodeRouter {
    /// Executes a one-shot request on the CoreNode selected by generated metadata.
    async fn call(&self, request: CoreCallRequest) -> CoreCallResponse {
        let context = format!("Space request {}::{} [{}]", request.target, request.methodName, request.requestId.0);
        let correlation = request.requestId.clone();
        crate::fault_isolation::call(&context, correlation, async {
        let requestId = request.requestId.clone();
        let generatedRoute = match crate::generated_core_call_route(&request) {
            Ok(route) => route,
            Err(error) => return CoreCallResponse::err(requestId, error),
        };
        if matches!(&generatedRoute, GeneratedCoreRoute::Node { .. }) {
            let route = crate::generated_space_route_for_method(&request.methodName)
                .expect("generated node route has Space metadata");
            let mut request = request;
            request.target = route.routeId.to_string();
            return self.callSpaceWithOrigin(request, self.localNodeId.clone()).await;
        }
        let route = generatedRoute;
        if let GeneratedCoreRoute::Binding { key, .. } = &route {
            operit_util::AppLogger::AppLogger::trace(
                "CoreNodeRouteTrace",
                &format!(
                    "binding_call_resolve requestId={} path={} method={} key={} local={}",
                    request.requestId.0,
                    request.target.to_string(),
                    request.methodName,
                    key,
                    self.localNodeId
                ),
            );
        }
        let targetNodeId = match self.routeNodeId(route.clone()).await {
            Ok(targetNodeId) => targetNodeId,
            Err(error) => return CoreCallResponse::err(requestId, error),
        };
        if targetNodeId != self.localNodeId {
            if let Err(error) = self.requireCallPermission(&request, &self.localNodeId, &targetNodeId) {
                return CoreCallResponse::err(requestId, error);
            }
        }
        if let GeneratedCoreRoute::Binding { key, .. } = &route {
            operit_util::AppLogger::AppLogger::trace(
                "CoreNodeRouter",
                &format!(
                    "binding call route requestId={} path={} method={} key={} source={} target={}",
                    request.requestId.0,
                    request.target.to_string(),
                    request.methodName,
                    key,
                    self.localNodeId,
                    targetNodeId
                ),
            );
        }
        if targetNodeId == self.localNodeId {
            return self.executeLocalCall(request).await;
        }
        let methodName = request.methodName.clone();
        let requestId = request.requestId.0.clone();
        let response = self.callNode(targetNodeId.clone(), request).await;
        operit_util::AppLogger::AppLogger::trace(
            "CoreNodeRouter",
            &format!(
                "remote call returned requestId={} method={} target={} success={}",
                requestId,
                methodName,
                targetNodeId,
                response.result.is_ok()
            ),
        );
        response

        }).await
    }

    /// Reads a watch snapshot on the CoreNode selected by generated metadata.
    #[allow(non_snake_case)]
    async fn watchSnapshot(&self, request: CoreWatchRequest) -> Result<CoreEvent, CoreLinkError> {
        let context = format!("Space request {}::{} [{}]", request.target, request.propertyName, request.requestId.0);
        crate::fault_isolation::link(&context, async {
        let route = crate::generated_core_watch_route(&request)?;
        if matches!(route, GeneratedCoreRoute::Node { .. }) {
            let metadata = crate::generated_space_route_for_method(&request.propertyName)
                .expect("annotated node watch has route metadata");
            let mut request = request;
            request.target = metadata.routeId.to_string();
            return self.watchSpaceSnapshot(request).await;
        }
        if let GeneratedCoreRoute::Binding { key, .. } = &route {
            operit_util::AppLogger::AppLogger::trace(
                "CoreNodeRouteTrace",
                &format!(
                    "binding_snapshot_resolve requestId={} path={} property={} key={} local={}",
                    request.requestId.0,
                    request.target.to_string(),
                    request.propertyName,
                    key,
                    self.localNodeId
                ),
            );
        }
        let targetNodeId = self.routeNodeId(route).await?;
        if targetNodeId != self.localNodeId {
            self.requireWatchPermission(&request, &self.localNodeId, &targetNodeId)?;
        }
        if targetNodeId == self.localNodeId {
            return operit_link::withCoreForceLocal(self.localCore.watchSnapshot(request)).await;
        }
        self.watchNodeSnapshot(targetNodeId, request).await

        }).await
    }

    /// Opens a watch stream on the CoreNode selected by generated metadata.
    async fn watch(&self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        let context = format!("Space request {}::{} [{}]", request.target, request.propertyName, request.requestId.0);
        crate::fault_isolation::link(&context, async {
        if request.target == DEVICE_TOOL_TARGET {
            return self.openDeviceToolWatch(request, self.localNodeId.clone(), RoutedCoreRequestKind::Target);
        }
        if request.target == CORE_STREAM_TARGET {
            operit_util::AppLogger::AppLogger::trace(
                "CoreNodeRouteTrace",
                &format!(
                    "watch_embedded_open requestId={} property={} object={} local={}",
                    request.requestId.0,
                    request.propertyName,
                    request.target,
                    self.localNodeId
                ),
            );
            return self.watchSpaceEmbeddedStream(request).await;
        }
        let route = crate::generated_core_watch_route(&request)?;
        if matches!(route, GeneratedCoreRoute::Node { .. }) {
            let metadata = crate::generated_space_route_for_method(&request.propertyName)
                .expect("annotated node watch has route metadata");
            let mut request = request;
            request.target = metadata.routeId.to_string();
            return self.watchSpace(request).await;
        }
        if let GeneratedCoreRoute::Binding { key, .. } = &route {
            operit_util::AppLogger::AppLogger::trace(
                "CoreNodeRouteTrace",
                &format!(
                    "binding_watch_resolve requestId={} path={} property={} key={} local={}",
                    request.requestId.0,
                    request.target.to_string(),
                    request.propertyName,
                    key,
                    self.localNodeId
                ),
            );
        }
        if let GeneratedCoreRoute::Binding { key, .. } = &route {
            operit_util::AppLogger::AppLogger::trace(
                "CoreNodeRouter",
                &format!(
                    "binding watch open requestId={} path={} property={} key={} source={}",
                    request.requestId.0,
                    request.target.to_string(),
                    request.propertyName,
                    key,
                    self.localNodeId
                ),
            );
            let routeMetadata = crate::generated_space_watch_route(&request).ok_or_else(|| {
                CoreLinkError::new(
                    "SPACE_ROUTE_NOT_FOUND",
                    "Space watch route is not registered",
                )
            })?;
            let targetNodeId = self.bindingStore.bindingNodeId(key)?;
            self.requireRoutePermission(&routeMetadata, &self.localNodeId, &targetNodeId)?;
            return self.watchBindingFlow(
                key.clone(),
                request,
                self.localNodeId.clone(),
                None,
            );
        }
        let targetNodeId = self.routeNodeId(route).await?;
        operit_util::AppLogger::AppLogger::trace(
            "CoreNodeRouteTrace",
            &format!(
                "watch_target_resolve requestId={} property={} object={} local={} target={}",
                request.requestId.0,
                request.propertyName,
                request.target,
                self.localNodeId,
                targetNodeId
            ),
        );
        if targetNodeId == self.localNodeId {
            return operit_link::withCoreForceLocal(self.localCore.watch(request)).await;
        }
        self.watchNode(targetNodeId, request).await

        }).await
    }

    /// Opens one input stream on the CoreNode selected by generated routing metadata.
    async fn openPush(
        &self,
        request: operit_link::CorePushRequest,
    ) -> Result<Box<dyn operit_link::CoreLinkPushSession>, operit_link::CoreLinkError> {
        let context = format!("Space request {}::{} [{}]", request.target, request.methodName, request.requestId.0);
        crate::fault_isolation::link(&context, async {
        self.openPushSession(request).await

        }).await
    }
}

impl CoreRouteRuntime for CoreNodeRouter {
    /// Opens plugin input streams through the existing Binding-selected Link Push path.
    fn openPush(&self, request: CorePushRequest) -> Pin<Box<dyn Future<Output = Result<Box<dyn CoreLinkPushSession>, CoreLinkError>>>> {
        let router = self.clone();
        Box::pin(async move { router.openSpacePush(request).await })
    }
    /// Resolves one annotation binding before the wrapper enters a remote route.
    fn shouldRoute(&self, methodName: &str, args: &CoreValue) -> Result<bool, CoreLinkError> {
        if operit_link::coreForceLocal() {
            return Ok(false);
        }
        let request = CoreCallRequest::new(
            operit_link::nextCoreRouteRequestId(methodName),
            operit_link::CORE_INTERNAL_TARGET,
            methodName,
            args.clone(),
        );
        let route = match crate::generated_core_call_route(&request) {
            Err(error) if error.code == "CORE_BINDING_KEY_REQUIRED" => return Ok(false),
            result => result?,
        };
        match route {
            GeneratedCoreRoute::Local => Ok(false),
            GeneratedCoreRoute::Node { .. } => Ok(true),
            GeneratedCoreRoute::Binding { key, .. } => {
                let targetNodeId = match self.bindingStore.bindingNodeId(&key) {
                    Ok(targetNodeId) => targetNodeId,
                    Err(error) if error.code == "CORE_BINDING_NOT_FOUND" => return Ok(false),
                    Err(error) => return Err(error),
                };
                Ok(targetNodeId != self.localNodeId
                    && self.nodeIsReachable(&targetNodeId).map_err(CoreLinkError::internal)?)
            }
        }
    }

    /// Resolves one annotation watch binding before the wrapper opens a managed route stream.
    #[allow(non_snake_case)]
    fn shouldRouteWatch(&self, methodName: &str, args: &CoreValue) -> Result<bool, CoreLinkError> {
        if operit_link::coreForceLocal() {
            return Ok(false);
        }
        let request = CoreCallRequest::new(
            operit_link::nextCoreRouteRequestId(methodName),
            operit_link::CORE_INTERNAL_TARGET,
            methodName,
            args.clone(),
        );
        let route = match crate::generated_core_call_route(&request) {
            Err(error) if error.code == "CORE_BINDING_KEY_REQUIRED" => return Ok(false),
            result => result?,
        };
        match route {
            GeneratedCoreRoute::Local => Ok(false),
            GeneratedCoreRoute::Node { .. } => Ok(true),
            GeneratedCoreRoute::Binding { key, .. } => {
                let targetNodeId = match self.bindingStore.bindingNodeId(&key) {
                    Ok(targetNodeId) => targetNodeId,
                    Err(error) if error.code == "CORE_BINDING_NOT_FOUND" => return Ok(false),
                    Err(error) => return Err(error),
                };
                Ok(targetNodeId != self.localNodeId
                    && self.nodeIsReachable(&targetNodeId).map_err(CoreLinkError::internal)?)
            }
        }
    }

    /// Resolves whether an annotation watch can start from the current local Core source.
    #[allow(non_snake_case)]
    fn shouldUseLocalWatchSource(
        &self,
        methodName: &str,
        args: &CoreValue,
    ) -> Result<bool, CoreLinkError> {
        if operit_link::coreForceLocal() {
            return Ok(false);
        }
        let request = CoreCallRequest::new(
            operit_link::nextCoreRouteRequestId(methodName),
            operit_link::CORE_INTERNAL_TARGET,
            methodName,
            args.clone(),
        );
        let route = match crate::generated_core_call_route(&request) {
            Err(error) if error.code == "CORE_BINDING_KEY_REQUIRED" => return Ok(false),
            result => result?,
        };
        match route {
            GeneratedCoreRoute::Local => Ok(false),
            GeneratedCoreRoute::Node { .. } => Ok(false),
            GeneratedCoreRoute::Binding { key, .. } => {
                let targetNodeId = match self.bindingStore.bindingNodeId(&key) {
                    Ok(targetNodeId) => targetNodeId,
                    Err(error) if error.code == "CORE_BINDING_NOT_FOUND" => return Ok(false),
                    Err(error) => return Err(error),
                };
                Ok(targetNodeId == self.localNodeId
                    || !self.nodeIsReachable(&targetNodeId).map_err(CoreLinkError::internal)?)
            }
        }
    }

    /// Routes one annotation wrapper call through Binding-selected Space routing.
    fn call(&self, request: CoreCallRequest) -> Pin<Box<dyn Future<Output = CoreCallResponse>>> {
        let router = self.clone();
        Box::pin(async move { router.callSpace(request).await })
    }

    /// Routes one annotation StateFlow watch through Binding-selected Space routing.
    fn watch(
        &self,
        request: CoreWatchRequest,
    ) -> Pin<Box<dyn Future<Output = Result<CoreEventStream, CoreLinkError>>>> {
        let router = self.clone();
        Box::pin(
            async move { <CoreNodeRouter as CoreLinkSharedClient>::watch(&router, request).await },
        )
    }

    /// Routes one annotation StateFlow watch while preserving the wrapper-opened local source.
    #[allow(non_snake_case)]
    fn watchWithLocalSource(
        &self,
        request: CoreWatchRequest,
        localStream: CoreEventStream,
    ) -> Pin<Box<dyn Future<Output = Result<CoreEventStream, CoreLinkError>>>> {
        let router = self.clone();
        Box::pin(async move {
            if request.target == CORE_STREAM_TARGET {
                let route = embeddedStreamSourceRoute(&request)?;
                let source = embeddedStreamSourceArgs(&request)?;
                let bindingKey = route.bindingKey(source)?;
                if matches!(crate::resolveRouteArgument(source, route.bindingArgument, route.nodeAddressed)?, GeneratedCoreRoute::Local) {
                    router.requireRoutePermission(&route, &router.localNodeId, &router.localNodeId)?;
                    return Ok(localStream);
                }
                let binding = router.bindingStore.binding(&bindingKey)?;
                if binding.nodeId == router.localNodeId {
                    router.requireRoutePermission(&route, &router.localNodeId, &binding.nodeId)?;
                    return Ok(localStream);
                }
                return router.watchBindingNode(&binding, request, router.localNodeId.clone()).await;
            }
            let route = crate::generated_core_watch_route(&request)?;
            match route {
                GeneratedCoreRoute::Binding { key, .. } => {
                    let routeMetadata = crate::generated_space_watch_route(&request).ok_or_else(|| {
                        CoreLinkError::new(
                            "SPACE_ROUTE_NOT_FOUND",
                            "Space watch route is not registered",
                        )
                    })?;
                    let targetNodeId = router.bindingStore.bindingNodeId(&key)?;
                    router.requireRoutePermission(&routeMetadata, &router.localNodeId, &targetNodeId)?;
                    router.watchBindingFlow(
                        key,
                        request,
                        router.localNodeId.clone(),
                        Some(localStream),
                    )
                }
                GeneratedCoreRoute::Node { nodeId } => router.watchNodeSpaceWithOrigin(nodeId, request, router.localNodeId.clone()).await,
                GeneratedCoreRoute::Local => Ok(localStream),
            }
        })
    }
}

#[async_trait(?Send)]
impl crate::PeerRouter::PeerRouter for CoreNodeRouter {
    /// Protects graph connectivity while an idle automatic edge is replaced.
    fn canRetireSpaceConnection(&self, node: &str) -> Result<bool, CoreLinkError> {
        let mut active = self.nodeServices().map_err(CoreLinkError::internal)?.peers().activePeerNodeIds()?;
        active.remove(node);
        let policy = RoutingPolicy::load(&self.networkControlStore).map_err(CoreLinkError::internal)?;
        Ok(policy.routePlan(&self.localNodeId, &self.spaceStore, node, &active)
            .map_err(CoreLinkError::internal)?.is_some())
    }
    /// Exposes reachable admitted members without making transport decisions in the router.
    fn spaceConnectionCandidates(&self) -> Result<Vec<crate::PeerRouter::SpaceConnectionCandidate>, CoreLinkError> {
        let space = self.spaceStore.space().map_err(CoreLinkError::internal)?;
        let mut candidates = Vec::new();
        for node in space.members {
            if self.spaceChannelScope(&node)?.is_none() { continue; }
            if let Some(route) = self.nodeRoutePlan(&node).map_err(CoreLinkError::internal)? {
                candidates.push(crate::PeerRouter::SpaceConnectionCandidate { nodeId: node, hops: route.hops() });
            }
        }
        Ok(candidates)
    }

    /// Negotiates through the current Space graph before a new physical edge exists.
    async fn requestSpaceConnection(&self, node: &str) -> Result<crate::PeerRouter::SpaceConnectionOffer, CoreLinkError> {
        let request = CoreCallRequest::new(operit_link::nextCoreRouteRequestId("space-connection"),
            crate::PeerRouter::SPACE_CONNECTION_TARGET, "offer", CoreValue::Null);
        let response = self.callNode(node.into(), request).await;
        operit_link::fromCoreValue(response.result?).map_err(|e| CoreLinkError::internal(e.to_string()))
    }

    fn localNodeId(&self) -> String {
        CoreNodeRouter::localNodeId(self)
    }
    async fn routedCall(
        &self,
        previousNodeId: String,
        request: RoutedCoreRequest<CoreCallRequest>,
    ) -> CoreCallResponse {
        let mut router = self.clone();
        CoreNodeRouter::routedCall(&mut router, previousNodeId, request).await
    }
    async fn routedWatchSnapshot(
        &self,
        previousNodeId: String,
        request: RoutedCoreRequest<CoreWatchRequest>,
    ) -> Result<CoreEvent, CoreLinkError> {
        let mut router = self.clone();
        CoreNodeRouter::routedWatchSnapshot(&mut router, previousNodeId, request).await
    }
    async fn routedWatch(
        &self,
        previousNodeId: String,
        request: RoutedCoreRequest<CoreWatchRequest>,
    ) -> Result<CoreEventStream, CoreLinkError> {
        let mut router = self.clone();
        CoreNodeRouter::routedWatch(&mut router, previousNodeId, request).await
    }
    async fn routedOpenPush(
        &self,
        previousNodeId: String,
        request: RoutedCoreRequest<CorePushRequest>,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        let mut router = self.clone();
        CoreNodeRouter::routedOpenPush(&mut router, previousNodeId, request).await
    }
    fn spaceChannelScope(&self, peerNodeId: &str) -> Result<Option<String>, CoreLinkError> {
        CoreNodeRouter::spaceChannelScope(self, peerNodeId)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NodeServices::{
        DiscoveredPeer, PairedPeer, PairingPrompt, PeerEndpoint, PeerTransport, PendingPairing,
    };
    use crate::SpaceRuntime::SpaceRuntime;
    use operit_host_api::HostManager::{
        defaultHostRuntimeTaskSchedulerHost, setDefaultHostRuntimeTaskSchedulerHost,
    };
    use operit_host_api::{
        FileEntry, FileExistence, FileInfo, FileSystemHost, FindFilesRequest, GrepCodeRequest,
        GrepCodeResult, HostEnvironmentDescriptor, HostError, HostResult, HostRuntimeAsyncTask,
        HostRuntimeTask, HostRuntimeTaskSchedulerHost, HostSecretStore, RuntimeSqliteConnection,
        RuntimeSqliteHost, RuntimeStorageEntry, RuntimeStorageHost,
        };
    use operit_link::{
        CoreEventKind, CorePushRequest, CoreStream, CoreStreamSource, CORE_INTERNAL_TARGET,
    };
    use operit_model::ChatMessage::ChatMessage;
    use operit_model::ChatTurnOptions::ChatTurnOptions;
    use operit_model::InputProcessingState::InputProcessingState;
    use operit_model::PromptFunctionType::PromptFunctionType;
    use operit_rslink_runtime::CoreStreamPool;
    use operit_runtime::core::chat::ChatRuntimeHolder::ChatRuntimeHolder;
    use operit_runtime::core::chat::ChatRuntimeSlot::ChatRuntimeSlot;
    use operit_runtime::services::core::MessageProcessingDelegate::coreResponseStreamSource;
    use operit_runtime::services::ChatServiceCore::ChatState;
    use operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore;
    use operit_store::PreferencesDataStore::{mutableStateFlow, MutableStateFlow, StateFlow};
    use operit_model::AiResponseStream::{AiResponseEvent, SharedAiResponseStream};
    use operit_util::MarkdownRenderStream::MarkdownStreamEvent;
    use serde::{Deserialize, Serialize};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Mutex as StdMutex, Once, OnceLock};
    use std::time::Duration;

    mod peer_fixture { include!("router_peer_fixture.rs"); }
    use peer_fixture::{TestRouteTarget, TestPeerService, installTestPeer};
    include!("device_tools_tests.rs");

    /// Stores runtime records in memory for route and Space integration tests.
    #[derive(Clone)]
    struct TestRuntimeStorageHost {
        files: Arc<StdMutex<BTreeMap<String, Vec<u8>>>>,
        modifiedTimes: Arc<StdMutex<BTreeMap<String, i64>>>,
        runtimeRoot: std::path::PathBuf,
        workspaceRoot: std::path::PathBuf,
    }

    impl Default for TestRuntimeStorageHost {
        /// Creates an in-memory storage host with real root paths for path-only callers.
        fn default() -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("test clock must be after UNIX_EPOCH")
                .as_nanos();
            let root = std::env::temp_dir().join(format!(
                "operit-node-runtime-route-test-{}-{nanos}",
                std::process::id(),
            ));
            let runtimeRoot = root.join("runtime");
            let workspaceRoot = root.join("workspace");
            std::fs::create_dir_all(&runtimeRoot).expect("test runtime root must be creatable");
            std::fs::create_dir_all(&workspaceRoot).expect("test workspace root must be creatable");
            Self {
                files: Arc::new(StdMutex::new(BTreeMap::new())),
                modifiedTimes: Arc::new(StdMutex::new(BTreeMap::new())),
                runtimeRoot,
                workspaceRoot,
            }
        }
    }

    struct TestStorageWriteSession {
        host: TestRuntimeStorageHost,
        path: String,
        bytes: Vec<u8>,
    }

    impl operit_host_api::RuntimeStorageWriteSession for TestStorageWriteSession {
        fn writeChunk(&mut self, chunk: &[u8]) -> HostResult<()> {
            self.bytes.extend_from_slice(chunk);
            Ok(())
        }
        fn commit(self: Box<Self>) -> HostResult<()> {
            self.host.files.lock().map_err(|e|HostError::new(e.to_string()))?
                .insert(self.path, self.bytes);
            Ok(())
        }
        fn discard(self: Box<Self>) -> HostResult<()> { Ok(()) }
    }

    impl RuntimeStorageHost for TestRuntimeStorageHost {
        fn openWriteSession(&self, path: &str) -> HostResult<Option<Box<dyn operit_host_api::RuntimeStorageWriteSession>>> {
            Ok(Some(Box::new(TestStorageWriteSession { host: self.clone(), path: path.into(), bytes: Vec::new() })))
        }
        fn openTransactionDatabase(&self, path: &str) -> operit_host_api::HostResult<Box<dyn operit_host_api::RuntimeSqliteConnection>> {
            operit_host_api::RuntimeSqliteHost::openSqliteDatabase(
                &operit_host_native_storage::NativeRuntimeStorageHost::new(self.runtimeRoot.clone(),self.workspaceRoot.clone()),path)
        }
        /// Confirms synchronous in-memory publication without copying or rewriting bytes.
        fn flushFile(&self, path: &str) -> operit_host_api::HostResult<()> {
            if !self.exists(path)? {
                return Err(operit_host_api::HostError::new("runtime storage entry not found"));
            }
            Ok(())
        }

        /// Returns the physical runtime root used by path-only test callers.
        #[allow(non_snake_case)]
        fn runtimeRootDir(&self) -> Option<std::path::PathBuf> {
            Some(self.runtimeRoot.clone())
        }

        /// Returns the physical workspace root used by path-only test callers.
        #[allow(non_snake_case)]
        fn workspaceRootDir(&self) -> Option<std::path::PathBuf> {
            Some(self.workspaceRoot.clone())
        }

        /// Reads one in-memory runtime storage file.
        #[allow(non_snake_case)]
        fn readBytes(&self, path: &str) -> HostResult<Vec<u8>> {
            self.files
                .lock()
                .map_err(|error| HostError::new(error.to_string()))?
                .get(path)
                .cloned()
                .ok_or_else(|| HostError::new(format!("missing runtime storage entry: {path}")))
        }

        /// Carries source timestamps through the real file synchronization path.
        fn modifiedAt(&self, path: &str) -> HostResult<i64> {
            if !self.exists(path)? { return Err(HostError::new("missing runtime storage entry")); }
            Ok(self.modifiedTimes.lock().unwrap().get(path).copied().unwrap_or(1))
        }

        fn setModifiedAt(&self, path: &str, time: i64) -> HostResult<()> {
            if !self.exists(path)? { return Err(HostError::new("missing runtime storage entry")); }
            self.modifiedTimes.lock().unwrap().insert(path.to_owned(), time);
            Ok(())
        }

        /// Reads one bounded range from an in-memory runtime storage file.
        #[allow(non_snake_case)]
        fn readBytesRange(&self, path: &str, offset: u64, length: usize) -> HostResult<Vec<u8>> {
            let content = self.readBytes(path)?;
            let start = usize::try_from(offset)
                .map_err(|_| HostError::new("runtime storage offset does not fit usize"))?;
            if start >= content.len() {
                return Ok(Vec::new());
            }
            let end = start
                .checked_add(length)
                .ok_or_else(|| HostError::new("runtime storage byte range overflows usize"))?
                .min(content.len());
            Ok(content[start..end].to_vec())
        }

        /// Atomically publishes one complete in-memory test entry.
        fn writeBytesAtomically(&self, path: &str, content: &[u8]) -> operit_host_api::HostResult<()> {
            self.writeBytes(path, content)
        }

        /// Writes one in-memory runtime storage file.
        #[allow(non_snake_case)]
        fn writeBytes(&self, path: &str, content: &[u8]) -> HostResult<()> {
            self.files
                .lock()
                .map_err(|error| HostError::new(error.to_string()))?
                .insert(path.to_string(), content.to_vec());
            Ok(())
        }

        /// Appends bytes to one in-memory runtime storage file.
        #[allow(non_snake_case)]
        fn appendBytes(&self, path: &str, content: &[u8]) -> HostResult<()> {
            self.files
                .lock()
                .map_err(|error| HostError::new(error.to_string()))?
                .entry(path.to_string())
                .or_default()
                .extend_from_slice(content);
            Ok(())
        }

        /// Removes one in-memory runtime storage entry.
        fn delete(&self, path: &str, _recursive: bool) -> HostResult<()> {
            self.files
                .lock()
                .map_err(|error| HostError::new(error.to_string()))?
                .remove(path);
            Ok(())
        }

        /// Reports whether one in-memory runtime storage entry exists.
        fn exists(&self, path: &str) -> HostResult<bool> {
            Ok(self
                .files
                .lock()
                .map_err(|error| HostError::new(error.to_string()))?
                .contains_key(path))
        }

        /// Lists in-memory runtime storage entries under a prefix.
        fn list(&self, prefix: &str) -> HostResult<Vec<RuntimeStorageEntry>> {
            Ok(self
                .files
                .lock()
                .map_err(|error| HostError::new(error.to_string()))?
                .iter()
                .filter(|(path, _)| path.starts_with(prefix))
                .map(|(path, content)| RuntimeStorageEntry {
                    path: path.clone(),
                    isDirectory: false,
                    size: content.len() as i64,
                })
                .collect())
        }
    }

    /// Provides a file host shell for constructing unused local chat runtime state in tests.
    #[derive(Clone, Debug, Default)]
    struct TestFileSystemHost;

    /// Wraps the route fixture's nonpersistent backend in the production VFS boundary.
    fn testFileSystem() -> Arc<operit_vfs::VisualFileSystem::VisualFileSystem> {
        Arc::new(operit_vfs::VisualFileSystem::VisualFileSystem::builtinOnly(
            Arc::new(TestFileSystemHost), "/runtime".into(), "/workspace".into(),
        ))
    }

    impl TestFileSystemHost {
        /// Creates the standard file host error used by unsupported test operations.
        fn unsupported(operation: &str) -> HostError {
            HostError::new(format!(
                "test file system host does not support {operation}"
            ))
        }
    }

    #[operit_host_api::async_trait]
    impl FileSystemHost for TestFileSystemHost {
        /// Returns the test environment label.
        #[allow(non_snake_case)]
        fn envLabel(&self) -> &str {
            "test"
        }

        /// Returns a host descriptor for the synthetic test environment.
        #[allow(non_snake_case)]
        fn environmentDescriptor(&self) -> HostEnvironmentDescriptor {
            HostEnvironmentDescriptor::android()
        }

        /// Accepts paths without touching a platform file system.
        #[allow(non_snake_case)]
        fn validatePath(&self, _path: &str, _paramName: &str) -> HostResult<()> {
            Ok(())
        }

        /// Rejects file listing because the route test does not access files.
        #[allow(non_snake_case)]
        fn listFiles(&self, _path: &str) -> HostResult<Vec<FileEntry>> {
            Err(Self::unsupported("listFiles"))
        }

        /// Rejects text reads because the route test does not access files.
        #[allow(non_snake_case)]
        fn readFile(&self, _path: &str) -> HostResult<String> {
            Err(Self::unsupported("readFile"))
        }

        /// Rejects bounded text reads because the route test does not access files.
        #[allow(non_snake_case)]
        fn readFileWithLimit(&self, _path: &str, _maxBytes: usize) -> HostResult<String> {
            Err(Self::unsupported("readFileWithLimit"))
        }

        /// Rejects byte reads because the route test does not access files.
        #[allow(non_snake_case)]
        fn readFileBytes(&self, _path: &str) -> HostResult<Vec<u8>> {
            Err(Self::unsupported("readFileBytes"))
        }

        /// Rejects text writes because the route test does not access files.
        #[allow(non_snake_case)]
        fn writeFile(&self, _path: &str, _content: &str, _append: bool) -> HostResult<()> {
            Err(Self::unsupported("writeFile"))
        }

        /// Rejects byte writes because the route test does not access files.
        #[allow(non_snake_case)]
        fn writeFileBytes(&self, _path: &str, _content: &[u8]) -> HostResult<()> {
            Err(Self::unsupported("writeFileBytes"))
        }

        /// Rejects deletion because the route test does not access files.
        #[allow(non_snake_case)]
        fn deleteFile(&self, _path: &str, _recursive: bool) -> HostResult<()> {
            Err(Self::unsupported("deleteFile"))
        }

        /// Reports missing files without touching a platform file system.
        #[allow(non_snake_case)]
        fn fileExists(&self, _path: &str) -> HostResult<FileExistence> {
            Ok(FileExistence {
                exists: false,
                isDirectory: false,
                size: 0,
            })
        }

        /// Rejects moves because the route test does not access files.
        #[allow(non_snake_case)]
        fn moveFile(&self, _source: &str, _destination: &str) -> HostResult<()> {
            Err(Self::unsupported("moveFile"))
        }

        /// Rejects copies because the route test does not access files.
        #[allow(non_snake_case)]
        fn copyFile(&self, _source: &str, _destination: &str, _recursive: bool) -> HostResult<()> {
            Err(Self::unsupported("copyFile"))
        }

        /// Rejects directory creation because the route test does not access files.
        #[allow(non_snake_case)]
        fn makeDirectory(&self, _path: &str, _createParents: bool) -> HostResult<()> {
            Err(Self::unsupported("makeDirectory"))
        }

        /// Rejects file search because the route test does not access files.
        #[allow(non_snake_case)]
        fn findFiles(&self, _request: FindFilesRequest) -> HostResult<Vec<String>> {
            Err(Self::unsupported("findFiles"))
        }

        /// Rejects file metadata reads because the route test does not access files.
        #[allow(non_snake_case)]
        fn fileInfo(&self, _path: &str) -> HostResult<FileInfo> {
            Err(Self::unsupported("fileInfo"))
        }

        /// Rejects code grep because the route test does not access files.
        #[allow(non_snake_case)]
        fn grepCode(&self, _request: GrepCodeRequest) -> HostResult<GrepCodeResult> {
            Err(Self::unsupported("grepCode"))
        }

        /// Rejects archive creation because the route test does not access files.
        #[allow(non_snake_case)]
        fn zipFiles(&self, _source: &str, _destination: &str) -> HostResult<()> {
            Err(Self::unsupported("zipFiles"))
        }

        /// Rejects archive extraction because the route test does not access files.
        #[allow(non_snake_case)]
        fn unzipFiles(&self, _source: &str, _destination: &str) -> HostResult<()> {
            Err(Self::unsupported("unzipFiles"))
        }

        /// Rejects OS open because the route test does not access files.
        #[allow(non_snake_case)]
        async fn openFile(&self, _path: &str) -> HostResult<()> {
            Err(Self::unsupported("openFile"))
        }

        /// Rejects OS share because the route test does not access files.
        #[allow(non_snake_case)]
        async fn shareFile(&self, _path: &str, _title: &str) -> HostResult<()> {
            Err(Self::unsupported("shareFile"))
        }
    }

    /// Stores encrypted preference secrets in process memory for runtime initialization tests.
    #[derive(Default)]
    struct TestSecretStore {
        values: StdMutex<BTreeMap<String, Vec<u8>>>,
    }

    impl HostSecretStore for TestSecretStore {
        /// Reads one test secret from memory.
        #[allow(non_snake_case)]
        fn readSecret(&self, key: &str) -> HostResult<Option<Vec<u8>>> {
            Ok(self
                .values
                .lock()
                .map_err(|error| HostError::new(error.to_string()))?
                .get(key)
                .cloned())
        }

        /// Writes one test secret into memory.
        #[allow(non_snake_case)]
        fn writeSecret(&self, key: &str, content: &[u8]) -> HostResult<()> {
            self.values
                .lock()
                .map_err(|error| HostError::new(error.to_string()))?
                .insert(key.to_string(), content.to_vec());
            Ok(())
        }

        /// Deletes one test secret from memory.
        #[allow(non_snake_case)]
        fn deleteSecret(&self, key: &str) -> HostResult<()> {
            self.values
                .lock()
                .map_err(|error| HostError::new(error.to_string()))?
                .remove(key);
            Ok(())
        }
    }

    /// Dispatches local Core requests through a real test SpaceRuntime.
    struct TestSpaceRuntimeSharedClient {
        spaceRuntime: Arc<dyn CoreLinkSharedClient + Send + Sync>,
        bindingStore: Option<CoreNodeBindingStore>,
    }

    #[async_trait(?Send)]
    impl CoreLinkSharedClient for TestSpaceRuntimeSharedClient {
        /// Executes one local annotation-addressed call through SpaceRuntime.
        async fn call(&self, request: CoreCallRequest) -> CoreCallResponse {
            if request.target == "core/server.application"
                && request.methodName == "syncApplyImmediateBindingOperation"
            {
                let result = (|| {
                    let CoreValue::Map(args) = &request.args else {
                        return Err(CoreLinkError::internal("Missing binding arguments"));
                    };
                    let operation = operit_link::fromCoreValue(
                        args.get("operation").cloned().ok_or_else(|| CoreLinkError::internal("Missing binding operation"))?,
                    ).map_err(|error| CoreLinkError::internal(error.to_string()))?;
                    self.bindingStore.as_ref().ok_or_else(|| CoreLinkError::internal("Missing binding store"))?
                        .applyImmediateOperation(&operation).map_err(CoreLinkError::internal)?;
                    operit_link::toCoreValue(serde_json::json!({"applied": true}))
                        .map_err(|error| CoreLinkError::internal(error.to_string()))
                })();
                return CoreCallResponse { requestId: request.requestId, result };
            }
            self.spaceRuntime.call(request).await
        }

        /// Reads one local annotation-addressed watch snapshot through SpaceRuntime.
        #[allow(non_snake_case)]
        async fn watchSnapshot(
            &self,
            request: CoreWatchRequest,
        ) -> Result<CoreEvent, CoreLinkError> {
            self.spaceRuntime.watchSnapshot(request).await
        }

        /// Opens one local annotation-addressed watch through SpaceRuntime.
        async fn watch(&self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
            self.spaceRuntime.watch(request).await
        }

        /// Opens an input stream through the injected Space test runtime.
        async fn openPush(
            &self,
            request: operit_link::CorePushRequest,
        ) -> Result<Box<dyn operit_link::CoreLinkPushSession>, operit_link::CoreLinkError> {
            self.spaceRuntime.openPush(request).await
        }
    }

    /// Stores one binding table entry for route integration tests.
    struct TestBindingRuntime {
        binding: StdMutex<CoreNodeBindingRecord>,
        reads: std::sync::atomic::AtomicUsize,
    }

    impl TestBindingRuntime {
        /// Creates a binding runtime with one chat binding.
        fn new(key: &str, nodeId: String) -> Self {
            Self {
                reads: std::sync::atomic::AtomicUsize::new(0),
                binding: StdMutex::new(CoreNodeBindingRecord {
                    key: key.to_string(),
                    nodeId,
                    generation: 1,
                }),
            }
        }

        /// Selects a new owner for the test Binding and advances its generation.
        #[allow(non_snake_case)]
        fn setNodeId(&self, nodeId: String) {
            let mut binding = self
                .binding
                .lock()
                .expect("test binding mutex must not be poisoned");
            if binding.nodeId != nodeId {
                binding.nodeId = nodeId;
                binding.generation += 1;
            }
        }
    }

    impl CoreNodeBindingRuntime for TestBindingRuntime {
        /// Returns the single binding record owned by this test runtime.
        fn binding(&self, key: &str) -> Result<CoreNodeBindingRecord, CoreLinkError> {
            self.reads.fetch_add(1, Ordering::SeqCst);
            let binding = self
                .binding
                .lock()
                .expect("test binding mutex must not be poisoned");
            if key == binding.key {
                Ok(binding.clone())
            } else {
                Err(CoreLinkError::new(
                    "CORE_BINDING_READ_FAILED",
                    format!("unknown test binding: {key}"),
                ))
            }
        }

        /// Returns the selected node id for the single test binding.
        #[allow(non_snake_case)]
        fn bindingNodeId(&self, key: &str) -> Result<String, CoreLinkError> {
            self.binding(key).map(|binding| binding.nodeId)
        }
    }

    /// Creates a local runtime shell for tests that route every exercised request remotely.
    #[allow(non_snake_case)]
    fn testLocalRuntime(storage: Arc<dyn RuntimeStorageHost>) -> CoreNodeLocalRuntime {
        testLocalRuntimeWithHolder(storage).0
    }

    #[tokio::test]
    async fn device_space_watch_tracks_remote_membership_without_reopening() {
        let _globalGuard = routeTestGlobalLock().lock().await;
        use crate::RuntimeRemoteLinkService::RuntimeRemoteLinkService;
        use operit_store::CoreSpaceStore::CoreSpaceDeviceProfile;
        installTestRuntimeScheduler();
        let storage: Arc<dyn RuntimeStorageHost> = Arc::new(TestRuntimeStorageHost::default());
        let store = CoreSpaceStore::new(storage.clone());
        let initial = store.initialize().unwrap();
        let localId = initial.members[0].clone();
        let peerId = "overview-watch-peer".to_string();
        store
            .importDeviceProfiles(
                [localId.clone(), peerId.clone()]
                    .into_iter()
                    .map(|nodeId| CoreSpaceDeviceProfile {
                        protocolVersion: None,
                        displayName: nodeId.clone(),
                        nodeId,
                        userName: String::new(),
                        platform: "test".to_string(),
                        model: "test".to_string(),
                        coreVersion: None,
                        updatedAt: 1,
                        pairingIncarnation: None,
                    })
                    .collect(),
            )
            .unwrap();
        let runtime = testLocalRuntime(storage.clone());
        let router = CoreNodeRouter::new(runtime.clone()).unwrap();
        let peers = TestPeerService::new(localId.clone(), peerId.clone(), Arc::new(TestClientEndpoint));
        peers.close();
        router.installNodeServices(NodeServices::new(peers)).unwrap();
        let service = RuntimeRemoteLinkService::newWithRouter(runtime, router);
        let watch = service.deviceSpaceSnapshotFlow().unwrap();
        assert_eq!(watch.value().space.members.len(), 1);
        // Simulate the inbound Access handler using a separate store handle.
        CoreSpaceStore::new(storage)
            .adopt(CoreSpace {
                members: vec![localId, peerId],
                spaceRevision: initial.spaceRevision + 1,
                ..initial
            })
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while watch.value().space.members.len() != 2 {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(watch.value().topology.devices.len(), 2);
        store.rename("renamed-from-peer".to_string()).unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            while watch.value().space.spaceName != "renamed-from-peer" {
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }

    /// Creates a local runtime shell and returns its real chat holder for end-to-end tests.
    #[allow(non_snake_case)]
    fn testLocalRuntimeWithHolder(
        storage: Arc<dyn RuntimeStorageHost>,
    ) -> (
        CoreNodeLocalRuntime,
        Arc<tokio::sync::Mutex<ChatRuntimeHolder>>,
    ) {
        let runtimeRoot = storage
            .runtimeRootDir()
            .expect("test runtime storage host must expose a runtime root");
        let workspaceRoot = storage
            .workspaceRootDir()
            .expect("test runtime storage host must expose a workspace root");
        operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(storage.clone());
        operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(Arc::new(
            operit_host_native_storage::NativeRuntimeStorageHost::new(runtimeRoot.clone(), workspaceRoot.clone()),
        ));
        operit_store::RuntimeStorageHost::setDefaultHostSecretStore(Arc::new(
            TestSecretStore::default(),
        ));

        let chatRuntimeHolder = Arc::new(tokio::sync::Mutex::new(ChatRuntimeHolder::new(
            testFileSystem(), operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost())));
        let spaceRuntime = Arc::new(SpaceRuntime::new(chatRuntimeHolder.clone()));
        let sharedClient: Arc<dyn CoreLinkSharedClient + Send + Sync> =
            Arc::new(TestSpaceRuntimeSharedClient {
                spaceRuntime: spaceRuntime.clone(),
                bindingStore: None,
            });
        (
            CoreNodeLocalRuntime::new(
                sharedClient.clone(),
                sharedClient,
                storage,
                Arc::new(|_schema| None),
                Arc::new(|_runtime| Ok(())),
                Arc::new(|request| {
                    Err(CoreLinkError::new(
                        "UNEXPECTED_LOCAL_PUSH",
                        format!("local shell push was invoked: {}", request.methodName),
                    ))
                }),
                spaceRuntime,
            ),
            chatRuntimeHolder,
        )
    }

    /// Node-local dispatch accepts a Link service without constructing chat/application state.
    #[tokio::test]
    async fn local_space_dispatch_uses_injected_link_service() {
        struct DeviceService(Arc<StdMutex<Vec<CoreValue>>>);
        struct DeviceInput(Arc<StdMutex<Vec<CoreValue>>>);
        #[async_trait]
        impl CoreLinkPushSession for DeviceInput {
            /// Records inputs sent to the injected Space service.
            async fn send(&mut self, value: CoreValue) -> Result<(), CoreLinkError> {
                self.0.lock().unwrap().push(value);
                Ok(())
            }
            /// Completes the fixture input without using the application Push callback.
            async fn close(self: Box<Self>) -> Result<(), CoreLinkError> { Ok(()) }
        }
        #[async_trait(?Send)]
        impl CoreLinkSharedClient for DeviceService {
            async fn call(&self, request: CoreCallRequest) -> CoreCallResponse {
                CoreCallResponse::ok(request.requestId, request.args)
            }
            async fn watchSnapshot(
                &self,
                request: CoreWatchRequest,
            ) -> Result<CoreEvent, CoreLinkError> {
                Ok(CoreEvent {
                    requestId: Some(request.requestId),
                    target: request.target,
                    propertyName: request.propertyName,
                    kind: CoreEventKind::Snapshot,
                    value: request.args,
                })
            }
            async fn watch(
                &self,
                request: CoreWatchRequest,
            ) -> Result<CoreEventStream, CoreLinkError> {
                let (sender, receiver) = CoreEventStream::channel();
                sender.send(self.watchSnapshot(request).await?).unwrap();
                Ok(receiver)
            }

            /// Opens an input on the injected service instead of the application dispatcher.
            async fn openPush(
                &self,
                request: operit_link::CorePushRequest,
            ) -> Result<Box<dyn operit_link::CoreLinkPushSession>, operit_link::CoreLinkError> {
                assert_eq!(request.target, "device");
                assert_eq!(request.methodName, "input");
                Ok(Box::new(DeviceInput(self.0.clone())))
            }
        }
        let inputs = Arc::new(StdMutex::new(Vec::new()));
        let client = Arc::new(DeviceService(inputs.clone()));
        let runtime = CoreNodeLocalRuntime::new(
            client.clone(),
            client.clone(),
            Arc::new(TestRuntimeStorageHost::default()),
            Arc::new(|_| None),
            Arc::new(|_| panic!("local dispatch must not install tool runtime")),
            Arc::new(|_| panic!("Space dispatch must not use application push")),
            client,
        );
        let value = CoreValue::String("device-state".into());
        let response = runtime
            .callSpace(CoreCallRequest::new(
                "device-call",
                "device",
                "read",
                value.clone(),
            ))
            .await;
        assert_eq!(response.requestId.0, "device-call");
        assert_eq!(response.result.unwrap(), value);
        let request = CoreWatchRequest::new("device-watch", "device", "state", value.clone());
        let snapshot = runtime.watchSpaceSnapshot(request.clone()).await.unwrap();
        assert_eq!(snapshot.requestId.unwrap().0, "device-watch");
        assert_eq!(snapshot.value, value);
        let mut stream = runtime.watchSpace(request).await.unwrap();
        assert_eq!(stream.recv().await.unwrap().value, value);
        assert!(stream.recv().await.is_none());
        let mut input = runtime.openSpacePush(CorePushRequest::new("device-input", "device", "input")).await.unwrap();
        input.send(value.clone()).await.unwrap();
        input.close().await.unwrap();
        assert_eq!(*inputs.lock().unwrap(), vec![value]);
    }

    /// Routes offline chat calls and observations locally without rewriting the remote owner.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn offline_binding_uses_local_source_without_changing_owner() {
        let _globalGuard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let router = testCoreNodeRouter("offline-client", "offline-owner", "offline-chat");
        let peers = TestPeerService::new(router.localNodeId(), "offline-owner".into(), Arc::new(TestClientEndpoint));
        peers.close();
        router.installNodeServices(NodeServices::new(peers.clone())).unwrap();
        router.spaceStore.setDirectPeers(Vec::new()).unwrap();
        let args = CoreValue::Map(BTreeMap::from([
            ("chatId".to_string(), CoreValue::String("offline-chat".to_string())),
        ]));
        assert!(!router.nodeIsReachable("offline-owner").unwrap());
        let status = router.bindingRouteStatus("offline-chat".into()).unwrap();
        assert_eq!(status.ownerNodeId, "offline-owner");
        assert!(!status.ownerReachable);
        assert!(status.activeIsLocal);
        assert_eq!(status.activeNodeId, "offline-client");
        assert_eq!(router.bindingRouteNodeId("offline-chat").unwrap(), "offline-client");
        assert_eq!(router.bindingStore.bindingNodeId("offline-chat").unwrap(), "offline-owner");
        let binding = router.bindingStore.binding("offline-chat").unwrap();
        for (method, argument) in [("sendUserMessage", "chatIdOverride"), ("cancelMessage", "chatId"), ("chatModelBinding", "chatId")] {
            let commandArgs = CoreValue::Map(BTreeMap::from([
                (argument.into(), CoreValue::String("offline-chat".into())),
            ]));
            assert!(!router.shouldRoute(method, &commandArgs).unwrap(),
                "an offline owner must select local execution of {method}");
            let request = CoreCallRequest::new(
                format!("offline-{method}"), CORE_INTERNAL_TARGET, method, commandArgs,
            );
            let route = crate::generated_core_call_route(&request).unwrap();
            assert_eq!(router.routeNodeId(route).await.unwrap(), "offline-client",
                "offline {method} must dispatch locally");
            assert_eq!(router.bindingStore.binding("offline-chat").unwrap(), binding);
        }
        assert_eq!(router.routeNodeId(GeneratedCoreRoute::Node {
            nodeId: "offline-owner".into(),
        }).await.unwrap(), "offline-owner");
        for method in ["chatMessagesFlow", "chatStateFlow"] {
            assert!(!router.shouldRouteWatch(method, &args).unwrap());
            assert!(router.shouldUseLocalWatchSource(method, &args).unwrap());
        }
        peers.attach(Arc::new(TestClientEndpoint));
        let restored = router.bindingRouteStatus("offline-chat".into()).unwrap();
        assert!(restored.ownerReachable);
        assert!(!restored.activeIsLocal);
        assert_eq!(restored.activeNodeId, "offline-owner");
        assert_eq!(router.bindingRouteNodeId("offline-chat").unwrap(), "offline-owner");
        assert!(router.shouldRoute("chatModelBinding", &args).unwrap());
        assert_eq!(router.bindingStore.binding("offline-chat").unwrap(), binding);
        peers.close();
    }

    #[tokio::test]
    async fn core_node_route_state_reports_direct_peers_reachable() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let mut router = testCoreNodeRouter("route-state-core", "route-state-peer", "route-state-chat");
        router.spaceStore.admitRemoteMember(
            "route-state-ghost".into(), "Ghost".into(), "test".into(), "core".into(), "1".into(),
        ).unwrap();
        router.networkControlStore.admitMember("route-state-ghost".into()).unwrap();
        let peers = TestPeerService::new(
            "route-state-core".into(),
            "route-state-peer".into(),
            Arc::new(TestClientEndpoint),
        );
        router.installNodeServices(NodeServices::new(peers)).unwrap();
        let runtime = CoreNodeToolRouteRuntime {
            peerServices: router.peerServices.clone(),
            localNodeId: router.localNodeId(),
            spaceStore: router.spaceStore.clone(),
            networkControlStore: router.networkControlStore.clone(),
        };
        let state = runtime.coreNodeRouteState().unwrap();
        assert_eq!(state.currentNodeId, "route-state-core");
        let status = |nodeId: &str| {
            state
                .nodes
                .iter()
                .find(|node| node.nodeId == nodeId)
                .cloned()
                .expect("every member must appear in the route state")
        };
        assert!(status("route-state-core").reachable);
        // A directly paired peer resolves a single-hop plan; it used to be folded
        // into the multi-hop-only relay metadata and misreported as unreachable.
        let direct = status("route-state-peer");
        assert!(direct.reachable, "a directly paired peer must be reported reachable");
        assert_eq!(direct.relayHops, None, "a direct peer is not relayed");
        let ghost = status("route-state-ghost");
        assert!(!ghost.reachable, "a member without any route must stay unreachable");
        assert_eq!(ghost.relayHops, None);
    }

    #[tokio::test]
    async fn peer_sync_keeps_pairing_space_and_management_boundaries() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let mut router = testCoreNodeRouter("sync-local", "sync-peer", "sync-binding");
        let peers = TestPeerService::new("sync-local".into(), "sync-peer".into(), Arc::new(TestClientEndpoint));
        router.installNodeServices(NodeServices::new(peers)).unwrap();
        let space = router.spaceStore.space().unwrap();
        let request = RoutedCoreRequest {
            spaceId: space.spaceId,
            originNodeId: "sync-peer".into(),
            targetNodeId: "sync-local".into(),
            ttl: 0,
            routeKind: RoutedCoreRequestKind::Target,
            payload: PeerSyncMethod::CoreVersion.request("sync-test".into(), CoreValue::Null),
        };
        assert!(router.validatePeerSyncRoute("sync-peer", &request).unwrap());
        assert!(router.routedCall("unpaired".into(), request.clone()).await.result.is_err());
        let mut wrongSpace = request.clone();
        wrongSpace.spaceId = "other-space".into();
        assert!(router.routedCall("sync-peer".into(), wrongSpace).await.result.is_err());
        let mut management = request.clone();
        management.payload.target = "core/server.application".into();
        assert!(router.routedCall("sync-peer".into(), management).await.result.is_err());
        let mut wrongMethod = request.clone();
        wrongMethod.payload.methodName = "startPairing".into();
        assert!(router.routedCall("sync-peer".into(), wrongMethod).await.result.is_err());
        router.networkControlStore.disconnectNode("sync-peer".into()).unwrap();
        assert!(router.routedCall("sync-peer".into(), request).await.result.is_err());
    }

    /// Space peer calls need only a current pairing, never a specific pairing
    /// direction: joining a Space must not depend on which side dialed, so an
    /// inbound-only or outbound-only credential passes the peer gate while a
    /// missing pairing and a policy disconnect stay rejected.
    #[tokio::test]
    async fn space_peer_gate_admits_any_current_pairing_direction() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let router = testCoreNodeRouter("space-local", "space-peer", "space-binding");
        let peers = TestPeerService::new("space-local".into(), "space-peer".into(), Arc::new(TestClientEndpoint));
        router.installNodeServices(NodeServices::new(peers.clone())).unwrap();

        for (inbound, outbound) in [(true, false), (false, true), (true, true)] {
            peers.setPairingDirections(inbound, outbound);
            assert!(
                router.requireDirectPeer("space-peer", PairingDirection::Either).is_ok(),
                "a current pairing must pass regardless of direction (inbound={inbound} outbound={outbound})"
            );
        }
        peers.setPairingDirections(false, false);
        let error = router.requireDirectPeer("space-peer", PairingDirection::Either).unwrap_err();
        assert_eq!(error.code, "PEER_NOT_AUTHORIZED");
        peers.setPairingDirections(true, true);
        router.networkControlStore.disconnectNode("space-peer".into()).unwrap();
        let error = router.requireDirectPeer("space-peer", PairingDirection::Either).unwrap_err();
        assert_eq!(error.code, "CORE_NODE_REVOKED");
    }
    /// A handoff must use the admitted peer sync surface, never the local-only application target.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn route_handoff_installs_binding_through_peer_sync() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let sourceId = "handoff-source";
        let targetId = "handoff-target";
        let chatId = "handoff-chat";
        let space = CoreSpace {
            spaceId: "handoff-space".into(),
            spaceName: "Handoff test".into(),
            spaceRevision: 2,
            members: vec![sourceId.into(), targetId.into()],
        };
        let (source, _) = testCoreNodeRouterInJoinedSpace(
            sourceId, targetId, chatId, sourceId, space.clone(),
        );
        let (mut target, _) = testCoreNodeRouterInJoinedSpace(
            targetId, sourceId, chatId, sourceId, space,
        );
        let targetBindingStore = CoreNodeBindingStore::new(target.localCore.runtimeStorageHost()).unwrap();
        let targetRuntime = Arc::make_mut(&mut target.localCore);
        targetRuntime.targetForSchema = Arc::new(|schema: &str| {
            if schema == "application" { Some("core/server.application") } else { None }
        });
        targetRuntime.applicationClient = Arc::new(TestSpaceRuntimeSharedClient {
            spaceRuntime: targetRuntime.spaceRuntime.clone(),
            bindingStore: Some(targetBindingStore.clone()),
        });
        let sourceBindingStore = CoreNodeBindingStore::new(source.localCore.runtimeStorageHost()).unwrap();
        sourceBindingStore.create(chatId, sourceId).unwrap();
        let commit = sourceBindingStore.compareAndSet(chatId, sourceId, targetId).unwrap();
        let peer = installTestPeer(&source, targetId.into(), TestCoreNodeRouterEndpoint::new(target)).unwrap();
        let service = RuntimeRemoteLinkService::newWithRouter((*source.localCore).clone(), source.clone());

        assert!(targetBindingStore.bindingOptional(chatId).unwrap().is_none());

        service.installRouteBindingOnTarget(targetId, commit.operation.clone()).await
            .expect("handoff must install the committed binding through the authenticated sync protocol");
        assert_eq!(targetBindingStore.binding(chatId).unwrap(), commit.binding);
        service.installRouteBindingOnTarget(sourceId, commit.operation).await
            .expect("local binding installation must remain a no-op");
        peer.close();
    }

    /// A stalled input must leave all slots and unrelated route changes available, including newly created chats.
    #[tokio::test]
    async fn stalled_chat_upload_keeps_navigation_and_other_chat_routes_available() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let storage = Arc::new(TestRuntimeStorageHost::default());
        let (runtime, holder) = testLocalRuntimeWithHolder(storage);
        let active = {
            let mut holder = holder.lock().await;
            let manager = &holder.getCore(ChatRuntimeSlot::MAIN).chatHistoryDelegate.chatHistoryManager;
            for id in ["upload-active", "upload-other"] {
                manager.saveChatHistory(operit_model::ChatEntity::ChatEntity::new(
                    id.into(), id.into(), 0).toChatHistory(Vec::new())).unwrap();
            }
            manager.beginChatExecution("upload-active").unwrap()
        };
        let request = CorePushRequest::new("stalled-chat-upload", CORE_INTERNAL_TARGET, "sendUserMessageStream")
            .withArgs(operit_link::toCoreValue(serde_json::json!({
                "promptFunctionType": PromptFunctionType::CHAT, "participantId": null,
                "chatIdOverride": "upload-active", "expectedByteLength": 3,
                "proxySenderNameOverride": null, "chatProviderIdOverride": null,
                "chatModelIdOverride": null, "attachments": [], "replyToMessage": null,
                "turnOptions": ChatTurnOptions::default(),
            })).unwrap());
        let mut input = runtime.spaceRuntime.openPush(request).await.unwrap();
        // Capacity is one. The second send proves that the actual generated consumer entered its upload wait.
        for chunk in ["a", "b"] {
            tokio::time::timeout(Duration::from_secs(2), input.send(CoreValue::String(chunk.into())))
                .await.expect("the upload consumer must start").unwrap();
        }
        {
            let mut holder = tokio::time::timeout(Duration::from_secs(2), holder.lock()).await
                .expect("an upload must not reserve every chat runtime");
            let core = holder.getCore(ChatRuntimeSlot::MAIN);
            core.switchChatLocal("upload-other".into()).await.unwrap();
            core.chatHistoryDelegate.chatHistoryManager.saveChatHistory(
                operit_model::ChatEntity::ChatEntity::new("upload-new".into(), "New Chat".into(), 0)
                    .toChatHistory(Vec::new())).unwrap();
            holder.getCore(ChatRuntimeSlot::DETACHED("upload-window".into()))
                .switchChatLocal("upload-new".into()).await.unwrap();
        }
        for id in ["upload-other", "upload-new", "upload-active"] {
            let response = tokio::time::timeout(Duration::from_secs(2), runtime.callSpace(CoreCallRequest::new(
                format!("route-{id}"), CORE_INTERNAL_TARGET, "beforeChangeRoute",
                operit_link::toCoreValue(serde_json::json!({"chatId": id})).unwrap(),
            ))).await.expect("another chat's route check must not wait for the upload");
            if id == "upload-active" {
                assert!(response.result.unwrap_err().message.contains("Conversation is executing"));
            } else { response.result.unwrap(); }
        }
        assert!(input.close().await.unwrap_err().message.contains("Text upload incomplete"));
        active.release().unwrap();
        let holder = holder.lock().await;
        assert!(!holder.cores[&ChatRuntimeSlot::MAIN].chatHistoryDelegate.chatHistoryManager
            .hasUserMessage("upload-active".into()).unwrap());
    }

    /// Manual selection moves the binding without resuming a turn and preserves it on rejection.
    #[tokio::test]
    async fn manual_chat_execution_device_selection_checks_idle_and_does_not_resume() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        struct LifecycleClient {
            calls: StdMutex<Vec<String>>,
            busy: std::sync::atomic::AtomicBool,
        }
        #[async_trait(?Send)]
        impl CoreLinkSharedClient for LifecycleClient {
            async fn call(&self, request: CoreCallRequest) -> CoreCallResponse {
                self.calls.lock().unwrap().push(request.methodName.clone());
                assert_eq!(request.methodName, "beforeChangeRoute", "manual selection must not start a turn");
                if self.busy.load(Ordering::SeqCst) {
                    CoreCallResponse::err(request.requestId, CoreLinkError::internal("chat is executing"))
                } else {
                    CoreCallResponse::ok(request.requestId, CoreValue::Null)
                }
            }
            async fn watchSnapshot(&self, _: CoreWatchRequest) -> Result<CoreEvent, CoreLinkError> {
                unreachable!()
            }
            async fn watch(&self, _: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
                unreachable!()
            }
            async fn openPush(&self, _: CorePushRequest) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
                unreachable!()
            }
        }
        #[derive(Default)]
        struct FileReadinessClient {
            subscribed: std::sync::atomic::AtomicBool,
            complete: std::sync::atomic::AtomicBool,
        }
        #[async_trait(?Send)]
        impl CoreLinkSharedClient for FileReadinessClient {
            async fn call(&self, request: CoreCallRequest) -> CoreCallResponse {
                let value = match request.methodName.as_str() {
                    "syncClock" if !self.complete.load(Ordering::SeqCst) => serde_json::json!({"ranges":{"third":[[1,8],[10,18]]}}),
                    "syncClock" | "syncChatFileBoundary" => serde_json::json!({"ranges":{"third":[[1,18]]}}),
                    "syncPrepareChatFiles" if self.subscribed.load(Ordering::SeqCst) => serde_json::json!(18),
                    "syncPrepareChatFiles" => return CoreCallResponse::err(request.requestId,
                        CoreLinkError::internal("target file write failed")),
                    other => panic!("unexpected readiness method: {other}"),
                };
                CoreCallResponse::ok(request.requestId, operit_link::toCoreValue(value).unwrap())
            }
            async fn watchSnapshot(&self, _: CoreWatchRequest) -> Result<CoreEvent, CoreLinkError> { unreachable!() }
            async fn watch(&self, _: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> { unreachable!() }
            async fn openPush(&self, _: CorePushRequest) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> { unreachable!() }
        }
        let mut router = testCoreNodeRouter("select-local", "select-peer", "select-chat");
        router.spaceStore.writeLocalDeviceProfile(
            "Local".into(), "test".into(), "core".into(), "1".into(), Some("test-core".into()),
        ).unwrap();
        let store = CoreNodeBindingStore::new(router.localCore.runtimeStorageHost()).unwrap();
        store.create("select-chat", "select-peer").unwrap();
        router.bindingStore = Arc::new(store.clone());
        let lifecycle = Arc::new(LifecycleClient {
            calls: StdMutex::new(Vec::new()),
            busy: std::sync::atomic::AtomicBool::new(true),
        });
        let (mut owner, _) = testCoreNodeRouterInJoinedSpace(
            "select-peer", "select-local", "select-chat", "select-peer", router.spaceStore.initialize().unwrap(),
        );
        Arc::make_mut(&mut owner.localCore).spaceRuntime = lifecycle.clone();
        let peer = installTestPeer(&router, "select-peer".into(), TestCoreNodeRouterEndpoint::new(owner)).unwrap();
        let readiness = Arc::new(FileReadinessClient::default());
        router.installTestApplicationClient(readiness.clone());
        let service = RuntimeRemoteLinkService::newWithRouter((*router.localCore).clone(), router);
        let before = store.binding("select-chat").unwrap();
        let error = service.changeChatExecutionDevice("select-chat".into(), "select-local".into())
            .await.unwrap_err();
        assert!(error.contains("chat is executing"), "{error}");
        assert_eq!(store.binding("select-chat").unwrap(), before);
        lifecycle.busy.store(false, Ordering::SeqCst);
        let error = service.changeChatExecutionDevice("select-chat".into(), "select-local".into())
            .await.unwrap_err();
        assert!(error.contains("target file write failed"), "{error}");
        assert_eq!(store.binding("select-chat").unwrap(), before, "file failure must preserve execution ownership");
        readiness.subscribed.store(true, Ordering::SeqCst);
        let error = service.changeChatExecutionDevice("select-chat".into(), "select-local".into()).await.unwrap_err();
        assert!(error.contains("missing chat file metadata"), "{error}");
        assert_eq!(store.binding("select-chat").unwrap(), before);
        readiness.complete.store(true, Ordering::SeqCst);
        let status = service.changeChatExecutionDevice("select-chat".into(), "select-local".into())
            .await.unwrap();
        assert_eq!(store.binding("select-chat").unwrap().nodeId, "select-local");
        assert_eq!(status.ownerNodeId, "select-local");
        assert!(status.ownerIsLocal);
        assert_eq!(*lifecycle.calls.lock().unwrap(), vec!["beforeChangeRoute"; 4]);
        peer.close();
    }

    /// Offline takeover must move ownership to either surviving Core without consulting
    /// the missing owner or requiring files that exist only on that owner.
    #[tokio::test]
    async fn manual_chat_execution_device_selection_takes_over_offline_owner() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        for targetId in ["takeover-local", "takeover-peer"] {
            let localId = "takeover-local";
            let peerId = "takeover-peer";
            let ownerId = "takeover-offline";
            let chatId = "takeover-chat";
            let space = CoreSpace {
                spaceId: "takeover-space".into(),
                spaceName: "Offline takeover".into(),
                spaceRevision: 3,
                members: vec![localId.into(), peerId.into(), ownerId.into()],
            };
            let (mut router, _) = testCoreNodeRouterInJoinedSpace(
                localId, peerId, chatId, ownerId, space.clone(),
            );
            router.spaceStore.writeLocalDeviceProfile(
                "Local".into(), "test".into(), "core".into(), "1".into(), Some("test-core".into()),
            ).unwrap();
            let mut profiles = router.spaceStore.deviceProfiles().unwrap();
            for node in [peerId, ownerId] {
                let profile = profiles.get_mut(node).unwrap();
                profile.coreVersion = Some("test-core".into());
                profile.updatedAt += 1;
            }
            router.spaceStore.importDeviceProfiles(profiles.into_values().collect()).unwrap();
            let store = CoreNodeBindingStore::new(router.localCore.runtimeStorageHost()).unwrap();
            let initial = store.create(chatId, ownerId).unwrap();
            router.bindingStore = Arc::new(store.clone());
            let (mut target, _) = testCoreNodeRouterInJoinedSpace(
                peerId, localId, chatId, ownerId, space,
            );
            let targetStore = CoreNodeBindingStore::new(target.localCore.runtimeStorageHost()).unwrap();
            targetStore.applySyncedOperation(&initial.operation).unwrap();
            target.bindingStore = Arc::new(targetStore.clone());
            let runtime = Arc::make_mut(&mut target.localCore);
            runtime.targetForSchema = Arc::new(|schema: &str| {
                if schema == "application" { Some("core/server.application") } else { None }
            });
            runtime.applicationClient = Arc::new(TestSpaceRuntimeSharedClient {
                spaceRuntime: runtime.spaceRuntime.clone(),
                bindingStore: Some(targetStore.clone()),
            });
            let peer = installTestPeer(&router, peerId.into(), TestCoreNodeRouterEndpoint::new(target)).unwrap();
            assert!(!router.nodeIsReachable(ownerId).unwrap());
            assert!(router.nodeIsReachable(peerId).unwrap());
            let service = RuntimeRemoteLinkService::newWithRouter((*router.localCore).clone(), router.clone());

            // Task handoff still requires the old executor; it cannot silently become a takeover.
            let context = operit_tools::runtime_support::CoreRouteResumeContext {
                runtimeChatHistory: Vec::new(), workspacePath: None,
                promptFunctionType: operit_model::PromptFunctionType::PromptFunctionType::CHAT,
                enableThinking: false, participantId: String::new(), extensionOwner: String::new(),
                proxySenderName: None, notifyReplyOverride: None,
                chatProviderIdOverride: None, chatModelIdOverride: None, turnOptions: Default::default(),
            };
            assert!(service.requestChangeRoute(chatId.into(), targetId.into(), context).await.is_err());
            assert_eq!(store.binding(chatId).unwrap(), initial.binding);
            assert!(service.changeChatExecutionDevice(chatId.into(), ownerId.into()).await.is_err());
            assert_eq!(store.binding(chatId).unwrap(), initial.binding);

            // Neither fixture exposes file preparation. Success proves the missing file
            // boundary and the offline owner's lifecycle cannot block explicit takeover.
            let status = service.changeChatExecutionDevice(chatId.into(), targetId.into()).await.unwrap();
            let binding = store.binding(chatId).unwrap();
            assert_eq!(binding.nodeId, targetId);
            assert_eq!(binding.generation, initial.binding.generation + 1);
            assert_eq!(status.ownerNodeId, targetId);
            assert_eq!(status.ownerIsLocal, targetId == localId);
            assert!(status.ownerReachable);
            if targetId == peerId {
                assert_eq!(targetStore.binding(chatId).unwrap(), binding);
            }
            assert!(store.compareAndSet(chatId, ownerId, peerId).is_err());
            peer.close();
        }
    }

    #[tokio::test]
    async fn core_route_candidates_report_live_execution_capacity() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let router = testCoreNodeRouter("capacity-local", "capacity-peer", "capacity-chat");
        let link = installTestPeer(&router, "capacity-peer".into(), Arc::new(TestClientEndpoint)).unwrap();
        let runtime = CoreNodeToolRouteRuntime {
            peerServices: router.peerServices.clone(), localNodeId: router.localNodeId.clone(),
            spaceStore: router.spaceStore.clone(), networkControlStore: router.networkControlStore.clone(),
        };
        for (role, hasCore, expected) in [("relay", true, false), ("edge", true, true),
            ("user", true, true), ("user", false, false), ("edge", false, false)] {
            let mut profile = router.spaceStore.deviceProfiles().unwrap().remove("capacity-peer").unwrap();
            profile.coreVersion = hasCore.then(|| "test-core".into());
            profile.updatedAt += 1;
            router.spaceStore.importDeviceProfiles(vec![profile]).unwrap();
            router.networkControlStore.setIdentity(operit_store::NetworkControlStore::NetworkControlIdentityAssignment {
                nodeId: "capacity-peer".into(), roleId: role.into(),
            }).unwrap();
            let state = runtime.coreNodeRouteState().unwrap();
            let candidate = state.nodes.iter().find(|node| node.nodeId == "capacity-peer").unwrap();
            assert!(candidate.reachable);
            assert_eq!(candidate.canExecute, expected);
            if !expected {
                let service = RuntimeRemoteLinkService::newWithRouter((*router.localCore).clone(), router.clone());
                let before = router.bindingStore.binding("capacity-chat").unwrap();
                let context = operit_tools::runtime_support::CoreRouteResumeContext {
                    runtimeChatHistory: Vec::new(), workspacePath: None,
                    promptFunctionType: operit_model::PromptFunctionType::PromptFunctionType::CHAT,
                    enableThinking: false, participantId: String::new(), extensionOwner: String::new(),
                    proxySenderName: None,
                    notifyReplyOverride: None, chatProviderIdOverride: None, chatModelIdOverride: None,
                    turnOptions: Default::default(),
                };
                let error = service.requestChangeRoute("capacity-chat".into(), "capacity-peer".into(), context)
                    .await.unwrap_err();
                assert!(error.contains("cannot host Core execution"), "{error}");
                let error = service.changeChatExecutionDevice("capacity-chat".into(), "capacity-peer".into())
                    .await.unwrap_err();
                assert!(error.contains("cannot host Core execution"), "{error}");
                assert_eq!(router.bindingStore.binding("capacity-chat").unwrap(), before);
            }
        }
        link.close();
    }

    fn grantTestReplicaRole(control: &NetworkControlStore, node: &str) {
        control.defineRole(operit_store::NetworkControlStore::NetworkControlRole {
            roleId: "replica".into(), displayName: "Test replica".into(),
            capabilities: BTreeSet::from(["storage.provide".into()]),
        }).unwrap();
        control.setIdentity(operit_store::NetworkControlStore::NetworkControlIdentityAssignment {
            nodeId: node.into(), roleId: "replica".into(),
        }).unwrap();
    }

    /// Verifies built-in storage roles authorize both replication endpoints without custom grants.
    #[tokio::test]
    async fn admin_user_and_relay_roles_provide_space_storage() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let router = testCoreNodeRouter("role-local", "role-peer", "role-binding");
        for role in ["admin", "user", "relay"] {
            router.networkControlStore.setIdentity(operit_store::NetworkControlStore::NetworkControlIdentityAssignment {
                nodeId: "role-peer".into(), roleId: role.into(),
            }).unwrap();
            assert!(router.requirePeerStorageProviders("role-local", "role-peer").is_ok(), "{role}");
            assert!(router.requirePeerStorageProviders("role-peer", "role-local").is_ok(), "{role}");
        }
    }

    /// Verifies edge roles cannot replicate data and returning to the user role restores storage.
    #[tokio::test]
    async fn non_storage_members_cannot_enter_replication_or_blob_receivers() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let mut router = testCoreNodeRouter("storage-local", "storage-peer", "storage-binding");
        router.installNodeServices(NodeServices::new(TestPeerService::new(
            "storage-local".into(), "storage-peer".into(), Arc::new(TestClientEndpoint),
        ))).unwrap();
        let request = RoutedCoreRequest {
            spaceId: router.spaceStore.space().unwrap().spaceId,
            originNodeId: "storage-peer".into(), targetNodeId: "storage-local".into(),
            ttl: 0, routeKind: RoutedCoreRequestKind::Target,
            payload: PeerSyncMethod::SyncClock.request("storage-denied".into(), CoreValue::Null),
        };
        let before = router.localCore.runtimeStorageHost().list("runtime/").unwrap();
        for method in [PeerSyncMethod::SyncClock, PeerSyncMethod::SyncOperationsSince,
            PeerSyncMethod::SyncApplyOperations, PeerSyncMethod::SyncBlobExists, PeerSyncMethod::SyncReadBlobChunk,
            PeerSyncMethod::SyncRequest, PeerSyncMethod::SyncProgress] {
            let mut call = request.clone();
            call.payload = method.request("storage-denied".into(),
                operit_link::toCoreValue(serde_json::json!({"operations":[]})).unwrap());
            assert_eq!(router.routedCall("storage-peer".into(), call).await.result.unwrap_err().code,
                "SPACE_STORAGE_PERMISSION_DENIED");
        }
        let push = RoutedCoreRequest { spaceId: request.spaceId.clone(), originNodeId: request.originNodeId.clone(),
            targetNodeId: request.targetNodeId.clone(), ttl: 0, routeKind: RoutedCoreRequestKind::Target,
            payload: CorePushRequest::new("blob-denied", NODE_SYNC_TARGET, "syncReceiveBlob") };
        let error = match router.routedOpenPush("storage-peer".into(), push).await {
            Ok(_) => panic!("non-storage member must not open a blob receiver"), Err(error) => error,
        };
        assert_eq!(error.code, "SPACE_STORAGE_PERMISSION_DENIED");
        let after = router.localCore.runtimeStorageHost().list("runtime/").unwrap();
        assert_eq!(before.iter().map(|entry| (&entry.path, entry.size)).collect::<Vec<_>>(),
            after.iter().map(|entry| (&entry.path, entry.size)).collect::<Vec<_>>());
        // Same-space authority exchange is independent of a storage identity.
        let mut control = request.clone();
        control.payload = CoreCallRequest::new("control-allowed", crate::NodeSpaceService::NODE_SPACE_CONTROL_TARGET,
            "exchange", operit_link::toCoreValue(Vec::<operit_store::SyncOperationStore::SyncOperation>::new()).unwrap());
        assert!(router.routedCall("storage-peer".into(), control).await.result.is_ok());
        grantTestReplicaRole(&router.networkControlStore, "storage-peer");
        assert!(router.requirePeerStorageProviders("storage-peer", "storage-local").is_ok());
        router.networkControlStore.clearIdentity("storage-peer".into()).unwrap();
        assert!(router.requirePeerStorageProviders("storage-peer", "storage-local").is_ok());
        router.networkControlStore.setIdentity(operit_store::NetworkControlStore::NetworkControlIdentityAssignment {
            nodeId: "storage-peer".into(), roleId: "edge".into(),
        }).unwrap();
        assert_eq!(router.routedCall("storage-peer".into(), request).await.result.unwrap_err().code,
            "SPACE_STORAGE_PERMISSION_DENIED");
    }

    struct CountingSyncPush(Arc<AtomicUsize>);
    #[async_trait]
    impl CoreLinkPushSession for CountingSyncPush {
        async fn send(&mut self, _value: CoreValue) -> Result<(), CoreLinkError> {
            self.0.fetch_add(1, Ordering::SeqCst); Ok(())
        }
        async fn close(self: Box<Self>) -> Result<(), CoreLinkError> {
            self.0.fetch_add(1, Ordering::SeqCst); Ok(())
        }
    }

    /// Verifies assigning an edge role stops an open blob stream before another write or commit.
    #[tokio::test]
    async fn storage_revocation_stops_an_already_open_blob_stream_before_commit() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let router = testCoreNodeRouter("stream-local", "stream-peer", "stream-binding");
        grantTestReplicaRole(&router.networkControlStore, "stream-peer");
        let count = Arc::new(AtomicUsize::new(0));
        let mut stream = router.guardPeerSyncPush("stream-peer".into(), "stream-local".into(),
            router.spaceStore.space().unwrap().spaceId, Box::new(CountingSyncPush(count.clone())));
        stream.send(CoreValue::Null).await.unwrap();
        router.networkControlStore.setIdentity(operit_store::NetworkControlStore::NetworkControlIdentityAssignment {
            nodeId: "stream-peer".into(), roleId: "edge".into(),
        }).unwrap();
        assert_eq!(stream.send(CoreValue::Null).await.unwrap_err().code, "SPACE_STORAGE_PERMISSION_DENIED");
        assert_eq!(stream.close().await.unwrap_err().code, "SPACE_STORAGE_PERMISSION_DENIED");
        assert_eq!(count.load(Ordering::SeqCst), 1, "no chunk or final commit reaches persistence after revocation");
    }

    #[tokio::test]
    async fn storage_stream_checks_current_space_and_profile_after_open() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        for leave in [false, true] {
            let router = testCoreNodeRouter("stream-local", "stream-peer", "stream-binding");
            grantTestReplicaRole(&router.networkControlStore, "stream-peer");
            let count = Arc::new(AtomicUsize::new(0));
            let mut stream = router.guardPeerSyncPush("stream-peer".into(), "stream-local".into(),
                router.spaceStore.space().unwrap().spaceId, Box::new(CountingSyncPush(count.clone())));
            stream.send(CoreValue::Null).await.unwrap();
            if leave {
                router.spaceStore.leave().unwrap();
            } else {
                let mut profile = router.spaceStore.deviceProfile("stream-peer").unwrap().unwrap();
                profile.coreVersion = None;
                profile.updatedAt += 1;
                router.spaceStore.importDeviceProfiles(vec![profile]).unwrap();
            }
            assert_eq!(stream.send(CoreValue::Null).await.unwrap_err().code, "SPACE_STORAGE_PERMISSION_DENIED");
            assert_eq!(stream.close().await.unwrap_err().code, "SPACE_STORAGE_PERMISSION_DENIED");
            assert_eq!(count.load(Ordering::SeqCst), 1);
        }
    }

    #[tokio::test]
    async fn shared_control_snapshot_releases_model_lock_before_callback() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let router = testCoreNodeRouter("snapshot-local", "snapshot-peer", "snapshot-binding");
        grantTestReplicaRole(&router.networkControlStore, "snapshot-peer");
        router.networkControlStore.withCurrentSpaceState(|space, state| {
            assert_eq!(space.spaceId, state.spaceId);
            assert!(state.nodeHasCapability("snapshot-peer", "storage.provide", None).unwrap());
            router.networkControlStore.setIdentity(operit_store::NetworkControlStore::NetworkControlIdentityAssignment {
                nodeId: "snapshot-peer".into(), roleId: "edge".into(),
            }).unwrap();
            assert!(state.nodeHasCapability("snapshot-peer", "storage.provide", None).unwrap());
            assert!(!router.networkControlStore.nodeHasCapability("snapshot-peer", "storage.provide", None).unwrap());
        }).unwrap();
    }

    #[tokio::test]
    async fn persistence_worker_skips_non_storage_members_and_endpoint_engines() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let router = testCoreNodeRouter("worker-local", "worker-peer", "worker-binding");
        let endpoint = TestRoutedCallEndpoint::newPolicyOnly();
        let link = installTestPeer(&router, "worker-peer".into(), endpoint.clone()).unwrap();
        let worker = crate::SpacePersistenceSyncService::SpacePersistenceSyncService::new(
            router.localCore.clone(), router.clone(), router.spaceStore.clone(),
        );
        let syncStore = operit_store::SyncOperationStore::SyncOperationStore::new(
            router.localCore.runtimeStorageHost(), operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH);
        let before = syncStore.localClock().unwrap();
        assert!(!worker.storageReplicationAllowed("worker-peer").unwrap());
        worker.synchronizeReachablePeer("worker-peer".into(), 512).await.unwrap();
        assert_eq!(endpoint.callCount.load(Ordering::SeqCst), 2);
        assert_eq!(syncStore.localClock().unwrap(), before);
        grantTestReplicaRole(&router.networkControlStore, "worker-peer");
        assert!(router.requirePeerStorageProviders("worker-local", "worker-peer").is_ok());
        let mut profile = router.spaceStore.deviceProfiles().unwrap().remove("worker-peer").unwrap();
        profile.coreVersion = None; profile.updatedAt += 1;
        router.spaceStore.importDeviceProfiles(vec![profile.clone()]).unwrap();
        let before = syncStore.localClock().unwrap();
        // A lightweight endpoint has no Core store even with a broad user role.
        assert!(!worker.storageReplicationAllowed("worker-peer").unwrap());
        worker.synchronizeReachablePeer("worker-peer".into(), 512).await.unwrap();
        assert_eq!(endpoint.methodNames(), vec!["exchange", "exchangePreferences", "exchange", "exchangePreferences"]);
        assert_eq!(syncStore.localClock().unwrap(), before,
            "skipped initial sync must not reset/advance replication clocks");
        profile.coreVersion = Some("test-core-version".into()); profile.updatedAt += 1;
        router.spaceStore.importDeviceProfiles(vec![profile]).unwrap();
        assert!(worker.storageReplicationAllowed("worker-peer").unwrap());
        link.close();
    }

    /// Checks that storage authorization changes without resetting an existing operation clock.
    #[tokio::test]
    async fn storage_grant_preserves_existing_replication_clock() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let router = testCoreNodeRouter("grant-local", "grant-peer", "grant-binding");
        let worker = crate::SpacePersistenceSyncService::SpacePersistenceSyncService::new(
            router.localCore.clone(),
            router.clone(),
            router.spaceStore.clone(),
        );
        let before = router
            .localCore
            .runtimeStorageHost()
            .readBytes("runtime/sync/clocks.json")
            .unwrap();
        assert!(!worker.storageReplicationAllowed("grant-peer").unwrap());
        grantTestReplicaRole(&router.networkControlStore, "grant-peer");
        let afterGrant = router
            .localCore
            .runtimeStorageHost()
            .readBytes("runtime/sync/clocks.json")
            .unwrap();
        let beforeClock: operit_store::SyncOperationStore::SyncClock =
            serde_json::from_slice(&before).unwrap();
        let afterClock: operit_store::SyncOperationStore::SyncClock =
            serde_json::from_slice(&afterGrant).unwrap();
        // Role definition and assignment are two new authoritative commands.
        let mut expected = beforeClock.clone();
        expected.setSequence("grant-local", beforeClock.sequenceFor("grant-local") + 2);
        assert_eq!(afterClock, expected);
        assert!(worker.storageReplicationAllowed("grant-peer").unwrap());
        assert_eq!(
            router
                .localCore
                .runtimeStorageHost()
                .readBytes("runtime/sync/clocks.json")
                .unwrap(),
            afterGrant
        );
    }

    /// Creates one real router with synthetic local runtime and in-memory route state.
    #[allow(non_snake_case)]
    fn testCoreNodeRouter(
        localNodeId: &str,
        targetNodeId: &str,
        bindingKey: &str,
    ) -> CoreNodeRouter {
        let storage: Arc<dyn RuntimeStorageHost> = Arc::new(TestRuntimeStorageHost::default());
        CoreNodeIdentityStore::new(storage.clone())
            .writeNodeId(localNodeId.to_string())
            .expect("test node identity must be writable");
        let spaceStore = CoreSpaceStore::new(storage.clone());
        let localSpace = spaceStore
            .initializeNamed("route-test-space".to_string())
            .expect("test space must initialize");
        let networkControlStore = NetworkControlStore::new(storage.clone()).unwrap();
        spaceStore.writeLocalDeviceProfile("Test".into(), "test".into(), "core".into(), "1".into(), None).unwrap();
        networkControlStore.initializeCurrentSpace().unwrap();
        let joinedSpace = CoreSpace {
            spaceId: localSpace.spaceId.clone(),
            spaceName: localSpace.spaceName.clone(),
            spaceRevision: localSpace.spaceRevision + 1,
            members: vec![localNodeId.to_string(), targetNodeId.to_string()],
        };
        spaceStore
            .adopt(joinedSpace)
            .expect("test space must contain the route target");
        spaceStore
            .setDirectPeers(vec![targetNodeId.to_string()])
            .expect("test space topology must contain the direct peer");
        let networkControlStore = NetworkControlStore::new(storage.clone())
            .expect("test network control store must initialize");
        spaceStore.admitRemoteMember(targetNodeId.into(), "Target".into(), "test".into(), "core".into(), "1".into()).unwrap();
        networkControlStore.admitMember(targetNodeId.to_string()).unwrap();
        networkControlStore.setIdentity(operit_store::NetworkControlStore::NetworkControlIdentityAssignment {
            nodeId: targetNodeId.to_string(), roleId: "edge".into(),
        }).unwrap();
        let bindingStore: Arc<dyn CoreNodeBindingRuntime> = Arc::new(TestBindingRuntime::new(
            bindingKey,
            targetNodeId.to_string(),
        ));
        CoreNodeRouter {
            watches: Default::default(),
            receipts: Default::default(),
            deviceToolService: Arc::new(std::sync::OnceLock::new()),
            peerServices: Arc::new(OnceLock::new()),
            localCore: Arc::new(testLocalRuntime(storage)),
            bindingStore,
            localNodeId: localNodeId.to_string(),
            spaceStore,
            networkControlStore,
        }
    }

    #[tokio::test]
    async fn peer_cannot_use_local_a2a_application_or_device_tools() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let mut router = testCoreNodeRouter("owner", "peer", "a2a-guard");
        let space = router.spaceStore.space().unwrap().spaceId;
        let service = Arc::new(RecordingDeviceToolService::default());
        router.bindDeviceToolService(service.clone()).unwrap();
        for method in ["getA2AConfig", "importA2AConfig", "discoverA2AAgent",
            "setA2AEnabled", "deleteA2A", "invokeA2A"]
        {
            let request = RoutedCoreRequest {
                spaceId: space.clone(), originNodeId: "peer".into(), targetNodeId: "owner".into(),
                ttl: 2, routeKind: RoutedCoreRequestKind::Target,
                payload: CoreCallRequest::new("a2a", "core/application", method, CoreValue::Null),
            };
            let result = router.routedCall("peer".into(), request).await;
            assert_eq!(result.result.unwrap_err().code, "ROUTE_PERMISSION_DENIED");
        }
        let request = CoreWatchRequest::new("a2a", DEVICE_TOOL_TARGET, "execute",
            operit_link::toCoreValue(serde_json::json!({
                "tool_type":"a2a.notes", "tool_name":"send_message", "parameters":{"message":"test"}
            })).unwrap());
        let inbound = RoutedCoreRequest {
            spaceId: space, originNodeId: "peer".into(), targetNodeId: "owner".into(),
            ttl: 2, routeKind: RoutedCoreRequestKind::Target, payload: request.clone(),
        };
        let rejected = router.routedWatch("peer".into(), inbound).await;
        assert_eq!(rejected.err().unwrap().code, "ROUTE_PERMISSION_DENIED");
        assert!(service.requests.lock().unwrap().is_empty());
        // Same target, but an explicit local call still reaches the injected recording service.
        drop(CoreLinkSharedClient::watch(&router, request.clone()).await.unwrap());
        assert_eq!(*service.requests.lock().unwrap(), vec![("owner".to_owned(), request)]);
    }

    #[test]
    fn shared_peer_methods_keep_non_a2a_targets_available() {
        let check = |target: &str, method: &str, args: serde_json::Value| {
            let args = operit_link::toCoreValue(args).unwrap().freeze().unwrap();
            CoreNodeRouter::require_peer_application_call(&CoreCallRequest::new("shared", target, method, args))
        };
        for (package, denied) in [("a2a.notes", true), ("notes", false)] {
            let invoke = serde_json::json!({"tool":{"name":"package_proxy","parameters":[
                {"name":"tool_name","value":format!("{package}:send_message")},
                {"name":"params","value":"{}"}
            ]}});
            for result in [
                check("core/application.aiToolHandler", "executeTool", invoke),
                check("core/application.packageManager", "disablePackage", serde_json::json!({"packageName":package})),
                check("core/application", "setExtensionScope", serde_json::json!({"kind":"package","id":package})),
            ] {
                if denied {
                    assert_eq!(result.unwrap_err().code, "ROUTE_PERMISSION_DENIED");
                } else {
                    result.unwrap();
                }
            }
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn edge_binding_ingress_resolves_to_existing_space_route() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let mut router = testCoreNodeRouter("edge-ingress-core", "edge-executor", "edge-chat");
        router.spaceStore.admitRemoteMember(
            "edge-client".into(), "Edge".into(), "test".into(), "edge".into(), "1".into(),
        ).unwrap();
        router.networkControlStore.admitMember("edge-client".into()).unwrap();
        router.networkControlStore.setIdentity(operit_store::NetworkControlStore::NetworkControlIdentityAssignment {
            nodeId: "edge-client".into(), roleId: "relay".into(),
        }).unwrap();
        assert!(!router.networkControlStore.nodeHasCapability("edge-client", "runtime.execute", None).unwrap());
        let target = TestRoutedCallEndpoint::new();
        let link = installTestPeer(&router, "edge-executor".into(), target.clone()).unwrap();
        let request = RoutedCoreRequest {
            spaceId: router.spaceStore.space().unwrap().spaceId,
            originNodeId: "edge-client".into(),
            targetNodeId: router.localNodeId(),
            ttl: 3,
            routeKind: RoutedCoreRequestKind::SpaceBinding,
            payload: CoreCallRequest::new("edge-send", CORE_INTERNAL_TARGET,
                "sendUserMessage", CoreValue::Map(BTreeMap::from([
                    ("chatIdOverride".into(), CoreValue::String("edge-chat".into())),
                ]))),
        };
        let response = router.routedCall("edge-client".into(), request.clone()).await;
        assert!(response.result.is_ok(), "{:?}", response.result);
        assert_eq!(target.callCount.load(Ordering::SeqCst), 1);
        // Resetting the identity retains ordinary member access to the
        // existing chat Binding; execution capacity is checked when selecting it.
        router
            .networkControlStore
            .clearIdentity("edge-executor".into())
            .unwrap();
        let retried = router.routedCall("edge-client".into(), request).await;
        assert!(retried.result.is_ok(), "{:?}", retried.result);
        assert_eq!(target.callCount.load(Ordering::SeqCst), 2);
        link.close();
    }



    /// Creates one router inside an explicit two-node Space projection.
    #[allow(non_snake_case)]
    fn testCoreNodeRouterInJoinedSpace(
        localNodeId: &str,
        peerNodeId: &str,
        bindingKey: &str,
        bindingNodeId: &str,
        joinedSpace: CoreSpace,
    ) -> (CoreNodeRouter, Arc<tokio::sync::Mutex<ChatRuntimeHolder>>) {
        let (router, holder, _) = testCoreNodeRouterInJoinedSpaceWithBindingRuntime(
            localNodeId,
            peerNodeId,
            bindingKey,
            bindingNodeId,
            joinedSpace,
        );
        (router, holder)
    }

    /// Creates one router in an explicit Space and returns its mutable test Binding runtime.
    #[allow(non_snake_case)]
    fn testCoreNodeRouterInJoinedSpaceWithBindingRuntime(
        localNodeId: &str,
        peerNodeId: &str,
        bindingKey: &str,
        bindingNodeId: &str,
        joinedSpace: CoreSpace,
    ) -> (
        CoreNodeRouter,
        Arc<tokio::sync::Mutex<ChatRuntimeHolder>>,
        Arc<TestBindingRuntime>,
    ) {
        let storage: Arc<dyn RuntimeStorageHost> = Arc::new(TestRuntimeStorageHost::default());
        CoreNodeIdentityStore::new(storage.clone())
            .writeNodeId(localNodeId.to_string())
            .expect("test node identity must be writable");
        let spaceStore = CoreSpaceStore::new(storage.clone());
        let mut singleton = joinedSpace.clone();
        singleton.members = vec![localNodeId.to_string()];
        spaceStore.adopt(singleton).unwrap();
        spaceStore.writeLocalDeviceProfile("Test".into(), "test".into(), "core".into(), "1".into(), None).unwrap();
        let networkControlStore = NetworkControlStore::new(storage.clone()).unwrap();
        networkControlStore.initializeCurrentSpace().unwrap();
        let members = joinedSpace.members.clone();
        spaceStore
            .adopt(joinedSpace)
            .expect("test joined Space must be adopted");
        for member in members.into_iter().filter(|member| member != localNodeId) {
            spaceStore.admitRemoteMember(member.clone(), "Target".into(), "test".into(), "core".into(), "1".into()).unwrap();
            networkControlStore.admitMember(member.clone()).unwrap();
            networkControlStore.setIdentity(operit_store::NetworkControlStore::NetworkControlIdentityAssignment {
                nodeId: member.clone(),
                roleId: if member == bindingNodeId { "edge".into() } else { "user".into() },
            }).unwrap();
        }
        spaceStore
            .setDirectPeers(vec![peerNodeId.to_string()])
            .expect("test joined Space topology must contain the direct peer");
        let networkControlStore = NetworkControlStore::new(storage.clone())
            .expect("test network control store must initialize");
        let (localRuntime, holder) = testLocalRuntimeWithHolder(storage);
        let bindingStore = Arc::new(TestBindingRuntime::new(
            bindingKey,
            bindingNodeId.to_string(),
        ));
        let bindingRuntime: Arc<dyn CoreNodeBindingRuntime> = bindingStore.clone();
        (
            CoreNodeRouter {
                watches: Default::default(),
                receipts: Default::default(),
                deviceToolService: Arc::new(std::sync::OnceLock::new()),
                peerServices: Arc::new(OnceLock::new()),
                localCore: Arc::new(localRuntime),
                bindingStore: bindingRuntime,
                localNodeId: localNodeId.to_string(),
                spaceStore,
                networkControlStore,
            },
            holder,
            bindingStore,
        )
    }

    /// Creates one real router whose Binding store has no record for the exercised chat.
    #[allow(non_snake_case)]
    fn testCoreNodeRouterWithoutBinding(localNodeId: &str) -> CoreNodeRouter {
        let storage: Arc<dyn RuntimeStorageHost> = Arc::new(TestRuntimeStorageHost::default());
        CoreNodeIdentityStore::new(storage.clone())
            .writeNodeId(localNodeId.to_string())
            .expect("test node identity must be writable");
        CoreNodeRouter::new(testLocalRuntime(storage)).unwrap()
    }

    /// Returns the sender feeding the long-lived local Tokio executor used by host tasks.
    #[allow(non_snake_case)]
    fn testHostAsyncTaskSender() -> &'static tokio::sync::mpsc::UnboundedSender<HostRuntimeAsyncTask>
    {
        static SENDER: OnceLock<tokio::sync::mpsc::UnboundedSender<HostRuntimeAsyncTask>> =
            OnceLock::new();
        SENDER.get_or_init(|| {
            let (sender, mut receiver) =
                tokio::sync::mpsc::unbounded_channel::<HostRuntimeAsyncTask>();
            std::thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("create CoreNode route test runtime failed");
                let local = tokio::task::LocalSet::new();
                local.block_on(&runtime, async move {
                    while let Some(task) = receiver.recv().await {
                        tokio::task::spawn_local(task());
                    }
                });
            });
            sender
        })
    }

    /// Schedules test host tasks on native threads and one long-lived local Tokio executor.
    #[derive(Clone, Copy, Debug, Default)]
    struct TestHostRuntimeTaskScheduler;

    impl HostRuntimeTaskSchedulerHost for TestHostRuntimeTaskScheduler {
        /// Reads the test Host's process-local monotonic timer clock.
        fn monotonicTimeMillis(&self) -> HostResult<u64> {
            static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
            Ok(START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64)
        }


        /// Starts one synchronous test task on a native thread.
        fn scheduleHostRuntimeTask(
            &self,
            _taskName: &str,
            task: HostRuntimeTask,
        ) -> HostResult<()> {
            std::thread::spawn(task);
            Ok(())
        }

        /// Starts one asynchronous test task on the shared local Tokio executor.
        fn scheduleHostRuntimeAsyncTask(
            &self,
            _taskName: &str,
            task: HostRuntimeAsyncTask,
        ) -> HostResult<()> {
            testHostAsyncTaskSender()
                .send(task)
                .map_err(|error| operit_host_api::HostError::new(error.to_string()))
        }

        /// Executes cooperative work on the host-owned asynchronous executor.
        fn scheduleHostRuntimeCooperativeAsyncTask(
            &self,
            _taskName: &str,
            task: HostRuntimeAsyncTask,
        ) -> HostResult<()> {
            testHostAsyncTaskSender()
                .send(task)
                .map_err(|error| operit_host_api::HostError::new(error.to_string()))
        }

        /// Starts one delayed synchronous test task on a native thread.
        fn scheduleDelayedHostRuntimeTask(
            &self,
            _taskName: &str,
            delayMs: u64,
            task: HostRuntimeTask,
        ) -> HostResult<()> {
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(delayMs));
                task();
            });
            Ok(())
        }

        /// Waits for one host delay on the active Tokio timer.
        fn waitForHostRuntimeDelay(&self, delayMs: u64) -> operit_host_api::HostRuntimeTurnFuture {
            Box::pin(async move {
                tokio::time::sleep(Duration::from_millis(delayMs)).await;
                Ok(())
            })
        }
    }

    /// Installs the process-wide host scheduler used by PeerLink and route stream tasks.
    #[allow(non_snake_case)]
    fn installTestRuntimeScheduler() {
        static INIT: Once = Once::new();
        INIT.call_once(|| {
            setDefaultHostRuntimeTaskSchedulerHost(Arc::new(TestHostRuntimeTaskScheduler));
        });
    }

    /// Returns the process-wide guard for tests that replace global host runtime state.
    #[allow(non_snake_case)]
    fn routeTestGlobalLock() -> &'static tokio::sync::Mutex<()> {
        static LOCK: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
        LOCK.get_or_init(|| tokio::sync::Mutex::new(()))
    }

    /// Clears the installed route runtime when an annotation-wrapper test exits.
    struct InstalledCoreRouteRuntimeGuard;

    impl Drop for InstalledCoreRouteRuntimeGuard {
        /// Removes the process-wide route runtime installed by one test.
        fn drop(&mut self) {
            operit_link::clearCoreRouteRuntime();
        }
    }

    /// Installs one route runtime and returns a guard that clears it after the test.
    #[allow(non_snake_case)]
    fn installTestCoreRouteRuntime(
        runtime: Arc<dyn CoreRouteRuntime>,
    ) -> InstalledCoreRouteRuntimeGuard {
        operit_link::installCoreRouteRuntime(runtime);
        InstalledCoreRouteRuntimeGuard
    }

    /// Carries the chat message shape needed by routed message Flow tests.
    #[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
    struct RoutedChatMessage {
        text: String,
        contentStream: Option<CoreStream<String>>,
    }

    /// Exposes a SpaceRoute endpoint with a real Flow encoder and stream pool.
    struct TestSpaceEndpoint {
        messages: MutableStateFlow<Vec<RoutedChatMessage>>,
        streamPool: Arc<CoreStreamPool>,
        embeddedStreamOpened: AtomicBool,
        chatFlowOpened: AtomicBool,
    }

    impl TestSpaceEndpoint {
        /// Creates an empty test Space endpoint.
        fn new() -> Arc<Self> {
            Arc::new(Self {
                messages: mutableStateFlow(Vec::new()),
                streamPool: Arc::new(CoreStreamPool::new()),
                embeddedStreamOpened: AtomicBool::new(false),
                chatFlowOpened: AtomicBool::new(false),
            })
        }

        /// Publishes one chat message containing a live embedded response stream.
        #[allow(non_snake_case)]
        fn publishMessageWithStream(&self, streamId: &str, text: &str) {
            let source = testTextStreamSource(text.to_string());
            self.messages.set_value(vec![RoutedChatMessage {
                text: text.to_string(),
                contentStream: Some(CoreStream::fromSourceWithId(streamId.to_string(), source)),
            }]);
        }

        /// Creates the attachment adopter used by the Space Flow encoder.
        #[allow(non_snake_case)]
        fn streamAttachmentAdopter(
            &self,
        ) -> Arc<dyn Fn(Vec<operit_link::CoreStreamAttachment>) + Send + Sync> {
            let streamPool = self.streamPool.clone();
            Arc::new(move |attachments| {
                streamPool.adoptAll(attachments);
            })
        }

        /// Opens the routed chat message Flow through the same encoder used by SpaceRuntime.
        #[allow(non_snake_case)]
        fn openChatMessagesFlow(
            &self,
            request: CoreWatchRequest,
        ) -> Result<CoreEventStream, CoreLinkError> {
            self.chatFlowOpened.store(true, Ordering::SeqCst);
            operit_rslink_runtime::core_state_flow_event_stream(
                self.messages.asStateFlow(),
                request,
                self.streamAttachmentAdopter(),
            )
        }

        /// Opens an embedded stream from the endpoint-owned stream pool.
        #[allow(non_snake_case)]
        fn openEmbeddedStream(
            &self,
            request: CoreWatchRequest,
        ) -> Result<CoreEventStream, CoreLinkError> {
            self.embeddedStreamOpened.store(true, Ordering::SeqCst);
            self.streamPool.openCoreStreamWatch(request)
        }
    }

    /// Captures annotation-routed calls without running any chat business logic.
    struct TestRoutedCallEndpoint {
        callCount: AtomicUsize,
        methods: StdMutex<Vec<String>>,
        policyOnly: bool,
    }

    impl TestRoutedCallEndpoint {
        /// Creates an endpoint that accepts SpaceRoute calls and records their method names.
        fn new() -> Arc<Self> {
            Arc::new(Self {
                callCount: AtomicUsize::new(0),
                methods: StdMutex::new(Vec::new()),
                policyOnly: false,
            })
        }

        fn newPolicyOnly() -> Arc<Self> {
            Arc::new(Self { callCount: AtomicUsize::new(0), methods: StdMutex::new(Vec::new()), policyOnly: true })
        }

        /// Returns every routed method name received by this endpoint.
        fn methodNames(&self) -> Vec<String> {
            self.methods
                .lock()
                .expect("test routed call methods mutex must not be poisoned")
                .clone()
        }
    }

    /// Exposes a real Space runtime backed by ChatRuntimeHolder and ChatServiceCore.
    struct TestRealChatSpaceEndpoint {
        holder: Arc<tokio::sync::Mutex<ChatRuntimeHolder>>,
        spaceRuntime: Arc<SpaceRuntime>,
        embeddedStreamOpened: AtomicBool,
    }

    impl TestRealChatSpaceEndpoint {
        /// Creates a Space endpoint that dispatches through generated ChatServiceCore routes.
        fn new() -> Arc<Self> {
            let holder = Arc::new(tokio::sync::Mutex::new(ChatRuntimeHolder::new(testFileSystem(), operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost())));
            let spaceRuntime = Arc::new(SpaceRuntime::new(holder.clone()));
            Arc::new(Self {
                holder,
                spaceRuntime,
                embeddedStreamOpened: AtomicBool::new(false),
            })
        }

        /// Publishes one real chat message containing a live Markdown content stream.
        #[allow(non_snake_case)]
        async fn publishChatMessageWithStream(&self, chatId: &str, streamId: &str, text: &str) {
            let source = testMarkdownStreamSource(chatId.to_string(), text.to_string());
            let mut message = ChatMessage::new("ai".to_string());
            message.contentStream =
                Some(CoreStream::fromSourceWithId(streamId.to_string(), source));
            let mut holder = self.holder.lock().await;
            holder
                .getCore(ChatRuntimeSlot::MAIN)
                .chatHistoryDelegate
                .publishChatMessage(chatId, message);
        }

        /// Publishes one real chat message whose stream receives chunks after clients subscribe.
        #[allow(non_snake_case)]
        async fn publishLiveChatMessageStream(
            &self,
            chatId: &str,
            streamId: &str,
        ) -> SharedAiResponseStream {
            let responseStream = SharedAiResponseStream::new();
            let source = coreResponseStreamSource(responseStream.clone(), streamId.to_string(), None);
            let mut message = ChatMessage::new("ai".to_string());
            message.contentStream =
                Some(CoreStream::fromSourceWithId(streamId.to_string(), source));
            let mut holder = self.holder.lock().await;
            holder
                .getCore(ChatRuntimeSlot::MAIN)
                .chatHistoryDelegate
                .publishChatMessage(chatId, message);
            responseStream
        }
    }

    #[async_trait]
    impl TestRouteTarget for TestRealChatSpaceEndpoint {








        /// Rejects routed calls because this test exercises routed Flow watches.
        #[allow(non_snake_case)]
        async fn routedCall(
            &self,
            _previousNodeId: String,
            request: RoutedCoreRequest<CoreCallRequest>,
        ) -> CoreCallResponse {
            CoreCallResponse::err(
                request.payload.requestId,
                CoreLinkError::new(
                    "UNEXPECTED_TEST_CALL",
                    "routed call is not part of this test",
                ),
            )
        }

        /// Rejects routed snapshots because this test opens streaming watches.
        #[allow(non_snake_case)]
        async fn routedWatchSnapshot(
            &self,
            _previousNodeId: String,
            request: RoutedCoreRequest<CoreWatchRequest>,
        ) -> Result<CoreEvent, CoreLinkError> {
            Err(CoreLinkError::watchNotFound(&request.payload.registryKey()))
        }

        /// Dispatches one routed watch through the real SpaceRuntime.
        #[allow(non_snake_case)]
        async fn routedWatch(
            &self,
            _previousNodeId: String,
            request: RoutedCoreRequest<CoreWatchRequest>,
        ) -> Result<CoreEventStream, CoreLinkError> {
            assert!(matches!(request.routeKind, RoutedCoreRequestKind::BindingWatch { .. }));
            let payload = request.payload;
            if payload.target == CORE_STREAM_TARGET {
                self.embeddedStreamOpened.store(true, Ordering::SeqCst);
            } else {
                assert_eq!(payload.target, CORE_INTERNAL_TARGET);
                assert_eq!(payload.propertyName, "chatMessagesFlow");
            }
            self.spaceRuntime.watch(payload).await
        }

        /// Rejects routed push streams because this test opens Flow watches.
        #[allow(non_snake_case)]
        async fn routedOpenPush(
            &self,
            _previousNodeId: String,
            request: RoutedCoreRequest<CorePushRequest>,
        ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
            Err(CoreLinkError::new(
                "UNEXPECTED_TEST_PUSH",
                format!(
                    "routed push is not part of this test: {}",
                    request.payload.methodName
                ),
            ))
        }
    }

    #[async_trait]
    impl TestRouteTarget for TestSpaceEndpoint {








        /// Rejects routed calls because the test exercises routed watches only.
        #[allow(non_snake_case)]
        async fn routedCall(
            &self,
            _previousNodeId: String,
            request: RoutedCoreRequest<CoreCallRequest>,
        ) -> CoreCallResponse {
            CoreCallResponse::err(
                request.payload.requestId,
                CoreLinkError::new(
                    "UNEXPECTED_TEST_CALL",
                    "routed call is not part of this test",
                ),
            )
        }

        /// Rejects routed snapshots because the test exercises streaming watches only.
        #[allow(non_snake_case)]
        async fn routedWatchSnapshot(
            &self,
            _previousNodeId: String,
            request: RoutedCoreRequest<CoreWatchRequest>,
        ) -> Result<CoreEvent, CoreLinkError> {
            Err(CoreLinkError::watchNotFound(&request.payload.registryKey()))
        }

        /// Opens one routed Space watch exactly as a target CoreNode would receive it.
        #[allow(non_snake_case)]
        async fn routedWatch(
            &self,
            _previousNodeId: String,
            request: RoutedCoreRequest<CoreWatchRequest>,
        ) -> Result<CoreEventStream, CoreLinkError> {
            assert!(matches!(request.routeKind, RoutedCoreRequestKind::SpaceRoute | RoutedCoreRequestKind::BindingWatch { .. }));
            let payload = request.payload;
            if payload.target == CORE_STREAM_TARGET {
                return self.openEmbeddedStream(payload);
            }
            assert_eq!(payload.target, CORE_INTERNAL_TARGET);
            assert_eq!(payload.propertyName, "chatMessagesFlow");
            self.openChatMessagesFlow(payload)
        }

        /// Rejects routed push streams because the test exercises routed watches only.
        #[allow(non_snake_case)]
        async fn routedOpenPush(
            &self,
            _previousNodeId: String,
            request: RoutedCoreRequest<CorePushRequest>,
        ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
            Err(CoreLinkError::new(
                "UNEXPECTED_TEST_PUSH",
                format!(
                    "routed push is not part of this test: {}",
                    request.payload.methodName
                ),
            ))
        }
    }

    #[async_trait]
    impl TestRouteTarget for TestRoutedCallEndpoint {








        /// Records one annotation-routed Space call and returns a unit response.
        #[allow(non_snake_case)]
        async fn routedCall(
            &self,
            _previousNodeId: String,
            request: RoutedCoreRequest<CoreCallRequest>,
        ) -> CoreCallResponse {
            if self.policyOnly {
                assert_eq!(request.routeKind, RoutedCoreRequestKind::Target);
                if request.payload.target == crate::NodeSpaceService::NODE_SPACE_TARGET {
                    assert_eq!(request.payload.methodName, "projectionProtocol");
                    let protocol = serde_json::json!({"protocol": crate::PeerProtocol::PeerProtocol::current(), "version":1,"nodeId":request.targetNodeId,
                        "endpoint":false,"authorityMode":"localReplay","maxMessageBytes":65536,
                        "snapshotPaging":false,"projectionReference":false});
                    return CoreCallResponse::ok(request.payload.requestId, operit_link::toCoreValue(protocol).unwrap());
                }
                assert_eq!(request.payload.target, crate::NodeSpaceService::NODE_SPACE_CONTROL_TARGET);
                assert!(matches!(request.payload.methodName.as_str(), "exchange" | "exchangePreferences"), "no business RPC is allowed");
                self.callCount.fetch_add(1, Ordering::SeqCst);
                let response = if request.payload.methodName == "exchangePreferences" { request.payload.args.clone() }
                    else { operit_link::toCoreValue(Vec::<operit_store::SyncOperationStore::SyncOperation>::new()).unwrap() };
                self.methods.lock().unwrap().push(request.payload.methodName);
                return CoreCallResponse::ok(request.payload.requestId, response);
            }
            assert_eq!(request.routeKind, RoutedCoreRequestKind::SpaceRoute);
            assert!(crate::generated_space_call_route(&request.payload).is_some());
            self.callCount.fetch_add(1, Ordering::SeqCst);
            self.methods
                .lock()
                .expect("test routed call methods mutex must not be poisoned")
                .push(request.payload.methodName.clone());
            CoreCallResponse::ok(request.payload.requestId, CoreValue::Null)
        }

        /// Rejects routed snapshots because this endpoint only accepts routed Space calls.
        #[allow(non_snake_case)]
        async fn routedWatchSnapshot(
            &self,
            _previousNodeId: String,
            request: RoutedCoreRequest<CoreWatchRequest>,
        ) -> Result<CoreEvent, CoreLinkError> {
            Err(CoreLinkError::watchNotFound(&request.payload.registryKey()))
        }

        /// Rejects routed watches because this endpoint only accepts routed Space calls.
        #[allow(non_snake_case)]
        async fn routedWatch(
            &self,
            _previousNodeId: String,
            request: RoutedCoreRequest<CoreWatchRequest>,
        ) -> Result<CoreEventStream, CoreLinkError> {
            assert_eq!(request.routeKind, RoutedCoreRequestKind::SpaceRoute);
            assert!(crate::generated_space_watch_route(&request.payload).is_some());
            Err(CoreLinkError::watchNotFound(&request.payload.registryKey()))
        }

        /// Rejects routed push streams because this endpoint only accepts routed Space calls.
        #[allow(non_snake_case)]
        async fn routedOpenPush(
            &self,
            _previousNodeId: String,
            request: RoutedCoreRequest<CorePushRequest>,
        ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
            assert_eq!(request.routeKind, RoutedCoreRequestKind::SpaceRoute);
            assert!(crate::generated_space_push_route(&request.payload).is_some());
            Err(CoreLinkError::new(
                "UNEXPECTED_TEST_PUSH",
                format!(
                    "routed push is not part of this route wrapper test: {}",
                    request.payload.methodName
                ),
            ))
        }
    }

    /// Exposes a real CoreNodeRouter as one PeerLink transport endpoint.
    struct TestCoreNodeRouterEndpoint {
        router: CoreNodeRouter,
    }

    impl TestCoreNodeRouterEndpoint {
        /// Creates a transport endpoint backed by one router clone.
        fn new(router: CoreNodeRouter) -> Arc<Self> {
            Arc::new(Self { router })
        }

        /// Runs one router operation on the host-owned local async executor.
        async fn run_on_router_executor<T>(
            &self,
            taskName: &'static str,
            operation: impl FnOnce(CoreNodeRouter) -> Pin<Box<dyn Future<Output = T> + 'static>>
                + Send
                + 'static,
        ) -> T
        where
            T: Send + 'static,
        {
            let router = self.router.clone();
            let (sender, receiver) = tokio::sync::oneshot::channel();
            HostRuntimeTaskSchedulerHost::scheduleHostRuntimeAsyncTask(
                defaultHostRuntimeTaskSchedulerHost().as_ref(),
                taskName,
                Box::new(move || {
                    Box::pin(async move {
                        let result = operation(router).await;
                        let _ = sender.send(result);
                    })
                }),
            )
            .expect("test router endpoint task must schedule");
            receiver
                .await
                .expect("test router endpoint task must return a result")
        }
    }

    #[async_trait]
    impl TestRouteTarget for TestCoreNodeRouterEndpoint {
        fn installServices(&self, services: NodeServices) -> Result<(), String> {
            self.router.installNodeServices(services)
        }









        /// Executes a routed Core call through the wrapped router.
        #[allow(non_snake_case)]
        async fn routedCall(
            &self,
            previousNodeId: String,
            request: RoutedCoreRequest<CoreCallRequest>,
        ) -> CoreCallResponse {
            self.run_on_router_executor("test-router-routed-call", move |mut router| {
                Box::pin(async move { router.routedCall(previousNodeId, request).await })
            })
            .await
        }

        /// Reads a routed watch snapshot through the wrapped router.
        #[allow(non_snake_case)]
        async fn routedWatchSnapshot(
            &self,
            previousNodeId: String,
            request: RoutedCoreRequest<CoreWatchRequest>,
        ) -> Result<CoreEvent, CoreLinkError> {
            self.run_on_router_executor("test-router-routed-watch-snapshot", move |mut router| {
                Box::pin(async move { router.routedWatchSnapshot(previousNodeId, request).await })
            })
            .await
        }

        /// Opens a routed watch through the wrapped router.
        #[allow(non_snake_case)]
        async fn routedWatch(
            &self,
            previousNodeId: String,
            request: RoutedCoreRequest<CoreWatchRequest>,
        ) -> Result<CoreEventStream, CoreLinkError> {
            self.run_on_router_executor("test-router-routed-watch", move |mut router| {
                Box::pin(async move { router.routedWatch(previousNodeId, request).await })
            })
            .await
        }

        /// Opens a routed push through the wrapped router.
        #[allow(non_snake_case)]
        async fn routedOpenPush(
            &self,
            previousNodeId: String,
            request: RoutedCoreRequest<CorePushRequest>,
        ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
            self.run_on_router_executor("test-router-routed-push", move |mut router| {
                Box::pin(async move { router.routedOpenPush(previousNodeId, request).await })
            })
            .await
        }
    }

    /// Provides an inert local endpoint for the requesting side of the PeerLink.
    struct TestClientEndpoint;

    #[async_trait]
    impl TestRouteTarget for TestClientEndpoint {








        /// Rejects routed calls because the client endpoint only receives peer events.
        #[allow(non_snake_case)]
        async fn routedCall(
            &self,
            _previousNodeId: String,
            request: RoutedCoreRequest<CoreCallRequest>,
        ) -> CoreCallResponse {
            CoreCallResponse::err(
                request.payload.requestId,
                CoreLinkError::new(
                    "UNEXPECTED_TEST_CALL",
                    "client routed call is not part of this test",
                ),
            )
        }

        /// Rejects routed snapshots because the client endpoint only receives peer events.
        #[allow(non_snake_case)]
        async fn routedWatchSnapshot(
            &self,
            _previousNodeId: String,
            request: RoutedCoreRequest<CoreWatchRequest>,
        ) -> Result<CoreEvent, CoreLinkError> {
            Err(CoreLinkError::watchNotFound(&request.payload.registryKey()))
        }

        /// Rejects routed watches because the client endpoint only receives peer events.
        #[allow(non_snake_case)]
        async fn routedWatch(
            &self,
            _previousNodeId: String,
            request: RoutedCoreRequest<CoreWatchRequest>,
        ) -> Result<CoreEventStream, CoreLinkError> {
            Err(CoreLinkError::watchNotFound(&request.payload.registryKey()))
        }

        /// Rejects routed push streams because the client endpoint only receives peer events.
        #[allow(non_snake_case)]
        async fn routedOpenPush(
            &self,
            _previousNodeId: String,
            request: RoutedCoreRequest<CorePushRequest>,
        ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
            Err(CoreLinkError::new(
                "UNEXPECTED_TEST_PUSH",
                format!(
                    "client routed push is not part of this test: {}",
                    request.payload.methodName
                ),
            ))
        }
    }

    /// Routes annotation watches through a real in-memory PeerLink.
    struct TestPeerRouteRuntime {
        localNodeId: String,
        targetNodeId: String,
        spaceId: String,
        peers: Arc<TestPeerService>,
    }

    impl CoreRouteRuntime for TestPeerRouteRuntime {
        /// Reports that every test route should cross the PeerLink.
        fn shouldRoute(&self, _methodName: &str, _args: &CoreValue) -> Result<bool, CoreLinkError> {
            Ok(true)
        }

        /// Rejects calls because the test exercises routed StateFlow watches only.
        fn call(
            &self,
            request: CoreCallRequest,
        ) -> Pin<Box<dyn Future<Output = CoreCallResponse>>> {
            Box::pin(async move {
                CoreCallResponse::err(
                    request.requestId,
                    CoreLinkError::new(
                        "UNEXPECTED_TEST_CALL",
                        "route call is not part of this test",
                    ),
                )
            })
        }

        /// Opens one routed Space watch through the registered in-memory PeerLink.
        fn watch(
            &self,
            request: CoreWatchRequest,
        ) -> Pin<Box<dyn Future<Output = Result<CoreEventStream, CoreLinkError>>>> {
            let localNodeId = self.localNodeId.clone();
            let targetNodeId = self.targetNodeId.clone();
            let spaceId = self.spaceId.clone();
            let peers = self.peers.clone();
            Box::pin(async move {
                peers.watch(&targetNodeId.clone(), RoutedCoreRequest {
                    spaceId,
                    originNodeId: localNodeId.clone(),
                    targetNodeId,
                    ttl: 2,
                    routeKind: RoutedCoreRequestKind::SpaceRoute,
                    payload: request,
                })
                .await
            })
        }
    }

    /// Creates one Core stream source that emits a single text chunk and a completion event.
    #[allow(non_snake_case)]
    fn testTextStreamSource(text: String) -> Arc<CoreStreamSource> {
        Arc::new(CoreStreamSource::new(move |request| {
            let (sender, receiver) = CoreEventStream::channel();
            let text = text.clone();
            defaultHostRuntimeTaskSchedulerHost()
                .scheduleHostRuntimeAsyncTask(
                    "core-node-route-test-text-stream",
                    Box::new(move || {
                        Box::pin(async move {
                            let _ = sender.send(CoreEvent {
                                requestId: Some(request.requestId.clone()),
                                target: request.target.clone(),
                                propertyName: request.propertyName.clone(),
                                kind: CoreEventKind::Changed,
                                value: CoreValue::String(text),
                            });
                            let _ = sender.send(CoreEvent {
                                requestId: Some(request.requestId),
                                target: request.target.clone(),
                                propertyName: request.propertyName,
                                kind: CoreEventKind::Completed,
                                value: CoreValue::Null,
                            });
                        })
                    }),
                )
                .map_err(|error| CoreLinkError::internal(error.to_string()))?;
            Ok(receiver)
        }))
    }

    /// Creates one Core stream source that emits a single Markdown chunk and completion event.
    #[allow(non_snake_case)]
    fn testMarkdownStreamSource(chatId: String, text: String) -> Arc<CoreStreamSource> {
        Arc::new(CoreStreamSource::new(move |request| {
            let (sender, receiver) = CoreEventStream::channel();
            let chatId = chatId.clone();
            let text = text.clone();
            defaultHostRuntimeTaskSchedulerHost()
                .scheduleHostRuntimeAsyncTask(
                    "core-node-route-test-markdown-stream",
                    Box::new(move || {
                        Box::pin(async move {
                            let event = MarkdownStreamEvent {
                                chatId,
                                eventType: "chunk".to_string(),
                                value: Some(text),
                                id: None,
                                blockId: None,
                                inlineId: None,
                                parentBlockId: None,
                                nodeType: None,
                                headerLevel: None,
                                xml: None,
                            };
                            let value = operit_link::toCoreValue(event)
                                .expect("Markdown stream event must encode");
                            let _ = sender.send(CoreEvent {
                                requestId: Some(request.requestId.clone()),
                                target: request.target.clone(),
                                propertyName: request.propertyName.clone(),
                                kind: CoreEventKind::Changed,
                                value,
                            });
                            let _ = sender.send(CoreEvent {
                                requestId: Some(request.requestId),
                                target: request.target.clone(),
                                propertyName: request.propertyName,
                                kind: CoreEventKind::Completed,
                                value: CoreValue::Null,
                            });
                        })
                    }),
                )
                .map_err(|error| CoreLinkError::internal(error.to_string()))?;
            Ok(receiver)
        }))
    }

    /// Creates one Core stream source that emits a complete structured Markdown event sequence.
    #[allow(non_snake_case)]
    fn testStructuredMarkdownStreamSource(
        events: Vec<MarkdownStreamEvent>,
    ) -> Arc<CoreStreamSource> {
        Arc::new(CoreStreamSource::new(move |request| {
            let (sender, receiver) = CoreEventStream::channel();
            let events = events.clone();
            let requestId = request.requestId.clone();
            let target = request.target.clone();
            let propertyName = request.propertyName.clone();
            defaultHostRuntimeTaskSchedulerHost()
                .scheduleHostRuntimeAsyncTask(
                    "core-node-route-test-structured-markdown-stream",
                    Box::new(move || {
                        Box::pin(async move {
                            for event in events {
                                let value = operit_link::toCoreValue(event)
                                    .expect("structured Markdown stream event must encode");
                                let _ = sender.send(CoreEvent {
                                    requestId: Some(requestId.clone()),
                                    target: target.clone(),
                                    propertyName: propertyName.clone(),
                                    kind: CoreEventKind::Changed,
                                    value,
                                });
                            }
                            let _ = sender.send(CoreEvent {
                                requestId: Some(requestId),
                                target,
                                propertyName,
                                kind: CoreEventKind::Completed,
                                value: CoreValue::Null,
                            });
                        })
                    }),
                )
                .map_err(|error| CoreLinkError::internal(error.to_string()))?;
            Ok(receiver)
        }))
    }

    /// Waits until the routed StateFlow contains the published message.
    #[allow(non_snake_case)]
    fn waitForRoutedMessages(flow: &StateFlow<Vec<RoutedChatMessage>>) -> Vec<RoutedChatMessage> {
        for _ in 0..100 {
            let messages = flow.value();
            if !messages.is_empty() {
                return messages;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("routed chat message Flow did not receive the published message");
    }

    /// Waits until the real routed chat message Flow contains a live content stream.
    #[allow(non_snake_case)]
    async fn waitForRoutedChatMessages(flow: &StateFlow<Vec<ChatMessage>>) -> Vec<ChatMessage> {
        for _ in 0..100 {
            let messages = flow.value();
            if messages
                .iter()
                .any(|message| message.contentStream.is_some())
            {
                return messages;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("real routed chat message Flow did not receive the live content stream");
    }

    /// Waits until the real routed chat message Flow contains a specific visible message.
    #[allow(non_snake_case)]
    async fn waitForRoutedChatText(flow: &StateFlow<Vec<ChatMessage>>, expectedText: &str) {
        for _ in 0..100 {
            let messages = flow.value();
            if messages
                .iter()
                .any(|message| message.displayText() == expectedText)
            {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("real routed chat message Flow did not receive text: {expectedText}");
    }

    /// Waits until the routed chat state Flow reports the selected input-processing state.
    #[allow(non_snake_case)]
    async fn waitForRoutedChatState(
        flow: &StateFlow<ChatState>,
        expectedState: &InputProcessingState,
    ) -> ChatState {
        for _ in 0..100 {
            let state = flow.value();
            if &state.inputProcessingState == expectedState {
                return state;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("routed chat state Flow did not receive the selected input-processing state");
    }

    /// Receives one event from a Core event stream.
    #[allow(non_snake_case)]
    async fn receiveEvent(stream: &mut CoreEventStream) -> CoreEvent {
        stream
            .recv()
            .await
            .expect("Core event stream ended before the expected event")
    }

    /// Idle routed watches must not continually re-read bindings/topology from storage.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn binding_watch_is_idle_until_routing_evidence_changes() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let local = "idle-watch-client";
        let remote = "idle-watch-owner";
        let key = "idle-watch-chat";
        let (router, _holder, binding) = testCoreNodeRouterInJoinedSpaceWithBindingRuntime(
            local, remote, key, remote,
            CoreSpace {
                spaceId: "idle-watch-space".into(),
                spaceName: "Idle watch".into(),
                spaceRevision: 2,
                members: vec![local.into(), remote.into()],
            },
        );
        let source = TestSpaceEndpoint::new();
        let peer = installTestPeer(&router, remote.into(), source).unwrap();
        let request = CoreWatchRequest::new(
            "idle-watch-request", CORE_INTERNAL_TARGET, "chatMessagesFlow",
            CoreValue::Map(BTreeMap::from([("chatId".into(), CoreValue::String(key.into()))])),
        );
        let mut watch = router.watchBindingFlow(key.into(), request, local.into(), None).unwrap();
        let first = tokio::time::timeout(Duration::from_secs(5), watch.recv()).await.unwrap().unwrap();
        assert_eq!(first.kind, CoreEventKind::Snapshot);
        // Let queued setup notifications drain before measuring a silent window.
        tokio::time::sleep(Duration::from_millis(100)).await;
        let reads = binding.reads.load(Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(binding.reads.load(Ordering::SeqCst), reads,
            "an unchanged routed watch must wait for events, not poll storage");

        // A persistent mutation must still rebind an otherwise silent stream.
        binding.setNodeId(local.into());
        router.spaceStore.writeLocalDeviceProfile(local.into(), "test".into(), "test".into(), "1".into(), None).unwrap();
        let next = tokio::time::timeout(Duration::from_secs(5), watch.recv()).await.unwrap().unwrap();
        assert_eq!(next.kind, CoreEventKind::Changed);
        assert!(binding.reads.load(Ordering::SeqCst) > reads);
        drop(watch);
        peer.close();
    }

    /// Drains a remote burst and completion in order without reloading routing for each event.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn binding_watch_drains_burst_without_per_event_route_reads() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let (local, remote, key) = ("burst-client", "burst-owner", "burst-chat");
        let (router, _holder, binding) = testCoreNodeRouterInJoinedSpaceWithBindingRuntime(
            local, remote, key, remote, CoreSpace {
                spaceId: "burst-space".into(), spaceName: "Burst".into(),
                spaceRevision: 2, members: vec![local.into(), remote.into()],
            },
        );
        let endpoint = TestSpaceEndpoint::new();
        let (segments, mut opened) = tokio::sync::mpsc::unbounded_channel();
        endpoint.streamPool.adoptAll(vec![operit_link::CoreStreamAttachment {
            streamId: "burst-stream".into(),
            source: Arc::new(CoreStreamSource::new(move |_| {
                let (sender, receiver) = CoreEventStream::channel();
                segments.send(sender).unwrap();
                Ok(receiver)
            })),
        }]);
        let peer = installTestPeer(&router, remote.into(), endpoint).unwrap();
        let request = CoreWatchRequest::new("burst-watch", CORE_STREAM_TARGET, "openCoreStream",
            CoreValue::Map(BTreeMap::from([
                ("streamId".into(), CoreValue::String("burst-stream".into())),
                (CORE_ROUTE_STREAM_SOURCE_MODE_ARGUMENT.into(), CoreValue::String("watch".into())),
                (CORE_ROUTE_STREAM_SOURCE_METHOD_ARGUMENT.into(), CoreValue::String("chatMessagesFlow".into())),
                (CORE_ROUTE_STREAM_SOURCE_ARGS_ARGUMENT.into(), CoreValue::Map(BTreeMap::from([
                    ("chatId".into(), CoreValue::String(key.into())),
                ]))),
            ])));
        let mut watch = router.watchSpace(request.clone()).await.unwrap();
        let sender = tokio::time::timeout(Duration::from_secs(5), opened.recv()).await.unwrap().unwrap();
        let event = |index: i32| CoreEvent {
            requestId: Some(request.requestId.clone()), target: request.target.clone(),
            propertyName: request.propertyName.clone(),
            kind: if index == 350 { CoreEventKind::Completed } else { CoreEventKind::Changed },
            value: CoreValue::String(index.to_string()),
        };
        sender.send(event(-1)).unwrap();
        let first = tokio::time::timeout(Duration::from_secs(5), watch.recv()).await.unwrap().unwrap();
        assert_eq!(first.value, CoreValue::String("-1".into()));
        let reads = binding.reads.load(Ordering::SeqCst);
        for index in 0..=350 { sender.send(event(index)).unwrap(); }
        drop(sender);
        tokio::time::timeout(Duration::from_secs(5), async {
            for index in 0..=350 {
                let event = watch.recv().await.unwrap();
                assert_eq!(event.value, CoreValue::String(index.to_string()));
                assert_eq!(event.kind, if index == 350 { CoreEventKind::Completed } else { CoreEventKind::Changed });
            }
            assert!(watch.recv().await.is_none());
        }).await.unwrap();
        assert_eq!(binding.reads.load(Ordering::SeqCst), reads,
            "a queued burst must not repeat persistent route validation per event");
        peer.close();
    }

    /// Processes binding changes before queued old-segment events without per-event validation.
    #[tokio::test]
    async fn binding_watch_checks_route_changes_before_queued_events() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let (local, remote, key) = ("changed-client", "changed-peer", "changed-chat");
        let (router, _holder, binding) = testCoreNodeRouterInJoinedSpaceWithBindingRuntime(
            local, remote, key, local, CoreSpace {
                spaceId: "changed-space".into(), spaceName: "Changed".into(),
                spaceRevision: 2, members: vec![local.into(), remote.into()],
            },
        );
        let peer = installTestPeer(&router, remote.into(), TestSpaceEndpoint::new()).unwrap();
        let request = CoreWatchRequest::new("changed-watch", CORE_INTERNAL_TARGET, "chatMessagesFlow",
            CoreValue::Map(BTreeMap::from([("chatId".into(), CoreValue::String(key.into()))])));
        let (source, stream) = CoreEventStream::channel();
        let (sender, mut events) = CoreEventStream::channel();
        let (cancel, cancelled) = oneshot::channel();
        let mut pump = Box::pin(router.pumpBindingFlow(
            key.into(), request.clone(), sender, cancelled, local.into(), Some(stream),
            router.nodeServices().unwrap().peers().subscribePeerChanges(),
        ));
        // Poll until the original segment is waiting, then queue both pieces of evidence.
        assert!(futures_util::FutureExt::now_or_never(pump.as_mut()).is_none());
        binding.binding.lock().unwrap().generation += 1;
        router.spaceStore.writeLocalDeviceProfile(local.into(), "test".into(), "test".into(), "1".into(), None).unwrap();
        source.send(CoreEvent {
            requestId: Some(request.requestId), target: request.target,
            propertyName: request.propertyName, kind: CoreEventKind::Changed,
            value: CoreValue::String("obsolete segment".into()),
        }).unwrap();
        let event = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::select! {
                _ = pump.as_mut() => panic!("logical watch ended during route change"),
                event = events.recv() => event.unwrap(),
            }
        }).await.unwrap();
        assert_eq!(event.kind, CoreEventKind::Snapshot);
        assert_ne!(event.value, CoreValue::String("obsolete segment".into()));
        cancel.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(5), pump).await.unwrap();
        peer.close();
    }

    /// A reader awakened by journal publication must observe the committed Binding cache.
    #[test]
    fn binding_notification_reader_waits_for_committed_cache() {
        let store = CoreNodeBindingStore::new(Arc::new(TestRuntimeStorageHost::default())).unwrap();
        store.create("notification-chat", "before").unwrap();
        let (observed, result) = std::sync::mpsc::channel();
        let writerThread = std::thread::current().id();
        let started = AtomicBool::new(false);
        let reader = store.clone();
        let _subscription = operit_store::SyncOperationStore::subscribeSyncMutations(move || {
            if std::thread::current().id() != writerThread || started.swap(true, Ordering::SeqCst) {
                return;
            }
            let reader = reader.clone();
            let observed = observed.clone();
            let (entering, entered) = std::sync::mpsc::channel();
            let (finished, finish) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                entering.send(()).unwrap();
                observed.send(reader.binding("notification-chat")).unwrap();
                let _ = finished.send(());
            });
            entered.recv_timeout(Duration::from_secs(5)).unwrap();
            // Hold the writer inside publication while the reader attempts its read.
            let _ = finish.recv_timeout(Duration::from_millis(100));
        });
        let committed = store.compareAndSet("notification-chat", "before", "after").unwrap();
        assert_eq!(result.recv_timeout(Duration::from_secs(5)).unwrap().unwrap(), committed.binding);
    }

    /// Bounds asynchronous routing checks through the installed Host scheduler.
    async fn embeddedWatchResult<T>(future: impl Future<Output = T>) -> T {
        tokio::select! {
            result = future => result,
            delay = defaultHostRuntimeTaskSchedulerHost().waitForHostRuntimeDelay(5000) => {
                delay.expect("routing test Host delay must succeed");
                panic!("embedded watch did not settle within its Host deadline");
            }
        }
    }

    /// Builds a generated chat-stream request with its producing route metadata.
    fn embeddedChatWatch(requestId: &str, chatId: &str, streamId: &str) -> CoreWatchRequest {
        CoreWatchRequest::new(requestId, CORE_STREAM_TARGET, "openCoreStream",
            CoreValue::Map(BTreeMap::from([
                ("streamId".into(), CoreValue::String(streamId.into())),
                (CORE_ROUTE_STREAM_SOURCE_MODE_ARGUMENT.into(), CoreValue::String("watch".into())),
                (CORE_ROUTE_STREAM_SOURCE_METHOD_ARGUMENT.into(), CoreValue::String("chatMessagesFlow".into())),
                (CORE_ROUTE_STREAM_SOURCE_ARGS_ARGUMENT.into(), CoreValue::Map(BTreeMap::from([
                    ("chatId".into(), CoreValue::String(chatId.into())),
                ]))),
            ])))
    }

    /// Surfaces opening errors and permits a fresh descriptor to reopen the producer.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn embedded_binding_watch_reports_open_failure_and_reopens_explicitly() {
        assertEmbeddedWatchInterruption(true, false).await;
    }

    /// Exposes transport EOF instead of holding the observer open indefinitely.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn embedded_binding_watch_reports_eof_and_reopens_explicitly() {
        assertEmbeddedWatchInterruption(false, false).await;
    }

    /// Keeps a physical stream on its producer when peer reachability changes.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn embedded_binding_watch_never_reopens_on_the_offline_local_snapshot() {
        assertEmbeddedWatchInterruption(false, true).await;
    }

    /// Exercises independent producer lifetime, failed observations, and fresh subscriptions.
    async fn assertEmbeddedWatchInterruption(failFirstOpen: bool, disconnectPeer: bool) {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let (local, remote, chatId, streamId) = (
            "embedded-client", "embedded-owner", "embedded-chat", "embedded-stream");
        let router = testCoreNodeRouter(local, remote, chatId);
        let endpoint = TestSpaceEndpoint::new();
        let opens = Arc::new(AtomicUsize::new(0));
        let (segments, mut opened) = tokio::sync::mpsc::unbounded_channel();
        endpoint.streamPool.adoptAll(vec![operit_link::CoreStreamAttachment {
            streamId: streamId.into(),
            source: Arc::new(CoreStreamSource::new({
                let opens = opens.clone();
                move |request| {
                    let attempt = opens.fetch_add(1, Ordering::SeqCst);
                    if failFirstOpen && attempt == 0 {
                        return Err(CoreLinkError::new("CORE_NODE_UNREACHABLE", "simulated opening race"));
                    }
                    let (sender, receiver) = CoreEventStream::channel();
                    segments.send((request, sender)).unwrap();
                    Ok(receiver)
                }
            })),
        }]);
        let peer = TestPeerService::new(local.into(), remote.into(), endpoint.clone());
        router.installNodeServices(NodeServices::new(peer.clone())).unwrap();
        let request = embeddedChatWatch("embedded-watch", chatId, streamId);
        if failFirstOpen {
            let error = embeddedWatchResult(router.watchSpace(request.clone())).await.err()
                .expect("opening failure must reach the observer");
            assert_eq!(error.code, "CORE_NODE_UNREACHABLE");
        } else {
            let mut watch = embeddedWatchResult(router.watchSpace(request.clone())).await.unwrap();
            let (sourceRequest, sender) = embeddedWatchResult(opened.recv()).await.unwrap();
            sender.send(CoreEvent {
                requestId: Some(sourceRequest.requestId), target: sourceRequest.target,
                propertyName: sourceRequest.propertyName, kind: CoreEventKind::Changed,
                value: CoreValue::String("before disconnect".into()),
            }).unwrap();
            assert_eq!(embeddedWatchResult(watch.recv()).await.unwrap().value,
                CoreValue::String("before disconnect".into()));
            if disconnectPeer {
                peer.close();
                assert_eq!(router.effectiveBinding(chatId).unwrap().nodeId, local);
            }
            drop(sender);
            assert!(embeddedWatchResult(watch.recv()).await.is_none(),
                "EOF must reach Dart, which distinguishes interruption from Completed");
            assert_eq!(opens.load(Ordering::SeqCst), 1);
        }
        if disconnectPeer {
            let error = embeddedWatchResult(router.watchSpace(request.clone())).await.err()
                .expect("an offline producer must not open its stream on the local Core");
            assert_ne!(error.code, "WATCH_NOT_FOUND");
            assert_eq!(opens.load(Ordering::SeqCst), 1);
            peer.attach(endpoint);
        }
        let mut watch = embeddedWatchResult(router.watchSpace(request)).await.unwrap();
        let (request, sender) = embeddedWatchResult(opened.recv()).await.unwrap();
        sender.send(CoreEvent {
            requestId: Some(request.requestId.clone()), target: request.target.clone(),
            propertyName: request.propertyName.clone(), kind: CoreEventKind::Changed,
            value: CoreValue::String("replayed final output".into()),
        }).unwrap();
        sender.send(CoreEvent {
            requestId: Some(request.requestId), target: request.target,
            propertyName: request.propertyName, kind: CoreEventKind::Completed,
            value: CoreValue::Null,
        }).unwrap();
        drop(sender);
        assert_eq!(embeddedWatchResult(watch.recv()).await.unwrap().value,
            CoreValue::String("replayed final output".into()));
        assert_eq!(embeddedWatchResult(watch.recv()).await.unwrap().kind, CoreEventKind::Completed);
        assert!(embeddedWatchResult(watch.recv()).await.is_none());
        assert_eq!(opens.load(Ordering::SeqCst), 2);
        peer.close();
    }

    /// Sends an explicitly targeted service call through the ordinary Space route carrier.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn node_addressed_service_uses_space_route_without_binding_lookup() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let router = testCoreNodeRouter("quota-client", "quota-target", "unused-chat");
        let target = TestRoutedCallEndpoint::new();
        let link = installTestPeer(&router, "quota-target".into(), target.clone()).unwrap();
        let args = CoreValue::Map(BTreeMap::from([
            ("providerId".into(), CoreValue::String("provider-1".into())),
            ("targetNodeId".into(), CoreValue::String("quota-target".into())),
        ]));
        // A proxy address is translated to a stable annotated route before crossing nodes.
        let result = CoreLinkSharedClient::call(&router, CoreCallRequest::new("quota-direct", "local/proxy-id",
            "probeProviderQuota", args.clone())).await;
        assert!(result.result.is_ok(), "{:?}", result.result);
        let route = crate::generated_space_route_for_method("probeProviderQuota").unwrap();
        let result = router.callSpace(CoreCallRequest::new("quota-space", route.routeId,
            route.methodName, args)).await;
        assert!(result.result.is_ok(), "{:?}", result.result);
        assert_eq!(target.methodNames(), vec!["probeProviderQuota", "probeProviderQuota"]);
        link.close();
    }

    /// Routes device session calls, output watches and browser input through generated Space metadata.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn node_session_annotations_route_calls_watches_and_pushes() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let router = testCoreNodeRouter("session-client", "session-target", "unused-chat");
        let target = TestRoutedCallEndpoint::new();
        let link = installTestPeer(&router, "session-target".into(), target.clone()).unwrap();
        let args = CoreValue::Map(BTreeMap::from([
            ("targetNodeId".into(), CoreValue::String("session-target".into())),
            ("sessionId".into(), CoreValue::String("same-id".into())),
        ]));
        for method in ["listTerminalSessions", "listBrowserSessions", "closeTerminalPty", "closeBrowserSession"] {
            let response = CoreLinkSharedClient::call(&router, CoreCallRequest::new(
                method, "local/proxy-id", method, args.clone())).await;
            assert!(response.result.is_ok(), "{:?}", response.result);
        }
        for method in ["terminalPtyOutput", "browserSessionEvents"] {
            let error = CoreLinkSharedClient::watch(&router, CoreWatchRequest::new(
                method, "local/proxy-id", method, args.clone())).await.err()
                .expect("test endpoint rejects an annotation-routed watch");
            assert_eq!(error.code, "WATCH_NOT_FOUND");
        }
        let error = router.openPushSession(CorePushRequest::new(
            "session-input", "local/proxy-id", "submitBrowserInteractions").withArgs(args))
            .await.err().expect("test endpoint rejects an annotation-routed push");
        assert_eq!(error.code, "UNEXPECTED_TEST_PUSH");
        assert_eq!(target.methodNames(), vec![
            "listTerminalSessions", "listBrowserSessions", "closeTerminalPty", "closeBrowserSession"]);
        link.close();
    }

    #[tokio::test]
    async fn moss_task_controls_require_a_direct_administrator_and_filter_peer_views() {
        use serde_json::json;
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let router = testCoreNodeRouter("owner", "reader", MOSS_CHAT_ID);
        let check = |origin: &str, command: serde_json::Value| -> Result<serde_json::Value, CoreLinkError> {
            let mut args = operit_link::toCoreValue(json!({
                "targetNodeId":"owner", "command":command,
            })).unwrap().freeze().unwrap();
            router.authorize_moss_task("reader", origin, &mut args)?;
            let fields: serde_json::Value = operit_link::fromCoreValue(args).unwrap();
            assert_eq!(fields["targetNodeId"], "owner");
            Ok(fields["command"].clone())
        };
        assert_eq!(check("reader", json!({"kind":"execution_policy", "policy":{"revision":"forged"}})).unwrap(),
            json!({"kind":"execution_policy_summary"}));
        let cancel = json!({"kind":"cancel","id":"task","_restrictExternal":false});
        assert_eq!(check("reader", cancel).unwrap()["_restrictExternal"], true);
        let run = json!({"kind":"run_now","route":{"platform":"linux"}});
        assert_eq!(check("reader", run.clone()).unwrap()["route"], run["route"]);
        assert_eq!(check("reader", run).unwrap()["_restrictExternal"], true);
        let send = json!({"kind":"run_now","route":{"externalAgent":{"id":"assistant"}}});
        for command in [json!({"kind":"review"}), json!({"kind":"decide","allow":true}),
            json!({"kind":"set_execution_policy"}), json!({"kind":"external_agents"}),
            json!({"kind":"check_external"}), send.clone()] {
            assert_eq!(check("reader", command).unwrap_err().code, "ROUTE_PERMISSION_DENIED");
        }
        router.networkControlStore.setIdentity(operit_store::NetworkControlStore::NetworkControlIdentityAssignment {
            nodeId: "reader".into(), roleId: "admin".into(),
        }).unwrap();
        assert_eq!(check("reader", send.clone()).unwrap(), send);
        assert_eq!(check("reader", json!({"kind":"usage_diagnostics"})).unwrap_err().code, "ROUTE_PERMISSION_DENIED");
        assert_eq!(check("owner", json!({"kind":"decide"})).unwrap_err().code, "ROUTE_PERMISSION_DENIED");
        assert_eq!(check("owner", json!({"kind":"execution_policy"})).unwrap_err().code, "ROUTE_PERMISSION_DENIED");
    }

    #[tokio::test]
    async fn moss_settings_panel_cannot_be_invoked_through_a_peer_call() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let mut router = testCoreNodeRouter("settings-owner", "settings-peer", MOSS_CHAT_ID);
        for route_kind in [
            RoutedCoreRequestKind::Target, RoutedCoreRequestKind::SpaceRoute, RoutedCoreRequestKind::SpaceBinding,
        ] {
            let request = RoutedCoreRequest {
                spaceId: router.spaceStore.space().unwrap().spaceId,
                originNodeId: "settings-peer".into(),
                targetNodeId: router.localNodeId(),
                ttl: 3,
                routeKind: route_kind,
                payload: CoreCallRequest::new("panel", "core/chatRuntimeHolderMain",
                    "manageMossNodeSettings", operit_link::toCoreValue(serde_json::json!({
                        "command":{"kind":"node_settings","action":"inspect","nodeId":"settings-owner"}
                    })).unwrap()),
            };
            let result = router.routedCall("settings-peer".into(), request).await;
            assert_eq!(result.result.unwrap_err().code, "ROUTE_PERMISSION_DENIED");
        }
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn moss_foreground_stays_local_when_the_background_worker_disconnects() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let router = testCoreNodeRouter("phone", "worker", MOSS_CHAT_ID);
        let target = TestRoutedCallEndpoint::new();
        let peer = installTestPeer(&router, "worker".into(), target.clone()).unwrap();
        for connected in [true, false] {
            if !connected { peer.close(); }
            let status = router.bindingRouteStatus(MOSS_CHAT_ID.into()).unwrap();
            assert_eq!(status.activeNodeId, "phone");
            assert!(status.activeIsLocal);
            assert_eq!(status.ownerNodeId, "worker");
            assert_eq!(status.ownerReachable, connected);
            for (method, name) in [
                ("sendUserMessage", "chatIdOverride"), ("chatModelBinding", "chatId"),
                ("cancelMessage", "chatId"), ("chatMessagesFlow", "chatId"), ("chatStateFlow", "chatId"),
            ] {
                let args = CoreValue::Map(BTreeMap::from([(name.into(), CoreValue::String(MOSS_CHAT_ID.into()))]));
                assert!(!router.shouldRoute(method, &args).unwrap());
                assert!(!router.shouldRouteWatch(method, &args).unwrap());
                assert!(!router.shouldUseLocalWatchSource(method, &args).unwrap());
                let call = CoreCallRequest::new(method, CORE_INTERNAL_TARGET, method, args);
                assert_eq!(crate::generated_core_call_route(&call).unwrap(), GeneratedCoreRoute::Local);
            }
            let task = CoreCallRequest::new("task", CORE_INTERNAL_TARGET, "manageMossSchedules",
                CoreValue::Map(BTreeMap::from([("targetNodeId".into(), CoreValue::String("worker".into()))])));
            assert_eq!(crate::generated_core_call_route(&task).unwrap(),
                GeneratedCoreRoute::Node { nodeId: "worker".into() });
        }
        assert_eq!(target.callCount.load(Ordering::SeqCst), 0);
    }

    /// Explicitly addressed submissions still honor the caller's target.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn routed_chat_submission_addresses_server_even_without_local_binding() {
        let _guard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        for client in ["phone-client", "desktop-client"] {
            let server = "moss-server";
            let router = testCoreNodeRouter(client, server, "unrelated-chat");
            let target = TestRoutedCallEndpoint::new();
            let link = installTestPeer(&router, server.into(), target.clone()).unwrap();
            let request = CoreCallRequest::new(
                "moss-submit", "core/chatRuntimeHolderMain", "submitRoutedChatMessage",
                CoreValue::Map(BTreeMap::from([
                    ("targetNodeId".into(), CoreValue::String(server.into())),
                    ("chatId".into(), CoreValue::String("moss-main".into())),
                    ("messageText".into(), CoreValue::String("run on server".into())),
                ])),
            );
            assert!(router.shouldRoute(&request.methodName, &request.args).unwrap());
            let response = CoreLinkSharedClient::call(&router, request.clone()).await;
            assert!(response.result.is_ok(), "{:?}", response.result);
            assert_eq!(target.methodNames(), vec!["submitRoutedChatMessage"]);
            link.close();
            let response = CoreLinkSharedClient::call(&router, request).await;
            assert!(response.result.is_err(), "offline submissions must fail");
            assert_eq!(target.callCount.load(Ordering::SeqCst), 1);
        }
    }

    /// Verifies an async annotation wrapper routes public Rust calls to the selected remote Core.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn rust_internal_annotated_call_routes_when_binding_owner_is_remote() {
        let _globalGuard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let localNodeId = "core-node-call-wrapper-client".to_string();
        let targetNodeId = "core-node-call-wrapper-source".to_string();
        let chatId = "chat-call-wrapper-route-a".to_string();
        let joinedSpace = CoreSpace {
            spaceId: "space-call-wrapper-route-test".to_string(),
            spaceName: "Route Call Wrapper Test Space".to_string(),
            spaceRevision: 2,
            members: vec![localNodeId.clone(), targetNodeId.clone()],
        };
        let (localRouter, localHolder, _localBinding) =
            testCoreNodeRouterInJoinedSpaceWithBindingRuntime(
                &localNodeId,
                &targetNodeId,
                &chatId,
                &targetNodeId,
                joinedSpace,
            );
        let target = TestRoutedCallEndpoint::new();
        let peerHandle = installTestPeer(&localRouter, targetNodeId.clone(), target.clone())
        .expect("in-memory PeerLink must connect route wrapper call endpoints");
        let _routeGuard = installTestCoreRouteRuntime(Arc::new(localRouter));

        {
            let mut holder = localHolder.lock().await;
            holder
                .getCore(ChatRuntimeSlot::MAIN)
                .sendUserMessage(
                    PromptFunctionType::CHAT,
                    None,
                    Some(chatId),
                    "route wrapper send probe".to_string(),
                    None,
                    None,
                    None,
                    Vec::new(),
                    None,
                    ChatTurnOptions::default(),
                )
                .await;
        }

        assert_eq!(target.callCount.load(Ordering::SeqCst), 1);
        assert_eq!(target.methodNames(), vec!["sendUserMessage".to_string()]);
        peerHandle.close();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn routed_space_flow_embedded_stream_opens_through_peer_link_pool() {
        let _globalGuard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let localNodeId = "core-node-client".to_string();
        let targetNodeId = "core-node-source".to_string();
        let spaceId = "space-route-test".to_string();
        let source = TestSpaceEndpoint::new();
        let peerHandle = TestPeerService::new(localNodeId.clone(), targetNodeId.clone(), source.clone());
        let routeRuntime = Arc::new(TestPeerRouteRuntime {
            peers: peerHandle.clone(),
            localNodeId,
            targetNodeId,
            spaceId,
        });
        let args = CoreValue::Map(BTreeMap::from([(
            "chatId".to_string(),
            CoreValue::String("chat-a".to_string()),
        )]));
        let routedFlow = operit_rslink_runtime::core_route_state_flow::<Vec<RoutedChatMessage>>(
            routeRuntime,
            "chatMessagesFlow",
            args,
        )
        .await
        .expect("routed chat message Flow must open through PeerLink");
        source.publishMessageWithStream("chat-message-stream:route-test", "hello from source");
        let messages = waitForRoutedMessages(&routedFlow);
        let stream = messages[0]
            .contentStream
            .clone()
            .expect("routed message must carry an embedded content stream");
        let localPool = Arc::new(CoreStreamPool::new());
        let (_encoded, attachments) =
            operit_link::withCoreStreamCaptureSync(|| operit_link::toCoreValue(stream.clone()));
        let attachments = attachments;
        assert_eq!(attachments.len(), 1);
        localPool.adoptAll(attachments);
        let mut openedStream = localPool
            .openCoreStreamWatch(CoreWatchRequest::new(
                "embedded-open-test",
                CORE_STREAM_TARGET,
                "openCoreStream",
                stream.descriptor.args.clone(),
            ))
            .expect("embedded stream must open through the remote Space stream pool");
        let chunk = receiveEvent(&mut openedStream).await;
        assert_eq!(chunk.kind, CoreEventKind::Changed);
        assert_eq!(
            chunk.value,
            CoreValue::String("hello from source".to_string())
        );
        loop {
            let event = receiveEvent(&mut openedStream).await;
            if event.kind == CoreEventKind::Completed {
                break;
            }
            assert_eq!(event.kind, CoreEventKind::Changed);
        }
        assert!(source.embeddedStreamOpened.load(Ordering::SeqCst));
        peerHandle.close();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn routed_space_flow_embedded_stream_reopens_through_real_core_node_router() {
        let _globalGuard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let localNodeId = "core-node-router-client".to_string();
        let targetNodeId = "core-node-router-source".to_string();
        let chatId = "chat-router-a".to_string();
        let router = testCoreNodeRouter(&localNodeId, &targetNodeId, &chatId);
        let source = TestSpaceEndpoint::new();
        let peerHandle = installTestPeer(&router, targetNodeId.clone(), source.clone())
        .expect("in-memory PeerLink must connect router and Space endpoint");
        let routeRuntime: Arc<dyn CoreRouteRuntime> = Arc::new(router);
        let args = CoreValue::Map(BTreeMap::from([(
            "chatId".to_string(),
            CoreValue::String(chatId),
        )]));
        let routedFlow = operit_rslink_runtime::core_route_state_flow::<Vec<RoutedChatMessage>>(
            routeRuntime,
            "chatMessagesFlow",
            args,
        )
        .await
        .expect("routed chat message Flow must open through the real CoreNodeRouter");
        source.publishMessageWithStream(
            "chat-message-stream:real-router-route-test",
            "hello through real router",
        );
        let messages = waitForRoutedMessages(&routedFlow);
        let stream = messages[0]
            .contentStream
            .clone()
            .expect("routed message must carry an embedded content stream");
        let localPool = Arc::new(CoreStreamPool::new());
        let (_encoded, attachments) =
            operit_link::withCoreStreamCaptureSync(|| operit_link::toCoreValue(stream.clone()));
        assert_eq!(attachments.len(), 1);
        localPool.adoptAll(attachments);
        let mut openedStream = localPool
            .openCoreStreamWatch(CoreWatchRequest::new(
                "embedded-open-real-router-test",
                CORE_STREAM_TARGET,
                "openCoreStream",
                stream.descriptor.args.clone(),
            ))
            .expect("embedded stream must reopen through the real CoreNodeRouter");
        let chunk = receiveEvent(&mut openedStream).await;
        assert_eq!(chunk.kind, CoreEventKind::Changed);
        assert_eq!(
            chunk.value,
            CoreValue::String("hello through real router".to_string())
        );
        let completed = receiveEvent(&mut openedStream).await;
        assert_eq!(completed.kind, CoreEventKind::Completed);
        assert!(source.embeddedStreamOpened.load(Ordering::SeqCst));
        peerHandle.close();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn routed_real_chat_messages_flow_embedded_stream_reopens_through_real_core_node_router()
    {
        let _globalGuard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let localNodeId = "core-node-real-chat-client".to_string();
        let targetNodeId = "core-node-real-chat-source".to_string();
        let chatId = "chat-real-flow-a".to_string();
        let router = testCoreNodeRouter(&localNodeId, &targetNodeId, &chatId);
        let source = TestRealChatSpaceEndpoint::new();
        let peerHandle = installTestPeer(&router, targetNodeId.clone(), source.clone())
        .expect("in-memory PeerLink must connect router and real Space endpoint");
        let routeRuntime: Arc<dyn CoreRouteRuntime> = Arc::new(router);
        let args = CoreValue::Map(BTreeMap::from([(
            "chatId".to_string(),
            CoreValue::String(chatId.clone()),
        )]));
        let routedFlow = operit_rslink_runtime::core_route_state_flow::<Vec<ChatMessage>>(
            routeRuntime,
            "chatMessagesFlow",
            args,
        )
        .await
        .expect("real routed chat message Flow must open through the real CoreNodeRouter");
        source
            .publishChatMessageWithStream(
                &chatId,
                "chat-message-stream:real-chat-route-test",
                "hello from real ChatMessage",
            )
            .await;
        let messages = waitForRoutedChatMessages(&routedFlow).await;
        let stream = messages
            .iter()
            .find_map(|message| message.contentStream.clone())
            .expect("real routed message must carry an embedded content stream");
        let localPool = Arc::new(CoreStreamPool::new());
        let (_encoded, attachments) =
            operit_link::withCoreStreamCaptureSync(|| operit_link::toCoreValue(stream.clone()));
        assert_eq!(attachments.len(), 1);
        localPool.adoptAll(attachments);
        let mut openedStream = localPool
            .openCoreStreamWatch(CoreWatchRequest::new(
                "embedded-open-real-chat-router-test",
                CORE_STREAM_TARGET,
                "openCoreStream",
                stream.descriptor.args.clone(),
            ))
            .expect("real embedded ChatMessage stream must reopen through the real CoreNodeRouter");
        let chunk = receiveEvent(&mut openedStream).await;
        assert_eq!(chunk.kind, CoreEventKind::Changed);
        let event: MarkdownStreamEvent =
            operit_link::fromCoreValue(chunk.value).expect("Markdown stream event must decode");
        assert_eq!(event.chatId, chatId);
        assert_eq!(event.eventType, "chunk");
        assert_eq!(event.value, Some("hello from real ChatMessage".to_string()));
        let completed = receiveEvent(&mut openedStream).await;
        assert_eq!(completed.kind, CoreEventKind::Completed);
        assert!(source.embeddedStreamOpened.load(Ordering::SeqCst));
        peerHandle.close();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn routed_real_chat_messages_flow_embedded_stream_replays_history_and_receives_live_chunks() {
        let _globalGuard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let localNodeId = "core-node-real-chat-live-client".to_string();
        let targetNodeId = "core-node-real-chat-live-source".to_string();
        let chatId = "chat-real-flow-live".to_string();
        let router = testCoreNodeRouter(&localNodeId, &targetNodeId, &chatId);
        let source = TestRealChatSpaceEndpoint::new();
        let peerHandle = installTestPeer(&router, targetNodeId.clone(), source.clone())
        .expect("in-memory PeerLink must connect router and live Space endpoint");
        let routeRuntime: Arc<dyn CoreRouteRuntime> = Arc::new(router);
        let args = CoreValue::Map(BTreeMap::from([(
            "chatId".to_string(),
            CoreValue::String(chatId.clone()),
        )]));
        let routedFlow = operit_rslink_runtime::core_route_state_flow::<Vec<ChatMessage>>(
            routeRuntime,
            "chatMessagesFlow",
            args,
        )
        .await
        .expect("real routed chat message Flow must open through the real CoreNodeRouter");
        let liveStream = source
            .publishLiveChatMessageStream(&chatId, "chat-message-stream:real-chat-live-route-test")
            .await;
        liveStream.emit(AiResponseEvent::Text { kind: operit_model::MessagePart::MessagePartKind::Markdown,
            text: "already streaming before joining".to_string() });
        let messages = waitForRoutedChatMessages(&routedFlow).await;
        let stream = messages
            .iter()
            .find_map(|message| message.contentStream.clone())
            .expect("real routed live message must carry an embedded content stream");
        let localPool = Arc::new(CoreStreamPool::new());
        let (_encoded, attachments) =
            operit_link::withCoreStreamCaptureSync(|| operit_link::toCoreValue(stream.clone()));
        assert_eq!(attachments.len(), 1);
        localPool.adoptAll(attachments);
        let mut openedStream = localPool
            .openCoreStreamWatch(CoreWatchRequest::new(
                "embedded-open-real-chat-live-router-test",
                CORE_STREAM_TARGET,
                "openCoreStream",
                stream.descriptor.args.clone(),
            ))
            .expect("real live embedded ChatMessage stream must reopen through CoreNodeRouter");
        // Late observers receive the semantic snapshot before live deltas.
        let start = receiveEvent(&mut openedStream).await;
        let start: MarkdownStreamEvent = operit_link::fromCoreValue(start.value).unwrap();
        assert_eq!(start.eventType, "messageSnapshotStart");
        let replay = receiveEvent(&mut openedStream).await;
        assert_eq!(replay.kind, CoreEventKind::Changed);
        let replayEvent: MarkdownStreamEvent = operit_link::fromCoreValue(replay.value).unwrap();
        assert_eq!(replayEvent.chatId, "chat-message-stream:real-chat-live-route-test");
        assert_eq!(replayEvent.eventType, "messageEvent");
        let replay: AiResponseEvent = serde_json::from_str(replayEvent.value.as_deref().unwrap()).unwrap();
        assert!(matches!(replay, AiResponseEvent::Part(part) if part.partId == "part-0" && part.content == "already streaming before joining"));
        let mut sawMarkdown = false;
        loop {
            let event = receiveEvent(&mut openedStream).await;
            let event: MarkdownStreamEvent = operit_link::fromCoreValue(event.value).unwrap();
            if event.eventType == "messageSnapshotEnd" { break; }
            sawMarkdown |= event.eventType == "markdownInlineChunk";
        }
        assert!(sawMarkdown, "the snapshot must include the projected text");
        // The snapshot must finish even when the producer is idle.
        liveStream.emit(AiResponseEvent::Text { kind: operit_model::MessagePart::MessagePartKind::Markdown,
            text: "hello after live open".to_string() });
        liveStream.close();
        let event: MarkdownStreamEvent = loop {
            let chunk = tokio::time::timeout(Duration::from_secs(5), openedStream.recv())
                .await.unwrap().unwrap();
            assert_eq!(chunk.kind, CoreEventKind::Changed);
            let event: MarkdownStreamEvent = operit_link::fromCoreValue(chunk.value).unwrap();
            if event.eventType == "messageEvent" {
                break event;
            }
        };
        assert_eq!(
            event.chatId,
            "chat-message-stream:real-chat-live-route-test"
        );
        assert_eq!(serde_json::from_str::<AiResponseEvent>(event.value.as_deref().unwrap()).unwrap(),
            AiResponseEvent::TextDelta { partId: "part-0".into(), kind: operit_model::MessagePart::MessagePartKind::Markdown,
                text: "hello after live open".into() });
        loop {
            let event = receiveEvent(&mut openedStream).await;
            if event.kind == CoreEventKind::Completed {
                break;
            }
            assert_eq!(event.kind, CoreEventKind::Changed);
        }
        assert!(source.embeddedStreamOpened.load(Ordering::SeqCst));
        peerHandle.close();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn rust_internal_chat_messages_flow_routes_between_real_core_node_routers() {
        let _globalGuard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let localNodeId = "core-node-two-router-client".to_string();
        let targetNodeId = "core-node-two-router-source".to_string();
        let chatId = "chat-two-router-flow-a".to_string();
        let joinedSpace = CoreSpace {
            spaceId: "space-two-router-route-test".to_string(),
            spaceName: "Route Test Space".to_string(),
            spaceRevision: 2,
            members: vec![localNodeId.clone(), targetNodeId.clone()],
        };
        let (localRouter, localHolder) = testCoreNodeRouterInJoinedSpace(
            &localNodeId,
            &targetNodeId,
            &chatId,
            &targetNodeId,
            joinedSpace.clone(),
        );
        let (targetRouter, targetHolder) = testCoreNodeRouterInJoinedSpace(
            &targetNodeId,
            &localNodeId,
            &chatId,
            &targetNodeId,
            joinedSpace,
        );
        let peerHandle = installTestPeer(&localRouter, targetNodeId.clone(), TestCoreNodeRouterEndpoint::new(targetRouter))
        .expect("in-memory PeerLink must connect both real CoreNodeRouters");
        let _routeGuard = installTestCoreRouteRuntime(Arc::new(localRouter));
        let routedFlow = {
            let mut holder = localHolder.lock().await;
            holder
                .getCore(ChatRuntimeSlot::MAIN)
                .chatMessagesFlow(chatId.clone())
                .await
        };
        {
            let source = testMarkdownStreamSource(
                chatId.clone(),
                "hello between real CoreNodeRouters".to_string(),
            );
            let mut message = ChatMessage::new("ai".to_string());
            message.contentStream = Some(CoreStream::fromSourceWithId(
                "chat-message-stream:two-router-route-test".to_string(),
                source,
            ));
            let mut holder = targetHolder.lock().await;
            holder
                .getCore(ChatRuntimeSlot::MAIN)
                .chatHistoryDelegate
                .publishChatMessage(&chatId, message);
        }
        let messages = waitForRoutedChatMessages(&routedFlow).await;
        let stream = messages
            .iter()
            .find_map(|message| message.contentStream.clone())
            .expect("two-router routed message must carry an embedded content stream");
        let localPool = Arc::new(CoreStreamPool::new());
        let (_encoded, attachments) =
            operit_link::withCoreStreamCaptureSync(|| operit_link::toCoreValue(stream.clone()));
        assert_eq!(attachments.len(), 1);
        localPool.adoptAll(attachments);
        let mut openedStream = localPool
            .openCoreStreamWatch(CoreWatchRequest::new(
                "embedded-open-two-router-test",
                CORE_STREAM_TARGET,
                "openCoreStream",
                stream.descriptor.args.clone(),
            ))
            .expect("two-router embedded stream must reopen through CoreNodeRouter");
        let chunk = receiveEvent(&mut openedStream).await;
        assert_eq!(chunk.kind, CoreEventKind::Changed);
        let event: MarkdownStreamEvent =
            operit_link::fromCoreValue(chunk.value).expect("Markdown stream event must decode");
        assert_eq!(event.chatId, chatId);
        assert_eq!(event.eventType, "chunk");
        assert_eq!(
            event.value,
            Some("hello between real CoreNodeRouters".to_string())
        );
        let completed = receiveEvent(&mut openedStream).await;
        assert_eq!(completed.kind, CoreEventKind::Completed);
        peerHandle.close();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn rust_internal_route_preserves_structured_embedded_stream_events() {
        let _globalGuard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let localNodeId = "core-node-structured-client".to_string();
        let targetNodeId = "core-node-structured-source".to_string();
        let chatId = "chat-structured-route-a".to_string();
        let joinedSpace = CoreSpace {
            spaceId: "space-structured-route-test".to_string(),
            spaceName: "Structured Route Test Space".to_string(),
            spaceRevision: 2,
            members: vec![localNodeId.clone(), targetNodeId.clone()],
        };
        let (localRouter, localHolder) = testCoreNodeRouterInJoinedSpace(
            &localNodeId,
            &targetNodeId,
            &chatId,
            &targetNodeId,
            joinedSpace.clone(),
        );
        let (targetRouter, targetHolder) = testCoreNodeRouterInJoinedSpace(
            &targetNodeId,
            &localNodeId,
            &chatId,
            &targetNodeId,
            joinedSpace,
        );
        let peerHandle = installTestPeer(&localRouter, targetNodeId.clone(), TestCoreNodeRouterEndpoint::new(targetRouter))
        .expect("in-memory PeerLink must connect both structured CoreNodes");
        let _routeGuard = installTestCoreRouteRuntime(Arc::new(localRouter));
        let expectedEvents = vec![
            MarkdownStreamEvent {
                chatId: chatId.clone(),
                eventType: "reset".to_string(),
                value: None,
                id: None,
                blockId: None,
                inlineId: None,
                parentBlockId: None,
                nodeType: None,
                headerLevel: None,
                xml: None,
            },
            MarkdownStreamEvent {
                chatId: chatId.clone(),
                eventType: "markdownBlockStart".to_string(),
                value: Some("heading".to_string()),
                id: Some("block-7".to_string()),
                blockId: Some(7),
                inlineId: None,
                parentBlockId: None,
                nodeType: Some("Heading".to_string()),
                headerLevel: Some(2),
                xml: None,
            },
            MarkdownStreamEvent {
                chatId: chatId.clone(),
                eventType: "markdownInlineStart".to_string(),
                value: None,
                id: Some("inline-3".to_string()),
                blockId: Some(7),
                inlineId: Some(3),
                parentBlockId: Some(7),
                nodeType: Some("Strong".to_string()),
                headerLevel: None,
                xml: None,
            },
            MarkdownStreamEvent {
                chatId: chatId.clone(),
                eventType: "markdownInlineChunk".to_string(),
                value: Some("lossless remote chunk".to_string()),
                id: None,
                blockId: Some(7),
                inlineId: Some(3),
                parentBlockId: Some(7),
                nodeType: Some("Strong".to_string()),
                headerLevel: None,
                xml: None,
            },
            MarkdownStreamEvent {
                chatId: chatId.clone(),
                eventType: "savepoint".to_string(),
                value: None,
                id: Some("revision-1".to_string()),
                blockId: None,
                inlineId: None,
                parentBlockId: None,
                nodeType: None,
                headerLevel: None,
                xml: None,
            },
            MarkdownStreamEvent {
                chatId,
                eventType: "completed".to_string(),
                value: None,
                id: None,
                blockId: Some(7),
                inlineId: None,
                parentBlockId: None,
                nodeType: None,
                headerLevel: None,
                xml: None,
            },
        ];
        let routedFlow = {
            let mut holder = localHolder.lock().await;
            holder
                .getCore(ChatRuntimeSlot::MAIN)
                .chatMessagesFlow("chat-structured-route-a".to_string())
                .await
        };
        {
            let source = testStructuredMarkdownStreamSource(expectedEvents.clone());
            let mut message = ChatMessage::new("ai".to_string());
            message.contentStream = Some(CoreStream::fromSourceWithId(
                "chat-message-stream:structured-route-test".to_string(),
                source,
            ));
            let mut holder = targetHolder.lock().await;
            holder
                .getCore(ChatRuntimeSlot::MAIN)
                .chatHistoryDelegate
                .publishChatMessage(&"chat-structured-route-a".to_string(), message);
        }
        let messages = waitForRoutedChatMessages(&routedFlow).await;
        let stream = messages
            .iter()
            .find_map(|message| message.contentStream.clone())
            .expect("structured routed message must carry an embedded stream");
        let localPool = Arc::new(CoreStreamPool::new());
        let (_encoded, attachments) =
            operit_link::withCoreStreamCaptureSync(|| operit_link::toCoreValue(stream.clone()));
        assert_eq!(attachments.len(), 1);
        localPool.adoptAll(attachments);
        let mut openedStream = localPool
            .openCoreStreamWatch(CoreWatchRequest::new(
                "embedded-open-structured-route-test",
                CORE_STREAM_TARGET,
                "openCoreStream",
                stream.descriptor.args.clone(),
            ))
            .expect("structured embedded stream must reopen through CoreNodeRouter");
        let mut receivedEvents = Vec::new();
        loop {
            let event = receiveEvent(&mut openedStream).await;
            if event.kind == CoreEventKind::Completed {
                break;
            }
            assert_eq!(event.kind, CoreEventKind::Changed);
            receivedEvents.push(
                operit_link::fromCoreValue::<MarkdownStreamEvent>(event.value)
                    .expect("structured Markdown event must decode"),
            );
        }
        let receivedValues = receivedEvents
            .into_iter()
            .map(|event| operit_link::toCoreValue(event).expect("received event must encode"))
            .collect::<Vec<_>>();
        let expectedValues = expectedEvents
            .into_iter()
            .map(|event| operit_link::toCoreValue(event).expect("expected event must encode"))
            .collect::<Vec<_>>();
        assert_eq!(receivedValues, expectedValues);
        peerHandle.close();
    }

    /// Provides the owner interaction scope used by each chat state's permission stream.
    async fn installChatStateService(
        router: &CoreNodeRouter,
        holder: &Arc<tokio::sync::Mutex<ChatRuntimeHolder>>,
    ) {
        use operit_host_api::HostManager::HostManager;
        use operit_host_native_common::NativeHostJavaScriptRuntimeHost;
        use operit_runtime::core::application::OperitApplication::OperitApplication;

        let app = OperitApplication::newWithContext(HostManager {
            runtimeStorageHost: Some(router.localCore.runtimeStorageHost()),
            runtimeSqliteHost: Some(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost()),
            fileSystemHost: Some(Arc::new(TestFileSystemHost)),
            hostJavaScriptRuntimeHost: Some(Arc::new(NativeHostJavaScriptRuntimeHost::new())),
            ..HostManager::default()
        });
        let service = app.chatRuntimeHolder.lock().await.getCore(ChatRuntimeSlot::MAIN)
            .enhancedAiService.clone();
        holder.lock().await.getCore(ChatRuntimeSlot::MAIN).enhancedAiService = service;
    }

    /// Verifies that the client observes retries, resumed output and completion from the owner.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn rust_internal_chat_state_flow_routes_between_real_core_node_routers() {
        let _globalGuard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let localNodeId = "core-node-state-router-client".to_string();
        let targetNodeId = "core-node-state-router-source".to_string();
        let chatId = "chat-two-router-state-a".to_string();
        let joinedSpace = CoreSpace {
            spaceId: "space-two-router-state-test".to_string(),
            spaceName: "Route State Test Space".to_string(),
            spaceRevision: 2,
            members: vec![localNodeId.clone(), targetNodeId.clone()],
        };
        let (localRouter, localHolder) = testCoreNodeRouterInJoinedSpace(
            &localNodeId,
            &targetNodeId,
            &chatId,
            &targetNodeId,
            joinedSpace.clone(),
        );
        installChatStateService(&localRouter, &localHolder).await;
        let (targetRouter, targetHolder) = testCoreNodeRouterInJoinedSpace(
            &targetNodeId,
            &localNodeId,
            &chatId,
            &targetNodeId,
            joinedSpace,
        );
        installChatStateService(&targetRouter, &targetHolder).await;
        // 注入服务与连接上线是两件事：先安装离线服务，再测试同一服务的晚到连接。
        let endpoint = TestCoreNodeRouterEndpoint::new(targetRouter);
        let peers = TestPeerService::new(localNodeId.clone(), targetNodeId.clone(), endpoint.clone());
        peers.close();
        localRouter.installNodeServices(NodeServices::new(peers.clone())).unwrap();
        let _routeGuard = installTestCoreRouteRuntime(Arc::new(localRouter.clone()));
        let (routedFlow, ()) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(
                async {
                    let mut holder = localHolder.lock().await;
                    holder.getCore(ChatRuntimeSlot::MAIN).chatStateFlow(chatId.clone()).await
                },
                async {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    peers.attach(endpoint);
                }
            )
        }).await.expect("the first snapshot must survive failed opening attempts");
        for selectedState in [
            InputProcessingState::Retrying { attempt: 2, message: "HTTP 503".into() },
            InputProcessingState::Receiving { message: "receiving_from_target_core".into() },
        ] {
            {
                let mut holder = targetHolder.lock().await;
                holder.getCore(ChatRuntimeSlot::MAIN).messageProcessingDelegate
                    .setInputProcessingStateForChat(chatId.clone(), selectedState.clone());
            }
            let state = waitForRoutedChatState(&routedFlow, &selectedState).await;
            assert_eq!(state.currentChatId, chatId);
            assert!(!state.isLoading);
        }
        {
            let mut holder = targetHolder.lock().await;
            holder.getCore(ChatRuntimeSlot::MAIN).messageProcessingDelegate
                .finishChatExecution(chatId.clone(), InputProcessingState::Completed);
        }
        let completed = waitForRoutedChatState(&routedFlow, &InputProcessingState::Completed).await;
        assert!(!completed.isLoading);
        peers.close();
    }

    /// Verifies a routed chat StateFlow opens from the local Core while its selected owner has no live channel.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn rust_internal_annotated_chat_messages_flow_without_binding_opens_local_flow() {
        let _globalGuard = routeTestGlobalLock().lock().await;
        installTestRuntimeScheduler();
        let router = testCoreNodeRouterWithoutBinding("core-node-local-without-binding");
        let _routeGuard = installTestCoreRouteRuntime(Arc::new(router));
        let mut clientHolder = ChatRuntimeHolder::new(testFileSystem(), operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost());
        let flow = clientHolder
            .getCore(ChatRuntimeSlot::MAIN)
            .chatMessagesFlow("chat-without-binding-record".to_string())
            .await;
        assert!(flow.value().is_empty());
    }
    mod chat_input_menu_tests { use super::*; include!("router_chat_input_menu_tests.rs"); }
    mod device_space_tests { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/device_space/mod.rs")); }

}
