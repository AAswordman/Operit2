#![allow(non_snake_case)]
#![recursion_limit = "256"]

extern crate self as operit_proxy_local;

use async_trait::async_trait;
use operit_host_api::HostManager::HostManager;
use operit_host_api::RuntimeStorageHost;
use operit_link::{
    CoreCallRequest, CoreCallResponse, CoreEvent, CoreEventKind, CoreEventStream, CoreLinkClient,
    CoreLinkError, CoreLinkPushSession, CoreLinkSharedClient, CoreValue, CoreWatchRequest,
};
use operit_proxy_bridge::{LocalApplicationBridgeTarget, LocalApplicationSharedClient};
pub use operit_rslink_runtime::{CoreReverseStreamSession, CoreStreamPool};
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_runtime::core::chat::ChatRuntimeHolder::ChatRuntimeHolder;
use operit_tools::runtime_support::{
    CoreNodeToolRuntime, CoreRouteChangeHandler, ToolRuntimeSupport,
};
use std::sync::Arc;
use tokio::sync::Mutex;

#[cfg(not(target_arch = "wasm32"))]
mod command_stream;

include!(concat!(env!("OUT_DIR"), "/generated_core_dispatch.rs"));

mod generated_plugin_sdk_surface {
    include!(concat!(env!("OUT_DIR"), "/plugin_sdk_surface.rs"));
}

/// Returns the SDK route surface generated from explicit source annotations.
pub fn pluginSdkSurface() -> operit_plugin_sdk_ipc::PluginSdkSurface {
    generated_plugin_sdk_surface::pluginSdkSurface()
}

#[derive(Clone)]
pub struct LocalCoreProxy {
    peerServices: Arc<std::sync::OnceLock<operit_node_runtime::NodeServices::NodeServices>>,
    application: Arc<Mutex<OperitApplication>>,
    // Factory access shares live services without contending with application calls.
    applicationServices: Arc<OperitApplication>,
    applicationSharedClient: Arc<arc_swap::ArcSwap<std::sync::Weak<LocalApplicationSharedClient<Self>>>>,
    // Retains the shared command view; its executor holds only a Weak reference.
    #[cfg(not(target_arch = "wasm32"))]
    _coreCommandRuntime: Option<Arc<OperitApplication>>,
    chatRuntimeHolder: Arc<tokio::sync::Mutex<ChatRuntimeHolder>>,
    spaceRuntime: Arc<operit_node_runtime::SpaceRuntime::SpaceRuntime>,
    hostManager: HostManager,
    toolRuntimeSupport: Arc<dyn ToolRuntimeSupport>,
    deviceToolService: Arc<dyn operit_tools::tools::DeviceTools::DeviceToolService>,
    toolPkgShutdown: Arc<dyn Fn() + Send + Sync>,
    coreStreamPool: Arc<CoreStreamPool>,
}

impl LocalCoreProxy {
    /// Creates the attachment sink used by generated Flow and State watchers.
    fn streamAttachmentAdopter(
        &self,
    ) -> Arc<dyn Fn(Vec<operit_link::CoreStreamAttachment>) + Send + Sync> {
        let pool = self.coreStreamPool.clone();
        Arc::new(move |attachments| {
            pool.adoptAll(attachments);
        })
    }

