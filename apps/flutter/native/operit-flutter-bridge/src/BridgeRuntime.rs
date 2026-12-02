//! Platform-neutral bridge ownership and local Core dispatch.
//! Host assembly and transport execution are selected by PlatformRuntimeFactory.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use operit_core_application::CoreApplication;
use operit_host_api::{HostRuntimeTaskSchedulerHost};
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
    pub(crate) gatewayRoots: Option<(std::path::PathBuf, std::path::PathBuf)>,
    pub(crate) coreApplication: Mutex<Option<CoreApplication>>,
    pub(crate) platform: PlatformBridgeState,
    pub(crate) taskScheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    /// The same client as `localCore` when the bridge attaches to a device
    /// gateway; identity switches swap the client behind this handle. The
    /// in-process and wasm runtimes never attach, so it stays empty there.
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
            gatewayRoots: None,
            coreApplication: Mutex::new(Some(coreApplication)),
            platform: PlatformBridgeState::new(),
            taskScheduler,
            gatewayClient: None,
        })
    }

    /// Starts the bridge as a client of the identity's gateway process; the
    /// Core tree, its storage and its listeners live in the gateway only.
    /// Web builds have no host gateway to attach to, so this exists natively.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn start_gateway_client(
        client: operit_host_native_common::GatewayLinkClient::GatewayCoreLinkClient,
        roots: (std::path::PathBuf, std::path::PathBuf),
    ) -> Result<Self, String> {
        let taskScheduler = Arc::new(operit_host_native_common::NativeHostRuntimeTaskSchedulerHost::new());
        operit_util::AppLogger::AppLogger::i(
            "OperitFlutterBridge",
            "attached to the identity gateway through standard CoreLink",
        );
        let gatewayClient = Arc::new(SwitchingGatewayClient::new(Arc::new(client)));
        Ok(Self {
            localCore: gatewayClient.clone(),
            localCoreProxy: None,
            gatewayRoots: Some(roots),
            coreApplication: Mutex::new(None),
            platform: PlatformBridgeState::new(),
            taskScheduler,
            gatewayClient: Some(gatewayClient),
        })
    }

    /// Executes the same local Core request on every frontend transport.
    pub(crate) async fn callShared(&self, request: CoreCallRequest) -> CoreCallResponse {
        self.prepareCall(request).execute().await
    }

    /// Prepares an owned call without retaining a borrowed ABI handle.
    pub(crate) fn prepareCall(&self, request: CoreCallRequest) -> CoreCallTask {
        CoreCallTask {
            core: self.dispatchClient(),
            request,
        }
    }

    /// Captures the selected dispatch client before handing work to the scheduler.
    pub(crate) fn dispatchClient(&self) -> Arc<dyn CoreLinkSharedClient + Send + Sync> {
        crate::PlatformRuntimeFactory::dispatch_client(self)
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
    let scope = handler.getContext().ownerInteractionScope;
    handler
        .getToolPermissionSystem()
        .setAsyncPermissionRequester(move |tool, description, chatId| {
            let scope = scope.clone();
            async move {
            let Some(chatId) = chatId else {
                return PermissionRequestResult::ERROR(
                    "Tool approval requires a chat context.".into(),
                );
            };
            let response = requestChatToolPermissionAsync(
                &scope,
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
                    PermissionRequestResult::ERROR(format!(
                        "Unknown tool permission response result: {other}"
                    ))
                }
            }
        }});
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
pub(crate) struct SwitchingGatewayClient {
    current: std::sync::RwLock<Arc<dyn CoreLinkSharedClient + Send + Sync>>,
}

impl SwitchingGatewayClient {
    /// Creates a dispatch slot for the initially admitted identity.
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

    /// Captures the client that owns this dispatch and its subsequent stream.
    pub(crate) fn currentClient(&self) -> Arc<dyn CoreLinkSharedClient + Send + Sync> {
        self.current
            .read()
            .expect("gateway client lock must not be poisoned")
            .clone()
    }
}

#[async_trait::async_trait(?Send)]
impl CoreLinkSharedClient for SwitchingGatewayClient {
    /// Preserves encoded replies through the client captured for this identity.
    #[allow(non_snake_case)]
    async fn callOutput(&self, request: CoreCallRequest) -> Result<operit_link::CoreLinkOutput<operit_link::CoreValue>, operit_link::CoreLinkError> {
        self.currentClient().callOutput(request).await
    }

    /// Preserves encoded snapshots without changing the selected runtime owner.
    #[allow(non_snake_case)]
    async fn watchSnapshotOutput(&self, request: operit_link::CoreWatchRequest) -> Result<operit_link::CoreLinkOutput<operit_link::CoreEvent>, operit_link::CoreLinkError> {
        self.currentClient().watchSnapshotOutput(request).await
    }

    /// Captures one identity for the lifetime of the relayed watch source.
    #[allow(non_snake_case)]
    async fn watchOutput(&self, request: operit_link::CoreWatchRequest) -> Result<operit_link::CoreLinkWatchStream, operit_link::CoreLinkError> {
        self.currentClient().watchOutput(request).await
    }

    /// Dispatches one call through the client captured when this future begins.
    async fn call(&self, request: CoreCallRequest) -> CoreCallResponse {
        let current = self.currentClient();
        current.call(request).await
    }

    /// Reads a snapshot through the identity that owns this operation.
    #[allow(non_snake_case)]
    async fn watchSnapshot(
        &self,
        request: operit_link::CoreWatchRequest,
    ) -> Result<operit_link::CoreEvent, operit_link::CoreLinkError> {
        let current = self.currentClient();
        current.watchSnapshot(request).await
    }

