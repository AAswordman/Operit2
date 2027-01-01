#![allow(non_snake_case)]

use std::sync::Arc;
use operit_node_runtime::NodeServices::NodeServices;

use operit_link::protocol::LinkDeviceInfo;
use operit_host_api::HostManager::HostManager;
use operit_host_api::PluginSdkIpc::PluginSdkIpcEndpoint;
use operit_node_runtime::{
    CoreNodeRouter::{CoreNodeLocalRuntime, CoreNodeRouter},
    RuntimeRemoteLinkService::RuntimeRemoteLinkService,
};
use operit_proxy_local::LocalCoreProxy;
use operit_plugin_sdk_ipc::PluginSdkLinkTarget;
use operit_plugin_sdk_ipc_bridge::OperitPluginSdkIpcBridge;
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_command_core::link::LinkCommandContext;

mod device_tools;
mod device_transport;

type LocalClientConfigurator = Box<dyn FnOnce(&mut LocalCoreProxy) -> Result<(), String> + Send>;

/// Contains the host-provided inputs needed to start one Core tree.
pub struct CoreApplicationConfig {
    pub hostManager: HostManager,
    pub deviceInfo: LinkDeviceInfo,
    startSpaceSync: bool,
    localClientConfigurator: Option<LocalClientConfigurator>,
    nodeServices: Option<NodeServices>,
}

impl CoreApplicationConfig {
    /// Creates a Core application config from host capabilities and device identity.
    pub fn new(hostManager: HostManager, deviceInfo: LinkDeviceInfo) -> Self {
        Self {
            hostManager,
            deviceInfo,
            startSpaceSync: true,
            localClientConfigurator: None,
            nodeServices: None,
        }
    }

    /// 注入应用、CLI 和 Router 共用的节点服务，不在外围创建协议实现。
    pub fn withNodeServices(mut self, services: NodeServices) -> Self {
        self.nodeServices = Some(services);
        self
    }

    /// Selects whether this Core application owns the persistent Space synchronizer.
    #[allow(non_snake_case)]
    pub fn withSpaceSync(mut self, enabled: bool) -> Self {
        self.startSpaceSync = enabled;
        self
    }

    /// Adds a setup hook that runs before the local client is shared by the Core tree.
    #[allow(non_snake_case)]
    pub fn withLocalClientConfigurator(
        mut self,
        configurator: impl FnOnce(&mut LocalCoreProxy) -> Result<(), String> + Send + 'static,
    ) -> Self {
        self.localClientConfigurator = Some(Box::new(configurator));
        self
    }
}

/// Owns the running Core tree and exposes narrow handles to host surfaces.
pub struct CoreApplication {
    localClient: Arc<LocalCoreProxy>,
    nodeRuntime: CoreNodeLocalRuntime,
    nodeRouter: Arc<CoreNodeRouter>,
    deviceInfo: LinkDeviceInfo,
    startSpaceSync: bool,
    accessServices: Arc<RuntimeRemoteLinkService>,
    // Keeps the weak command binding valid only for this application's lifetime.
    linkCommands: Arc<LinkCommandContext>,
    pluginSdkIpcBridge: Option<OperitPluginSdkIpcBridge>,
}

impl CoreApplication {
    /// Starts one Core tree from explicit host and access configuration.
    pub async fn start(config: CoreApplicationConfig) -> Result<Self, String> {
        let startSpaceSync = config.startSpaceSync;
        let nodeServices = config.nodeServices;
        let mut runtimeApplication = Box::pin(OperitApplication::newWithContext(config.hostManager)).await;
        Box::pin(runtimeApplication.onCreate()).await?;
        let mut localClient = LocalCoreProxy::new(runtimeApplication);
        if let Some(configurator) = config.localClientConfigurator {
            configurator(&mut localClient)?;
        }
        let mut application = Self::startWithSharedLocalClientConfigured(
            Arc::new(localClient), config.deviceInfo, startSpaceSync,
        ).await?;
        let services = match nodeServices {
            Some(services) => services,
            None => NodeServices::new(operit_node_runtime::HostRuntimePeerService::HostRuntimePeerService::new(
                Arc::new(application.localClient.hostManager().clone()), &application.nodeRouter, application.deviceInfo.clone())?),
        };
        application.installNodeServices(services).await?;
        application.startPluginSdkIpc()?;
        Ok(application)
    }