    /// Returns this application's incoming device tool service.
    pub fn deviceToolService(&self) -> Arc<dyn operit_tools::tools::DeviceTools::DeviceToolService> {
        self.deviceToolService.clone()
    }
    pub fn bindDeviceToolRuntime(&self, runtime: Arc<dyn operit_tools::tools::DeviceTools::DeviceToolRuntime>) -> Result<(), String> {
        self.toolRuntimeSupport.bindDeviceToolRuntime(runtime)
    }
    /// Installs network commands using the live services supplied by Core composition.
    pub fn bindCoreLinkCommandHandler(&self, handler: operit_tools::runtime_support::CoreLinkCommandHandler) -> Result<(), String> {
        self.toolRuntimeSupport.bindCoreLinkCommandHandler(handler)
    }
    /// Returns the host manager captured by this local proxy.
    pub fn hostManager(&self) -> &HostManager {
        &self.hostManager
    }
    /// Resolves one generated schema key to its stable string target.
    #[allow(non_snake_case)]
    pub fn generatedTargetForSchema(schema: &str) -> Option<&'static str> {
        generated_target_for_schema(schema)
    }

    /// Returns the generated local object ID for one concrete runtime type.
    pub fn generatedTargetForType(typeName: &str) -> Option<&'static str> {
        generated_target_for_type(typeName)
    }

    /// Installs the server-side CoreNode tool capability without taking the application dispatch lock.
    #[allow(non_snake_case)]
    pub fn bindCoreNodeToolRuntime(
        &self,
        runtime: Arc<dyn CoreNodeToolRuntime>,
    ) -> Result<(), CoreLinkError> {
        self.toolRuntimeSupport
            .bindCoreNodeToolRuntime(runtime)
            .map_err(CoreLinkError::internal)
    }

    /// Installs the route change controller used after a completed AI turn.
    #[allow(non_snake_case)]
    pub fn bindCoreRouteChangeHandler(
        &self,
        handler: CoreRouteChangeHandler,
    ) -> Result<(), String> {
        self.toolRuntimeSupport.bindCoreRouteChangeHandler(handler)
    }

    /// Opens one caller-owned input stream directly on this local Core proxy.
    #[allow(non_snake_case)]
    pub fn openPushLocal(
        &self,
        request: operit_link::CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        Ok(Box::new(self.openReverseStream(request)?))
    }

    /// Reports whether a push request is a generated reverse-stream method.
    #[allow(non_snake_case)]
    pub fn isReverseStreamRequest(&self, request: &operit_link::CorePushRequest) -> bool {
        generated_is_reverse_stream_request(request)
    }
    /// Opens one generated reverse stream selected by its proxy schema declaration.
    #[allow(non_snake_case)]
    pub fn openReverseStream(
        &self,
        request: operit_link::CorePushRequest,
    ) -> Result<CoreReverseStreamSession, CoreLinkError> {
        generated_open_reverse_stream(self, request)
    }
    /// Creates a local link client backed by an in-process application.
    pub fn new(#[allow(unused_mut)] mut application: OperitApplication) -> Self {
        #[cfg(not(target_arch = "wasm32"))]
        let coreCommandRuntime = Self::installCoreCommandExecutor(&mut application);
        let toolRuntimeSupport = application.toolHandler.runtimeSupport();
        let deviceToolService = Arc::new(application.toolHandler.clone());
        let chatRuntimeHolder = application.chatRuntimeHolder.clone();
        let spaceRuntime = Arc::new(operit_node_runtime::SpaceRuntime::SpaceRuntime::new(
            chatRuntimeHolder.clone(),
        ));
        let toolPkgShutdown = Arc::new(application.toolHandler.getOrCreatePackageManager().load_full().executionEngineShutdown());
        Self {
            peerServices: Arc::new(std::sync::OnceLock::new()),
            hostManager: application.hostManager.clone(),
            toolRuntimeSupport,
            deviceToolService,
            toolPkgShutdown,
            applicationServices: Arc::new(application.sharedCoreCommandRuntime()),
            application: Arc::new(Mutex::new(application)),
            applicationSharedClient: Arc::new(arc_swap::ArcSwap::from_pointee(std::sync::Weak::new())),
            #[cfg(not(target_arch = "wasm32"))]
            _coreCommandRuntime: coreCommandRuntime,
            chatRuntimeHolder,
            spaceRuntime,
            coreStreamPool: Arc::new(CoreStreamPool::new()),
        }
    }

    /// Releases container-owned workers without taking the asynchronous application lock.
    #[allow(non_snake_case)]
    pub fn shutdownToolPkgExecutionEngines(&self) {
        (self.toolPkgShutdown)();
    }

    /// Binds plugin CLI calls to this application's live services, including Flutter hosts.
    #[cfg(not(target_arch = "wasm32"))]
    fn installCoreCommandExecutor(
        application: &mut OperitApplication,
    ) -> Option<Arc<OperitApplication>> {
        if application.hostManager.coreCommandExecutor.is_some() {
            return None;
        }
        Some(Arc::new_cyclic(
            |runtime: &std::sync::Weak<OperitApplication>| {
                let runtime = runtime.clone();
                let executor: operit_host_api::HostManager::CoreCommandExecutor =
                    Arc::new(move |args| {
                        let runtime = runtime.clone();
                        let executionContext = operit_tools::ToolExecutionManager::ToolExecutionManager::currentToolRuntimeContext();
                        Box::pin(async move {
                            let runtime = runtime.upgrade().ok_or_else(|| {
                                "Core command runtime has been released.".to_string()
                            })?;
                            let scheduler = runtime
                                .hostManager
                                .hostRuntimeTaskSchedulerHost
                                .clone()
                                .ok_or_else(|| {
                                    "Core command execution requires a task scheduler host."
                                        .to_string()
                                })?;
                            let mut commandApplication = runtime.sharedCoreCommandRuntime();
                            let (sender, receiver) = tokio::sync::oneshot::channel();
                            scheduler
                                .scheduleHostRuntimeAsyncTask(
                                    "core-tool-command",
                                    Box::new(move || {
                                        Box::pin(async move {
                                            let command = operit_command_core::run_core_command(
                                                &mut commandApplication,
                                                &args,
                                            );
                                            let result = match executionContext {
                                                Some(context) => operit_tools::ToolExecutionManager::ToolExecutionManager::scopeToolRuntimeContext(context, command).await,
                                                None => command.await,
                                            }
                                            .map(|output| {
                                                format!("{}{}", output.stdout, output.stderr)
                                            });
                                            let _ = sender.send(result);
                                        })
                                    }),
                                )
                                .map_err(|error| error.message)?;
                            receiver
                                .await
                                .map_err(|error| format!("Core command task stopped: {error}"))?
                        })
                    });
                application.hostManager.coreCommandExecutor = Some(executor.clone());
                application.toolHandler.setCoreCommandExecutor(executor);
                application.sharedCoreCommandRuntime()
            },
        ))
    }

    /// Returns mutable access to the hosted local application.
    #[allow(non_snake_case)]
    pub fn localApplicationMut(&mut self) -> &mut OperitApplication {
        Arc::get_mut(&mut self.application)
            .expect("LocalCoreProxy application must not be shared while mutating setup")
            .get_mut()
    }

    /// Returns the runtime storage capability owned by this local core.
    #[allow(non_snake_case)]
    pub fn runtimeStorageHost(&self) -> Arc<dyn RuntimeStorageHost> {
        self.hostManager
            .runtimeStorageHost
            .clone()
            .expect("LocalCoreProxy requires a RuntimeStorageHost")
    }

    /// Returns the runtime holder used by generated local server dispatch.
    pub fn chatRuntimeHolder(&self) -> Arc<tokio::sync::Mutex<ChatRuntimeHolder>> {
        self.chatRuntimeHolder.clone()
    }

    /// Shares the live application client across generated facades without retaining a cycle.
    #[allow(non_snake_case)]
    pub fn localApplicationSharedClient(&self) -> Arc<dyn CoreLinkSharedClient + Send + Sync> {
        let mut current = self.applicationSharedClient.load_full();
        loop {
            if let Some(client) = current.upgrade() {
                return client;
            }
            let client = Arc::new(LocalApplicationSharedClient::new(Arc::new(self.clone()), "core/application"));
            let previous = self.applicationSharedClient.compare_and_swap(&current, Arc::new(Arc::downgrade(&client)));
            if Arc::ptr_eq(&previous, &current) {
                return client;
            }
            current = arc_swap::Guard::into_inner(previous);
        }
    }

    /// Builds the shared node capability container over this Core's Host APIs.
    pub fn coreNodeLocalRuntime(
        &self,
    ) -> operit_node_runtime::CoreNodeRouter::CoreNodeLocalRuntime {
        let proxy = Arc::new(self.clone());
        let sharedClient: Arc<dyn CoreLinkSharedClient + Send + Sync> = proxy.clone();
        let applicationClient = self.localApplicationSharedClient();
        let bindCoreNodeToolRuntime = {
            let proxy = proxy.clone();
            Arc::new(move |runtime| proxy.bindCoreNodeToolRuntime(runtime))
        };
        let openPush = {
            let proxy = proxy.clone();
            Arc::new(move |request| proxy.openPushLocal(request))
        };
        operit_node_runtime::CoreNodeRouter::CoreNodeLocalRuntime::new(
            sharedClient,
            applicationClient,
            self.runtimeStorageHost(),
            Arc::new(LocalCoreProxy::generatedTargetForSchema),
            bindCoreNodeToolRuntime,
            openPush,
            self.spaceRuntime.clone(),
        ).withPeerServices(self.peerServices.clone())
    }

    /// Returns the file-system capability owned by this local core.
    #[allow(non_snake_case)]
    pub fn filesystem(&self) -> Arc<operit_vfs::VisualFileSystem::VisualFileSystem> {
        Arc::new(self.hostManager.vfs().expect("LocalCoreProxy requires VFS"))
    }
}