    /// Opens a watch without changing the owner of any previously opened stream.
    async fn watch(
        &self,
        request: operit_link::CoreWatchRequest,
    ) -> Result<operit_link::CoreEventStream, operit_link::CoreLinkError> {
        let current = self.currentClient();
        current.watch(request).await
    }

    /// Opens a push stream whose returned session retains its original identity client.
    async fn openPush(
        &self,
        request: operit_link::CorePushRequest,
    ) -> Result<Box<dyn operit_link::CoreLinkPushSession>, operit_link::CoreLinkError> {
        let current = self.currentClient();
        current.openPush(request).await
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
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
        println!(
            "wrapper overhead          {:7.1} ns/call",
            wrapped_ns - direct_ns
        );
    }

    /// Identifies the Core that owns a captured call and its stream.
    struct IdentityClient(&'static str);

    #[async_trait::async_trait(?Send)]
    impl CoreLinkSharedClient for IdentityClient {
        /// Returns the identity attached to this exact client allocation.
        async fn call(&self, request: CoreCallRequest) -> CoreCallResponse {
            tokio::task::yield_now().await;
            CoreCallResponse::ok(request.requestId, operit_link::toCoreValue(self.0).unwrap())
        }

        /// Provides a snapshot tagged with the owning identity.
        async fn watchSnapshot(
            &self,
            request: CoreWatchRequest,
        ) -> Result<CoreEvent, CoreLinkError> {
            Ok(CoreEvent {
                requestId: Some(request.requestId),
                target: request.target,
                propertyName: request.propertyName,
                kind: operit_link::CoreEventKind::Snapshot,
                value: operit_link::toCoreValue(self.0).unwrap(),
            })
        }

        /// Returns a stream whose source remains the admitted identity after switching.
        async fn watch(&self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
            let (sender, stream) = CoreEventStream::channel();
            sender.send(self.watchSnapshot(request).await?).unwrap();
            Ok(stream)
        }

        /// Rejects pushes outside this ownership regression fixture.
        async fn openPush(
            &self,
            _: CorePushRequest,
        ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
            Err(CoreLinkError::new(
                "UNUSED",
                "Push is not part of this fixture",
            ))
        }
    }

    /// Queued requests and existing streams retain their original Core while new work switches.
    #[tokio::test]
    async fn identity_switch_preserves_captured_calls_and_stream_ownership() {
        let slot = SwitchingGatewayClient::new(Arc::new(IdentityClient("first")));
        let captured = slot.currentClient();
        let request = operit_link::CoreWatchRequest::new(
            "watch",
            "core/test",
            "events",
            CoreValue::emptyMap(),
        );
        let mut stream = captured.watch(request.clone()).await.unwrap();
        slot.replace(Arc::new(IdentityClient("second")));
        let old = captured.call(bench_request()).await;
        let new = slot.call(bench_request()).await;
        assert_eq!(
            old.result.unwrap(),
            operit_link::toCoreValue("first").unwrap()
        );
        assert_eq!(
            new.result.unwrap(),
            operit_link::toCoreValue("second").unwrap()
        );
        assert_eq!(
            stream.recv().await.unwrap().value,
            operit_link::toCoreValue("first").unwrap()
        );
        assert_eq!(
            slot.watchSnapshot(request).await.unwrap().value,
            operit_link::toCoreValue("second").unwrap()
        );
    }

    /// Foreign identities cannot acknowledge or answer requests observed on another owner's stream.
    #[tokio::test]
    async fn identity_switch_owner_requests_remain_partitioned() {
        use operit_runtime::services::RuntimeHostInteractionService::*;
        use operit_util::stream::Stream::Stream;
        let first = operit_host_api::HostManager::HostManager {
            ownerInteractionScope: "bridge-owner-first".into(),
            ..Default::default()
        };
        let second = operit_host_api::HostManager::HostManager {
            ownerInteractionScope: "bridge-owner-second".into(),
            ..Default::default()
        };
        let first = RuntimeHostInteractionService::getInstance(&first);
        let second = RuntimeHostInteractionService::getInstance(&second);
        publishOwnerAppNotificationScoped(
            "bridge-owner-first",
            RuntimeHostInteractionAppNotificationPayload {
                notificationType: "test".into(),
                title: "first".into(),
                message: String::new(),
                chatId: None,
                messageTimestamp: None,
            },
        );
        let mut events =
            first.ownerHostInteractionEvents(vec![RuntimeHostInteractionKind::AppNotification]);
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let mut sender = Some(sender);
        let mut collect = |request: RuntimeHostInteractionRequest| {
            assert!(second
                .acknowledgeOwnerHostInteraction(request.requestId.clone())
                .is_err());
            let response = serde_json::from_str::<RuntimeHostInteractionResponse>("{}").unwrap();
            assert!(second
                .respondOwnerHostInteraction(request.requestId.clone(), response)
                .is_err());
            first
                .acknowledgeOwnerHostInteraction(request.requestId)
                .unwrap();
            sender.take().unwrap().send(()).unwrap();
        };
        tokio::select! {
            _ = events.collect(&mut collect) => panic!("Owner stream unexpectedly completed"),
            result = receiver => result.unwrap(),
            _ = tokio::time::sleep(std::time::Duration::from_secs(1)) => panic!("Owner event was not delivered"),
        }
    }

}
