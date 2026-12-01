//! Platform-neutral bridge ownership and local Core dispatch.
//! Host assembly and transport execution are selected by PlatformRuntimeFactory.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use operit_core_application::CoreApplication;
use operit_host_api::{HostRuntimeTaskSchedulerHost, RuntimeStorageHost};
use operit_link::{CoreCallRequest, CoreCallResponse, CoreLinkSharedClient};
use operit_proxy_local::LocalCoreProxy;
use operit_runtime::services::RuntimeHostInteractionService::{
    requestChatToolPermissionAsync, RuntimeHostInteractionToolPermissionTool,
    RuntimeHostInteractionToolPermissionToolParameter,
};
use operit_tools::tools::ToolPermissionSystem::PermissionRequestResult;
use operit_tools::ToolExecutionManager::AITool;

use crate::PlatformRuntimeFactory::PlatformBridgeState;

/// Owns one Core tree independently of the frontend's transport or operating system.
pub struct OperitFlutterBridge {
    /// The Core client every frontend transport dispatches against: the
    /// in-process proxy or the identity gateway's control client.
    pub(crate) localCore: Arc<dyn CoreLinkSharedClient + Send + Sync>,
    /// The concrete in-process proxy when this process hosts the Core tree;
    /// none when the bridge is a gateway client.
    pub(crate) localCoreProxy: Option<Arc<LocalCoreProxy>>,
    pub(crate) runtimeStorageHost: Arc<dyn RuntimeStorageHost>,
    pub(crate) coreApplication: Mutex<Option<CoreApplication>>,
    pub(crate) platform: PlatformBridgeState,
    pub(crate) taskScheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    /// The same client as `localCore` when the bridge attaches to a device
    /// gateway; identity switches swap the client behind this handle. The
    /// in-process and wasm runtimes never attach, so it stays empty there.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) gatewayClient: Option<Arc<SwitchingGatewayClient>>,
}

/// Carries an owned local call across the host scheduler boundary.
pub(crate) struct CoreCallTask {
    core: Arc<dyn CoreLinkSharedClient + Send + Sync>,
    request: CoreCallRequest,
}

impl CoreCallTask {
    /// Executes the sole shared local-call implementation.
    pub(crate) async fn execute(self) -> CoreCallResponse {
        CoreLinkSharedClient::call(self.core.as_ref(), self.request).await
    }
}

const PERMISSION_REQUEST_TIMEOUT_MS: u64 = 60_000;

impl OperitFlutterBridge {
    /// Starts exactly one local Core tree from a fully assembled host bundle.
    pub(crate) fn start(
        mut core: LocalCoreProxy,
        deviceInfo: operit_link::LinkDeviceInfo,
    ) -> Result<Self, String> {
        let startedAt = operit_host_api::TimeUtils::currentTimeMillis();
        let taskScheduler = core
            .hostManager()
            .hostRuntimeTaskSchedulerHost
            .clone()
            .ok_or_else(|| {
                "Flutter bridge requires its runtime's task scheduler host".to_string()
            })?;
        core.localApplicationMut().onCreate()?;
        install_permission_requester(&mut core);
        let runtimeStorageHost = core.runtimeStorageHost();
        let localCore = Arc::new(core);
        let coreApplication =
            CoreApplication::startWithSharedLocalClient(localCore.clone(), deviceInfo)?;
        operit_util::AppLogger::AppLogger::i(
            "OperitFlutterBridge",
            &format!(
                "Core tree started elapsedMs={}",
                operit_host_api::TimeUtils::currentTimeMillis() - startedAt,
            ),
        );
        Ok(Self {
            localCoreProxy: Some(localCore.clone()),
            localCore,
            runtimeStorageHost,
            coreApplication: Mutex::new(Some(coreApplication)),
            platform: PlatformBridgeState::new(),
            taskScheduler,
            #[cfg(not(target_arch = "wasm32"))]
            gatewayClient: None,
        })
    }