#[async_trait(?Send)]
impl CoreLinkClient for LocalCoreProxy {
    async fn call(&mut self, request: CoreCallRequest) -> CoreCallResponse {
        CoreLinkSharedClient::call(self, request).await
    }

    #[allow(non_snake_case)]
    async fn watchSnapshot(
        &mut self,
        request: CoreWatchRequest,
    ) -> Result<CoreEvent, CoreLinkError> {
        CoreLinkSharedClient::watchSnapshot(self, request).await
    }

    async fn watch(&mut self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        CoreLinkSharedClient::watch(self, request).await
    }

    #[allow(non_snake_case)]
    async fn openPush(
        &mut self,
        request: operit_link::CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        self.openPushLocal(request)
    }
}

#[async_trait(?Send)]
impl CoreLinkSharedClient for LocalCoreProxy {
    async fn call(&self, request: CoreCallRequest) -> CoreCallResponse {
        let requestId = request.requestId.clone();
        let result = self.dispatchCall(request).await;
        match result {
            Ok(value) => CoreCallResponse::ok(requestId, value),
            Err(error) => CoreCallResponse::err(requestId, error),
        }
    }

    #[allow(non_snake_case)]
    async fn watchSnapshot(&self, request: CoreWatchRequest) -> Result<CoreEvent, CoreLinkError> {
        let context = format!(
            "watchSnapshot request={} object={} property={}",
            request.requestId.0, request.target, request.propertyName
        );
        let (result, attachments) = operit_link::withCoreStreamCapture(
            operit_link::isolation::future(&context, generated_dispatch_core_proxy_watch_snapshot_async(self, request)),
        )
        .await;
        self.adoptCoreStreamAttachments(attachments);
        result.map_err(|mut error| {
            error.message = format!("{} [{context}]", error.message);
            error
        })
    }