    /// Starts one Core tree from a configured local client owned by the caller until this point.
    #[allow(non_snake_case)]
    pub async fn startWithLocalClient(
        localClient: LocalCoreProxy,
        deviceInfo: LinkDeviceInfo,
    ) -> Result<Self, String> {
        Self::startWithSharedLocalClient(Arc::new(localClient), deviceInfo).await
    }

    /// Starts one Core tree from a shared local client handle.
    #[allow(non_snake_case)]
    pub async fn startWithSharedLocalClient(
        localClient: Arc<LocalCoreProxy>,
        deviceInfo: LinkDeviceInfo,
    ) -> Result<Self, String> {
        let application = Self::prepareSharedLocalClient(localClient, deviceInfo).await?;
        application.startPluginSdkIpc()?;
        Ok(application)
    }

    /// Initializes the shared client before exposing its SDK endpoint.
    async fn prepareSharedLocalClient(
        localClient: Arc<LocalCoreProxy>,
        deviceInfo: LinkDeviceInfo,
    ) -> Result<Self, String> {
        let mut application = Self::startWithSharedLocalClientConfigured(localClient, deviceInfo, true).await?;
        let peers = operit_node_runtime::HostRuntimePeerService::HostRuntimePeerService::new(
            Arc::new(application.localClient.hostManager().clone()), &application.nodeRouter, application.deviceInfo.clone())?;
        application.installNodeServices(NodeServices::new(peers)).await?;
        Ok(application)
    }

    /// Transfers the process-wide SDK endpoint and routing to a replacement embedded identity.
    #[allow(non_snake_case)]
    pub async fn replaceWithSharedLocalClient(
        &self,
        client: Arc<LocalCoreProxy>,
        device: LinkDeviceInfo,
    ) -> Result<Self, String> {
        let next = match Self::prepareSharedLocalClient(client, device).await {
            Ok(next) => next,
            Err(error) => {
                operit_link::installCoreRouteRuntime(self.nodeRouter.clone());
                return Err(error);
            }
        };
        if let Some(bridge) = &self.pluginSdkIpcBridge {
            if let Err(error) = bridge.stop() {
                operit_link::installCoreRouteRuntime(self.nodeRouter.clone());
                return Err(error.to_string());
            }
        }
        if let Err(error) = next.startPluginSdkIpc() {
            operit_link::installCoreRouteRuntime(self.nodeRouter.clone());
            if let Some(bridge) = &self.pluginSdkIpcBridge {
                bridge.start().map_err(|restore| format!("{error}; SDK listener restore failed: {restore}"))?;
            }
            return Err(error);
        }
        Ok(next)
    }

    /// Starts one Core tree while explicitly selecting whether its persistence worker is owned here.
    #[allow(non_snake_case)]
    async fn startWithSharedLocalClientConfigured(
        localClient: Arc<LocalCoreProxy>,
        deviceInfo: LinkDeviceInfo,
        startSpaceSync: bool,
    ) -> Result<Self, String> {
        let nodeRuntime = localClient.coreNodeLocalRuntime();
        // Keep membership and device initialization state off the gateway startup stack.
        let nodeRouter = Arc::new(Box::pin(CoreNodeRouter::new(nodeRuntime.clone())).await?);
        nodeRouter.bindDeviceToolService(localClient.deviceToolService())?;
        // Reduced/test hosts may omit task scheduling. Device calls then fail
        // explicitly, while Core startup and synchronous local tools remain available.
        if let Some(scheduler) = localClient.hostManager().hostRuntimeTaskSchedulerHost.clone() {
            localClient.bindDeviceToolRuntime(Arc::new(device_tools::CoreDeviceToolRuntime::new(
                Arc::downgrade(&nodeRouter), scheduler,
            )))?;
        }
        let accessServices = Arc::new(RuntimeRemoteLinkService::newWithRouter(
            nodeRuntime.clone(), (*nodeRouter).clone(),
        ));
        let linkCommands = Arc::new(LinkCommandContext::new(
            (*accessServices).clone(), nodeRuntime.clone(), (*nodeRouter).clone(),
        ));
        localClient.bindCoreLinkCommandHandler(linkCommands.handler())?;
        let deviceInfo = Box::pin(accessServices.initializeDeviceInfo(deviceInfo)).await?;
        let routeChangeServices = Arc::downgrade(&accessServices);
        localClient.bindCoreRouteChangeHandler(Arc::new(
            move |chatId, targetNodeId, resumeContext| {
                let services = routeChangeServices.clone();
                Box::pin(async move {
                    let services = services.upgrade().ok_or("Core network services have stopped")?;
                    services
                        .requestChangeRoute(chatId, targetNodeId, resumeContext)
                        .await
                })
            },
        ))?;
        let pluginSdkIpcBridge = localClient
            .hostManager()
            .pluginSdkIpcHost
            .clone()
            .map(|host| -> Result<OperitPluginSdkIpcBridge, String> {
                let scheduler = localClient.hostManager().hostRuntimeTaskSchedulerHost.clone().ok_or("Plugin SDK IPC requires a Host task scheduler")?;
                let target: Arc<dyn PluginSdkLinkTarget> = nodeRouter.clone();
                Ok(OperitPluginSdkIpcBridge::new(
                    host,
                    scheduler,
                    PluginSdkIpcEndpoint::standard(),
                    target,
                    operit_proxy_local::pluginSdkSurface(),
                ))
            }).transpose()?;
        Ok(Self {
            localClient,
            nodeRuntime,
            nodeRouter,
            deviceInfo,
            startSpaceSync,
            accessServices,
            linkCommands,
            pluginSdkIpcBridge,
        })
    }

