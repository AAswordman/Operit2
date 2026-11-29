use operit_core_application::CoreApplication;
use operit_host_api::HostManager::HostManager;
use operit_proxy_local::{GeneratedCoreProxy, LocalCoreProxy};
use std::ops::{Deref, DerefMut};

use crate::create_cli_core_application;
pub(crate) use crate::gateway::GatewayCoreLinkClient;
use async_trait::async_trait;
use operit_link::{
    CoreCallRequest, CoreCallResponse, CoreEvent, CoreEventStream, CoreLinkClient, CoreLinkError,
    CoreLinkPushSession, CoreLinkSharedClient, CoreWatchRequest,
};

/// Owns a shared local Core proxy while satisfying the generated mutable client surface.
#[derive(Clone)]
pub(crate) struct SharedLocalCore(pub(crate) std::sync::Arc<LocalCoreProxy>);

#[async_trait(?Send)]
impl CoreLinkClient for SharedLocalCore {
    async fn call(&mut self, request: CoreCallRequest) -> CoreCallResponse {
        CoreLinkSharedClient::call(self.0.as_ref(), request).await
    }

    #[allow(non_snake_case)]
    async fn watchSnapshot(
        &mut self,
        request: CoreWatchRequest,
    ) -> Result<CoreEvent, CoreLinkError> {
        CoreLinkSharedClient::watchSnapshot(self.0.as_ref(), request).await
    }

    async fn watch(&mut self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        CoreLinkSharedClient::watch(self.0.as_ref(), request).await
    }

    /// Opens an input stream through the same shared Core client used by calls and watches.
    #[allow(non_snake_case)]
    async fn openPush(
        &mut self,
        request: operit_link::CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        CoreLinkSharedClient::openPush(self.0.as_ref(), request).await
    }
}

/// Where a CLI proxy executes: the in-process Core, or the identity's gateway.
#[derive(Clone)]
pub(crate) enum CliCoreBackend {
    Local(SharedLocalCore),
    Remote(GatewayCoreLinkClient),
}

#[async_trait(?Send)]
impl CoreLinkClient for CliCoreBackend {
    async fn call(&mut self, request: CoreCallRequest) -> CoreCallResponse {
        match self {
            CliCoreBackend::Local(shared) => shared.call(request).await,
            CliCoreBackend::Remote(remote) => remote.call(request).await,
        }
    }

    #[allow(non_snake_case)]
    async fn watchSnapshot(
        &mut self,
        request: CoreWatchRequest,
    ) -> Result<CoreEvent, CoreLinkError> {
        match self {
            CliCoreBackend::Local(shared) => shared.watchSnapshot(request).await,
            CliCoreBackend::Remote(remote) => remote.watchSnapshot(request).await,
        }
    }

    async fn watch(&mut self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        match self {
            CliCoreBackend::Local(shared) => shared.watch(request).await,
            CliCoreBackend::Remote(remote) => remote.watch(request).await,
        }
    }

    #[allow(non_snake_case)]
    async fn openPush(
        &mut self,
        request: operit_link::CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        match self {
            CliCoreBackend::Local(shared) => shared.openPush(request).await,
            CliCoreBackend::Remote(remote) => remote.openPush(request).await,
        }
    }
}

pub(crate) struct CliCore {
    proxy: GeneratedCoreProxy<CliCoreBackend>,
    localHostManager: Option<HostManager>,
    _coreApplication: Option<CoreApplication>,
}

/// Creates the local CLI Core and sends generated requests directly to its runtime proxy.
pub(crate) async fn local_cli_core() -> Result<CliCore, String> {
    let coreApplication = create_cli_core_application("client").await?;
    let localClient = coreApplication.localClient();
    let localHostManager = localClient.hostManager().clone();
    Ok(CliCore {
        proxy: GeneratedCoreProxy::new(CliCoreBackend::Local(SharedLocalCore(localClient))),
        localHostManager: Some(localHostManager),
        _coreApplication: Some(coreApplication),
    })
}

/// Attaches to the identity's running gateway when one speaks the proxy protocol,
/// reporting whether the attach succeeded. Falls back to an in-process Core.
pub(crate) async fn cli_core_attached_to_gateway() -> Result<(CliCore, bool), String> {
    if let Some(remote) = GatewayCoreLinkClient::attach().await {
        let pid = GatewayCoreLinkClient::attached_owner_pid().await;
        let core = CliCore {
            proxy: GeneratedCoreProxy::new(CliCoreBackend::Remote(remote)),
            localHostManager: None,
            _coreApplication: None,
        };
        match pid {
            Some(pid) => println!("core: attached to gateway (pid {pid})"),
            None => println!("core: attached to gateway"),
        }
        return Ok((core, true));
    }
    println!("core: local runtime");
    Ok((local_cli_core().await?, false))
}

impl CliCore {
    /// Returns the host context owned by an in-process CLI runtime.
    pub(crate) fn localHostManager(&self) -> Result<&HostManager, String> {
        self.localHostManager
            .as_ref()
            .ok_or_else(|| "this CLI command requires an in-process runtime".to_string())
    }

}

impl Deref for CliCore {
    type Target = GeneratedCoreProxy<CliCoreBackend>;

    fn deref(&self) -> &Self::Target {
        &self.proxy
    }
}

impl DerefMut for CliCore {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.proxy
    }
}