    async fn watch(&self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        if request.target == operit_link::CORE_STREAM_TARGET {
            return self.openCoreStreamWatch(request);
        }
        let context = format!(
            "watch request={} object={} property={}",
            request.requestId.0, request.target, request.propertyName
        );
        operit_link::isolation::future(&context, generated_dispatch_core_proxy_watch_async(self, request))
            .await
            .map_err(|mut error| {
                error.message = format!("{} [{context}]", error.message);
                error
            })
    }

    /// Opens one generated reverse stream through the shared local Core client.
    async fn openPush(
        &self,
        request: operit_link::CorePushRequest,
    ) -> Result<Box<dyn operit_link::CoreLinkPushSession>, operit_link::CoreLinkError> {
        self.openPushLocal(request)
    }
}

#[async_trait(?Send)]
impl LocalApplicationBridgeTarget for LocalCoreProxy {
    /// Dispatches one application-owned call without re-entering server service objects.
    async fn callLocalApplication(&self, request: CoreCallRequest) -> CoreCallResponse {
        let requestId = request.requestId.clone();
        let result = self.dispatchCall(request).await;
        match result {
            Ok(value) => CoreCallResponse::ok(requestId, value),
            Err(error) => CoreCallResponse::err(requestId, error),
        }
    }

    /// Reads one application-owned watch snapshot without entering the proxy dispatcher.
    #[allow(non_snake_case)]
    async fn watchLocalApplicationSnapshot(
        &self,
        request: CoreWatchRequest,
    ) -> Result<CoreEvent, CoreLinkError> {
        let propertyName = request.propertyName.clone();
        let target = request.target.clone();
        let mut application = operit_host_api::tracked_lock!("application", self.application);
        let value = generated_dispatch_application_watch_snapshot(&mut application, &request)?;
        Ok(CoreEvent {
            requestId: Some(request.requestId),
            target,
            propertyName,
            kind: CoreEventKind::Snapshot,
            value,
        })
    }