    /// Starts the bridge as a client of the identity's gateway process; the
    /// Core tree, its storage and its listeners live in the gateway only.
    /// Web builds have no host gateway to attach to, so this exists natively.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn start_gateway_client(
        client: operit_host_native_common::GatewayControlClient::GatewayCoreLinkClient,
        context: operit_host_api::HostManager::HostManager,
    ) -> Result<Self, String> {
        let taskScheduler = context
            .hostRuntimeTaskSchedulerHost
            .clone()
            .ok_or_else(|| "Flutter bridge requires its runtime's task scheduler host".to_string())?;
        let runtimeStorageHost = context
            .runtimeStorageHost
            .clone()
            .ok_or_else(|| "Flutter bridge requires its runtime storage host".to_string())?;
        operit_util::AppLogger::AppLogger::i(
            "OperitFlutterBridge",
            "attached to the identity gateway as a control client",
        );
        let gatewayClient = Arc::new(SwitchingGatewayClient::new(Arc::new(client)));
        Ok(Self {
            localCore: gatewayClient.clone(),
            localCoreProxy: None,
            runtimeStorageHost,
            coreApplication: Mutex::new(None),
            platform: PlatformBridgeState::new(),
            taskScheduler,
            gatewayClient: Some(gatewayClient),
        })
    }

    /// Re-points every later request at the identity named by `identity_runtime_root`.
    ///
    /// Only the gateway-client runtime supports this: one device socket serves
    /// every identity and each request carries its own identity id, so the
    /// switch is a client-side swap while the gateway lazily assembles the
    /// target identity on its first request. The previously attached identity
    /// keeps its assembled core inside the gateway.
    #[cfg(all(
        unix,
        not(any(target_os = "android", target_os = "ios", target_env = "ohos"))
    ))]
    pub(crate) fn switchGatewayIdentity(
        &self,
        identity_runtime_root: &std::path::Path,
    ) -> Result<String, String> {
        use operit_host_native_common::GatewayControlClient::{
            gateway_control_probe, gateway_control_socket_path, GatewayCoreLinkClient,
        };

        let gatewayClient = self
            .gatewayClient
            .as_ref()
            .ok_or_else(|| "runtime is not attached to a gateway".to_string())?;
        let identity_id = identity_runtime_root
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|identity_id| !identity_id.is_empty())
            .ok_or_else(|| "identity runtime root does not name an identity".to_string())?;
        let socket_path = gateway_control_socket_path();
        if !gateway_control_probe(&socket_path, &identity_id) {
            return Err(format!(
                "the gateway is not ready for identity {identity_id}; switch again after the gateway recovers"
            ));
        }
        gatewayClient.replace(Arc::new(GatewayCoreLinkClient::new(
            socket_path,
            identity_id.clone(),
        )));
        operit_util::AppLogger::AppLogger::i(
            "OperitFlutterBridge",
            &format!("switched the attached gateway identity to {identity_id}"),
        );
        Ok(identity_id)
    }

    /// Executes the same local Core request on every frontend transport.
    pub(crate) async fn callShared(&self, request: CoreCallRequest) -> CoreCallResponse {
        self.prepareCall(request).execute().await
    }

    /// Prepares an owned call without retaining a borrowed ABI handle.
    pub(crate) fn prepareCall(&self, request: CoreCallRequest) -> CoreCallTask {
        CoreCallTask {
            core: self.localCore.clone(),
            request,
        }
    }

    /// Returns the scheduler installed on this runtime, never a process-global substitute.
    pub(crate) fn runtimeTaskScheduler(&self) -> Arc<dyn HostRuntimeTaskSchedulerHost> {
        self.taskScheduler.clone()
    }
}

impl Drop for OperitFlutterBridge {
    /// Releases the platform transport before destroying the shared Core tree.
    fn drop(&mut self) {
        self.platform.beforeShutdown(self);
        if let Ok(application) = self.coreApplication.get_mut() {
            if let Some(application) = application.take() {
                application.shutdownNow();
            }
        }
        self.platform.releaseHost();
    }
}

/// Installs the asynchronous controller permission requester for every runtime.
fn install_permission_requester(core: &mut LocalCoreProxy) {
    let handler = core.localApplicationMut().toolHandler.clone();
    handler
        .getToolPermissionSystem()
        .setAsyncPermissionRequester(move |tool, description, chatId| async move {
            let Some(chatId) = chatId else {
                return PermissionRequestResult::ERROR("Tool approval requires a chat context.".into());
            };
            let response = requestChatToolPermissionAsync(
                chatId,
                tool_to_permission_payload(&tool),
                description,
                Duration::from_millis(PERMISSION_REQUEST_TIMEOUT_MS),
            )
            .await;
            let response = match response {
                Ok(response) => response,
                Err(error) => {
                    operit_util::AppLogger::AppLogger::e(
                        "OperitFlutterBridge",
                        &format!("tool permission request failed: {error}"),
                    );
                    return PermissionRequestResult::ERROR(error);
                }
            };
            match response.as_str() {
                "allow" => PermissionRequestResult::ALLOW,
                "allow_session" => PermissionRequestResult::ALLOW_SESSION,
                "deny" => PermissionRequestResult::DENY,
                other => {
                    operit_util::AppLogger::AppLogger::e(
                        "OperitFlutterBridge",
                        &format!("unknown tool permission response result: {other}"),
                    );
                    PermissionRequestResult::ERROR(format!("Unknown tool permission response result: {other}"))
                }
            }
        });
}

/// Converts a typed tool into the owner permission request schema.
fn tool_to_permission_payload(tool: &AITool) -> RuntimeHostInteractionToolPermissionTool {
    RuntimeHostInteractionToolPermissionTool {
        name: tool.name.clone(),
        parameters: tool
            .parameters
            .iter()
            .map(
                |parameter| RuntimeHostInteractionToolPermissionToolParameter {
                    name: parameter.name.clone(),
                    value: parameter.value.clone(),
                },
            )
            .collect(),
    }
}

/// Reads the host clock for bridge-owned request identifiers.
pub(crate) fn current_time_millis_u64() -> u64 {
    operit_host_api::TimeUtils::currentTimeMillisU128().min(u64::MAX as u128) as u64
}