    /// Publishes the SDK endpoint after the Core and its node services are ready.
    fn startPluginSdkIpc(&self) -> Result<(), String> {
        if let Some(bridge) = &self.pluginSdkIpcBridge {
            bridge.start().map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    /// Installs shared node services before initializing their persistence synchronizer.
    pub async fn installNodeServices(&mut self, services: NodeServices) -> Result<(), String> {
        self.nodeRouter.installNodeServices(services)?;
        // 同步必须在通信服务注入后启动；不能先启动旧连接管理器填补空缺。
        if self.startSpaceSync {
            self.accessServices.startSpaceSync().await?;
        }
        Ok(())
    }

    /// 未装配核心时明确报错，不把缺失服务伪装成配对成功。
    pub fn nodeServices(&self) -> Result<NodeServices, String> {
        self.nodeRouter.nodeServices().cloned()
    }

    /// Returns the generated local Core client entry point.
    pub fn localClient(&self) -> Arc<LocalCoreProxy> {
        self.localClient.clone()
    }

    /// Returns the local runtime capability handle owned by the node tree.
    pub fn nodeRuntime(&self) -> CoreNodeLocalRuntime {
        self.nodeRuntime.clone()
    }

    /// Returns the router that owns Rust route dispatch for this Core tree.
    pub fn nodeRouter(&self) -> CoreNodeRouter {
        (*self.nodeRouter).clone()
    }

    /// 设备资料和稳定节点身份不再由旧配对仓库持有。
    pub fn deviceInfo(&self) -> &LinkDeviceInfo { &self.deviceInfo }

    pub fn localNodeId(&self) -> String { self.nodeRouter.localNodeId() }

    /// Updates this Core node’s local device presentation.
    pub async fn updateDeviceInfo(&mut self, info: LinkDeviceInfo) -> Result<LinkDeviceInfo, String> {
        self.deviceInfo = self.accessServices.updateDeviceInfo(info).await?;
        Ok(self.deviceInfo.clone())
    }

    /// Returns the Access service facade owned by this Core tree.
    pub fn accessServices(&self) -> RuntimeRemoteLinkService {
        (*self.accessServices).clone()
    }

    /// Stops application-owned global route state.
    pub async fn shutdown(self) {
        let _ = self.accessServices.stopSpaceSync();
        if let Ok(services) = self.nodeServices() {
            let _ = services.peers().stop().await;
        }
        self.shutdownNow();
    }

    /// Stops application-owned global route state from a synchronous host boundary.
    #[allow(non_snake_case)]
    pub fn shutdownNow(self) {
        if let Some(bridge) = &self.pluginSdkIpcBridge {
            let _ = bridge.stop();
        }
        let _ = self.accessServices.stopSpaceSync();
        self.localClient.shutdownToolPkgExecutionEngines();
        operit_link::clearCoreRouteRuntime();
    }
}

impl Drop for CoreApplication {
    /// Releases process-local synchronization ownership when a Core tree is dropped.
    fn drop(&mut self) {
        if let Some(bridge) = &self.pluginSdkIpcBridge {
            let _ = bridge.stop();
        }
        let _ = self.accessServices.stopSpaceSync();
        self.localClient.shutdownToolPkgExecutionEngines();
    }
}

#[cfg(test)]
mod speech_transport_tests;