    /// Opens one application-owned watch without entering the proxy dispatcher.
    async fn watchLocalApplication(
        &self,
        request: CoreWatchRequest,
    ) -> Result<CoreEventStream, CoreLinkError> {
        let mut application = operit_host_api::tracked_lock!("application", self.application);
        generated_dispatch_application_watch(
            &mut application,
            request,
            self.streamAttachmentAdopter(),
        )
    }

    /// Opens one generated application input stream through the local reverse-stream dispatcher.
    async fn openLocalApplicationPush(
        &self,
        request: operit_link::CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        self.openPushLocal(request)
    }
}

impl LocalCoreProxy {
    /// Identify replication calls that operate entirely on the shared service handles.
    fn isSynchronizationCall(request: &CoreCallRequest) -> bool {
        request.target == "core/application" && matches!(request.methodName.as_str(),
            "syncClock" | "syncClockDigest" | "syncOperationsSince" | "syncApplyOperations" | "syncConsistency"
            | "syncApplyImmediateBindingOperation"
            | "syncReadSnapshot" | "syncReadCoverage" | "syncStageInitialization" | "syncRepairSnapshot"
            | "syncResetTransactions" | "syncBlobExists" | "syncBlobOffsets" | "syncReadBlobChunk"
            | "syncPrepareChatFiles" | "syncChatContext" | "syncChatReceipt" | "syncChatOperations" | "syncApplyChatOperations")
    }

    /// Leave the caller's poll before entering storage or decoding large replication pages.
    async fn dispatchCall(&self, request: CoreCallRequest) -> Result<CoreValue, CoreLinkError> {
        let background = Self::isSynchronizationCall(&request);
        if !background && !matches!(request.methodName.as_str(),
            "setPreference" | "setPreferences" | "removePreference" | "removePreferences" | "clearPreferences"
            | "prepareChatFileDownload" | "enableChatFileSync") {
            return Box::pin(self.executeCall(request)).await;
        }
        let scheduler = operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost();
        let proxy = self.clone();
        let (mut reply, response) = tokio::sync::oneshot::channel();
        let task: operit_host_api::HostRuntimeAsyncTask = Box::new(move || Box::pin(async move {
            tokio::select! {
                biased;
                _ = reply.closed() => {},
                result = Box::pin(proxy.executeCall(request)) => { let _ = reply.send(result); }
            }
        }));
        if background { scheduler.scheduleSynchronizationTask("core-sync-storage", task) }
        else { scheduler.scheduleHostRuntimeBlockingAsyncTask("core-foreground-storage", task) }
            .map_err(|e| CoreLinkError::internal(e.to_string()))?;
        response.await.map_err(|e| CoreLinkError::internal(e.to_string()))?
    }

    /// Capture stream ownership on the same task as the generated method.
    async fn executeCall(&self, request: CoreCallRequest) -> Result<CoreValue, CoreLinkError> {
        let context = format!("Local request {}::{} [{}]", request.target, request.methodName, request.requestId.0);
        let (result, attachments) = operit_link::withCoreStreamCapture(
            operit_link::isolation::future(&context, Box::pin(generated_dispatch_core_proxy_call(self, request))),
        ).await;
        self.adoptCoreStreamAttachments(attachments);
        result
    }

    /// Executes a watch snapshot through the generated synchronous dispatcher.
    #[allow(non_snake_case)]
    pub fn watchSnapshotSync(&self, request: CoreWatchRequest) -> Result<CoreEvent, CoreLinkError> {
        self.dispatchWatchSnapshot(request)
    }