/// Forwards every dispatch to the currently attached identity's gateway
/// client, so a live identity switch only swaps the inner handle while
/// in-flight calls and streams keep the client they were created with.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct SwitchingGatewayClient {
    current: std::sync::RwLock<Arc<dyn CoreLinkSharedClient + Send + Sync>>,
}

#[cfg(not(target_arch = "wasm32"))]
impl SwitchingGatewayClient {
    pub(crate) fn new(inner: Arc<dyn CoreLinkSharedClient + Send + Sync>) -> Self {
        Self {
            current: std::sync::RwLock::new(inner),
        }
    }

    /// Swaps every later dispatch to `next`.
    pub(crate) fn replace(&self, next: Arc<dyn CoreLinkSharedClient + Send + Sync>) {
        *self
            .current
            .write()
            .expect("gateway client lock must not be poisoned") = next;
    }

    fn currentClient(&self) -> Arc<dyn CoreLinkSharedClient + Send + Sync> {
        self.current
            .read()
            .expect("gateway client lock must not be poisoned")
            .clone()
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[async_trait::async_trait(?Send)]
impl CoreLinkSharedClient for SwitchingGatewayClient {
    async fn call(&self, request: CoreCallRequest) -> CoreCallResponse {
        let current = self.currentClient();
        current.call(request).await
    }

    #[allow(non_snake_case)]
    async fn watchSnapshot(
        &self,
        request: operit_link::CoreWatchRequest,
    ) -> Result<operit_link::CoreEvent, operit_link::CoreLinkError> {
        let current = self.currentClient();
        current.watchSnapshot(request).await
    }

    async fn watch(
        &self,
        request: operit_link::CoreWatchRequest,
    ) -> Result<operit_link::CoreEventStream, operit_link::CoreLinkError> {
        let current = self.currentClient();
        current.watch(request).await
    }

    async fn openPush(
        &self,
        request: operit_link::CorePushRequest,
    ) -> Result<Box<dyn operit_link::CoreLinkPushSession>, operit_link::CoreLinkError> {
        let current = self.currentClient();
        current.openPush(request).await
    }
}

#[cfg(all(test, unix, not(target_env = "ohos")))]
mod switching_gateway_client_bench {
    use super::SwitchingGatewayClient;
    use operit_link::{
        CoreCallRequest, CoreCallResponse, CoreEvent, CoreEventStream, CoreLinkError,
        CoreLinkPushSession, CoreLinkSharedClient, CorePushRequest, CoreValue, CoreWatchRequest,
    };
    use std::sync::Arc;
    use std::time::Instant;

    /// Returns immediately; isolates the wrapper's own cost from any transport.
    struct InstantClient;

    #[async_trait::async_trait(?Send)]
    impl CoreLinkSharedClient for InstantClient {
        async fn call(&self, request: CoreCallRequest) -> CoreCallResponse {
            CoreCallResponse::ok(request.requestId, CoreValue::Null)
        }

        #[allow(non_snake_case)]
        async fn watchSnapshot(
            &self,
            _request: CoreWatchRequest,
        ) -> Result<CoreEvent, CoreLinkError> {
            Err(CoreLinkError::new("BENCH", "unused"))
        }

        async fn watch(
            &self,
            _request: CoreWatchRequest,
        ) -> Result<CoreEventStream, CoreLinkError> {
            Err(CoreLinkError::new("BENCH", "unused"))
        }

        async fn openPush(
            &self,
            _request: CorePushRequest,
        ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
            Err(CoreLinkError::new("BENCH", "unused"))
        }
    }

    fn bench_request() -> CoreCallRequest {
        let target = operit_proxy_local::LocalCoreProxy::generatedTargetForSchema("application")
            .expect("generated application target");
        CoreCallRequest::new(
            "bench-call".to_string(),
            target,
            "getAiPermissionMode".to_string(),
            CoreValue::emptyMap(),
        )
    }

    #[tokio::test]
    #[ignore = "wrapper overhead benchmark; run explicitly with --ignored --nocapture"]
    async fn switching_wrapper_overhead_bench() {
        let rounds = 200_000;
        let request = bench_request();
        let direct = Arc::new(InstantClient) as Arc<dyn CoreLinkSharedClient + Send + Sync>;
        let started = Instant::now();
        for _ in 0..rounds {
            let _ = direct.call(request.clone()).await;
        }
        let direct_ns = started.elapsed().as_nanos() as f64 / rounds as f64;

        let wrapper = SwitchingGatewayClient::new(Arc::new(InstantClient));
        let started = Instant::now();
        for _ in 0..rounds {
            let _ = wrapper.call(request.clone()).await;
        }
        let wrapped_ns = started.elapsed().as_nanos() as f64 / rounds as f64;

        println!("direct dyn-client call    {direct_ns:7.1} ns/call");
        println!("through SwitchingGateway  {wrapped_ns:7.1} ns/call");
        println!("wrapper overhead          {:7.1} ns/call", wrapped_ns - direct_ns);
    }
}