    /// Opens a watch stream through the generated synchronous dispatcher.
    #[allow(non_snake_case)]
    pub fn watchSync(&self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        self.dispatchWatch(request)
    }

    #[allow(non_snake_case)]
    fn dispatchWatchSnapshot(&self, request: CoreWatchRequest) -> Result<CoreEvent, CoreLinkError> {
        let context = format!("Local watch snapshot {}::{} [{}]", request.target, request.propertyName, request.requestId.0);
        let (result, attachments) = operit_link::withCoreStreamCaptureSync(|| {
            operit_link::isolation::sync(&context, || generated_dispatch_core_proxy_watch_snapshot(self, request))
        });
        self.adoptCoreStreamAttachments(attachments);
        result
    }

    #[allow(non_snake_case)]
    fn dispatchWatch(&self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        if request.target == operit_link::CORE_STREAM_TARGET {
            return self.openCoreStreamWatch(request);
        }
        let context = format!("Local watch {}::{} [{}]", request.target, request.propertyName, request.requestId.0);
        operit_link::isolation::sync(&context, || generated_dispatch_core_proxy_watch(self, request))
    }

    /// Transfers serialized stream sources into this proxy's owned pool.
    fn adoptCoreStreamAttachments(&self, attachments: Vec<operit_link::CoreStreamAttachment>) {
        self.coreStreamPool.adoptAll(attachments);
    }

    /// Opens one anonymous stream source from the proxy-owned stream pool.
    fn openCoreStreamWatch(
        &self,
        request: CoreWatchRequest,
    ) -> Result<CoreEventStream, CoreLinkError> {
        self.coreStreamPool.openCoreStreamWatch(request)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_host_api::HostManager::HostManager;
    use operit_host_native_common::{
        NativeHostJavaScriptRuntimeHost, NativeHostRuntimeTaskSchedulerHost,
        NativeRuntimeStorageHost, PosixFileSystemHost,
    };
    use operit_link::{
        CoreEventKind, CoreStreamAttachment, CoreStreamSource, CORE_STREAM_TARGET,
    };
    use operit_util::RuntimeStorageLayout::{RUNTIME_ROOT_DIR_PATH, WORKSPACE_DIR_PATH};

    use std::collections::BTreeMap;

    /// Keeps factory calls and watches independent of the application lock and stream pool.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn generated_factories_ignore_application_lock_and_open_core_stream_pool() {
        let mut hostManager = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
        let root = std::env::temp_dir().join(format!(
            "operit-proxy-local-generated-dispatch-{}",
            std::process::id()
        ));
        let runtimeRoot = root.join(RUNTIME_ROOT_DIR_PATH);
        let workspaceRoot = root.join(WORKSPACE_DIR_PATH);
        std::fs::create_dir_all(&runtimeRoot).expect("test runtime root must be created");
        std::fs::create_dir_all(&workspaceRoot).expect("test workspace root must be created");

        let storageHost = Arc::new(NativeRuntimeStorageHost::new(runtimeRoot, workspaceRoot));
        operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(storageHost.clone())
            .initialize().await.expect("test identity must be initialized");
        hostManager.runtimeStorageHost = Some(storageHost.clone());
        hostManager.runtimeSqliteHost = Some(storageHost);
        hostManager.hostJavaScriptRuntimeHost =
            Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
        hostManager.hostRuntimeTaskSchedulerHost =
            Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
        let proxy = LocalCoreProxy::new(OperitApplication::newWithContext(hostManager).await);
        let package_manager_id =
            LocalCoreProxy::generatedTargetForSchema("application.packageManager")
                .expect("package manager must be generated");
        let application_guard = proxy.application.lock().await;
        assert!(Arc::ptr_eq(
            &proxy.applicationServices.packageManager(),
            &application_guard.packageManager(),
        ));
        let timeout = std::time::Duration::from_secs(2);
        // The next page may inspect immutable content while the application owns the current page.
        let app = LocalCoreProxy::generatedTargetForSchema("application").unwrap();
        let references = serde_json::json!({"references":[{"contentHash":"0".repeat(64), "size":1}]});
        for (method, expected) in [("syncBlobExists", serde_json::json!([{"Ok":false}])),
            ("syncBlobOffsets", serde_json::json!([0]))] {
            let request = CoreCallRequest::new(method, app, method, operit_link::toCoreValue(&references).unwrap());
            let response = tokio::time::timeout(timeout, CoreLinkSharedClient::call(&proxy, request))
                .await.expect("Blob probes must not wait for the application lock");
            assert_eq!(operit_link::fromCoreValue::<serde_json::Value>(response.result.unwrap()).unwrap(), expected);
        }
        for (method, args) in [
            ("syncClockDigest", serde_json::json!({})),
            ("syncOperationsSince", serde_json::json!({"clock":{"ranges":{}}, "domains":["chat"], "limit":1})),
        ] {
            let request = CoreCallRequest::new(method, app, method, operit_link::toCoreValue(args).unwrap());
            let response = tokio::time::timeout(timeout, CoreLinkSharedClient::call(&proxy, request))
                .await.expect("Sync reads must not wait for the application lock");
            assert!(response.result.is_ok(), "{response:?}");
        }
        for (method, args) in [
            ("getToolPkgNavigationEntries", serde_json::json!({"useEnglish": false})),
            ("getToolPkgUiRoutes", serde_json::json!({"useEnglish": false, "runtime": "compose_dsl"})),
        ] {
            let request = CoreCallRequest::new(
                method, package_manager_id, method, operit_link::toCoreValue(args).unwrap(),
            );
            let response = tokio::time::timeout(timeout, CoreLinkSharedClient::call(&proxy, request))
                .await
                .expect("sidebar catalog calls must not wait for the application lock");
            assert!(response.result.is_ok(), "{response:?}");
        }
        let watch_result = tokio::time::timeout(
            timeout,
            CoreLinkSharedClient::watch(
                &proxy,
                CoreWatchRequest::new(
                    "contended-package-watch",
                    package_manager_id,
                    "__test_missing_property",
                    CoreValue::Map(BTreeMap::new()),
                ),
            ),
        ).await.expect("factory watches must not wait for the application lock");
        drop(application_guard);
        let error = match watch_result {
            Err(error) => error,
            Ok(_) => panic!("unknown property must fail after resolving the factory"),
        };
        assert_eq!(error.code, "WATCH_NOT_FOUND");
        let streamId = "generated-dispatch-core-stream".to_string();
        let source = CoreStreamSource::new(|request| {
            let (sender, receiver) = operit_rslink_runtime::core_event_stream_channel();
            sender
                .send(CoreEvent {
                    requestId: Some(request.requestId.clone()),
                    target: request.target.clone(),
                    propertyName: request.propertyName.clone(),
                    kind: CoreEventKind::Changed,
                    value: CoreValue::String("stream-pool-opened".to_string()),
                })
                .expect("test stream event receiver must stay open");
            sender
                .send(CoreEvent {
                    requestId: Some(request.requestId),
                    target: request.target.clone(),
                    propertyName: request.propertyName,
                    kind: CoreEventKind::Completed,
                    value: CoreValue::Null,
                })
                .expect("test stream completion receiver must stay open");
            Ok(receiver)
        });
        proxy.adoptCoreStreamAttachments(vec![CoreStreamAttachment {
            streamId: streamId.clone(),
            source: Arc::new(source),
        }]);
        let mut args = BTreeMap::new();
        args.insert("streamId".to_string(), CoreValue::String(streamId));

        let mut stream = generated_dispatch_core_proxy_watch_async(
            &proxy,
            CoreWatchRequest::new(
                "generated-dispatch-core-stream-watch",
                CORE_STREAM_TARGET,
                "openCoreStream",
                CoreValue::Map(args),
            ),
        )
        .await
        .expect("generated dispatch must open the core stream pool");
        let event = stream
            .recv()
            .await
            .expect("generated dispatch stream must produce one event");

        assert_eq!(event.kind, CoreEventKind::Changed);
        assert_eq!(
            event.value,
            CoreValue::String("stream-pool-opened".to_string())
        );
    }
}
