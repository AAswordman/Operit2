use operit_core_application::CoreApplication;
use operit_host_api::HostManager::HostManager;
use operit_proxy_local::{GeneratedCoreProxy, LocalCoreProxy};
use std::future::Future;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use crate::create_cli_core_application;
pub(crate) use crate::gateway::GatewayCoreLinkClient;
use async_trait::async_trait;
use operit_link::{
    CoreCallRequest, CoreCallResponse, CoreEvent, CoreEventStream, CoreLinkClient, CoreLinkError,
    CoreLinkPushSession, CoreLinkSharedClient, CoreWatchRequest,
};

/// Submits independent Core requests to Host workers instead of executing on the carrier loop.
#[derive(Clone)]
pub(crate) struct SharedLocalCore(pub(crate) Arc<LocalCoreProxy>);

impl SharedLocalCore {
    /// Creates non-Send dispatch futures on their Host owner and cancels them with the caller.
    async fn execute<T, F>(
        &self,
        name: String,
        operation: impl FnOnce(Arc<LocalCoreProxy>) -> F + Send + 'static,
    ) -> Result<T, CoreLinkError>
    where
        T: Send + 'static,
        F: Future<Output = Result<T, CoreLinkError>> + 'static,
    {
        let scheduler = self
            .0
            .hostManager()
            .hostRuntimeTaskSchedulerHost
            .as_ref()
            .ok_or_else(|| CoreLinkError::internal("Core dispatch requires a Host task scheduler"))?;
        let client = self.0.clone();
        let force_local = operit_link::coreForceLocal();
        let tool_context =
            operit_tools::ToolExecutionManager::ToolExecutionManager::currentToolRuntimeContext();
        let (mut sender, receiver) = tokio::sync::oneshot::channel();
        let context = name.clone();
        scheduler
            .scheduleHostRuntimeBlockingAsyncTask(&name, Box::new(move || {
                Box::pin(async move {
                    let operation = async move { operation(client).await };
                    let operation = async move {
                        if force_local {
                            operit_link::withCoreForceLocal(operation).await
                        } else {
                            operation.await
                        }
                    };
                    let operation = async move {
                        match tool_context {
                            Some(tool_context) => {
                                operit_tools::ToolExecutionManager::ToolExecutionManager::scopeToolRuntimeContext(tool_context, operation).await
                            },
                            None => operation.await,
                        }
                    };
                    tokio::select! {
                        biased;
                        _ = sender.closed() => {},
                        result = operit_link::isolation::future(&context, operation) => {
                            let _ = sender.send(result);
                        },
                    }
                })
            }))
            .map_err(|error| CoreLinkError::internal(format!("{name}: {error}")))?;
        receiver.await.map_err(|error| {
            CoreLinkError::internal(format!("{name}: dispatch stopped: {error}"))
        })?
    }
}

#[async_trait(?Send)]
impl CoreLinkClient for SharedLocalCore {
    /// Runs one RPC independently of other requests and the gateway listener.
    async fn call(&mut self, request: CoreCallRequest) -> CoreCallResponse {
        let request_id = request.requestId.clone();
        let name = format!(
            "core-call {}::{} [{}]", request.target, request.methodName, request_id.0
        );
        match self
            .execute(name, move |client| async move {
                Ok(CoreLinkSharedClient::call(client.as_ref(), request).await)
            })
            .await
        {
            Ok(response) => response,
            Err(error) => CoreCallResponse::err(request_id, error),
        }
    }

    /// Builds a snapshot on a Host worker without retaining the carrier's executor.
    #[allow(non_snake_case)]
    async fn watchSnapshot(
        &mut self,
        request: CoreWatchRequest,
    ) -> Result<CoreEvent, CoreLinkError> {
        let name = format!(
            "core-snapshot {}::{} [{}]", request.target, request.propertyName, request.requestId.0
        );
        self.execute(name, move |client| async move {
            CoreLinkSharedClient::watchSnapshot(client.as_ref(), request).await
        })
        .await
    }

    /// Opens a subscription independently and transfers its Send stream to the carrier.
    async fn watch(&mut self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        let name = format!(
            "core-watch {}::{} [{}]", request.target, request.propertyName, request.requestId.0
        );
        self.execute(name, move |client| async move {
            CoreLinkSharedClient::watch(client.as_ref(), request).await
        })
        .await
    }

    /// Opens an input stream through the same shared Core client used by calls and watches.
    #[allow(non_snake_case)]
    async fn openPush(
        &mut self,
        request: operit_link::CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        let name = format!(
            "core-push {}::{} [{}]", request.target, request.methodName, request.requestId.0
        );
        self.execute(name, move |client| async move {
            CoreLinkSharedClient::openPush(client.as_ref(), request).await
        })
        .await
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

/// Starts the identity gateway and attaches an interactive CLI client to its sole Core.
pub(crate) async fn cli_core_attached_to_gateway() -> Result<CliCore, String> {
    crate::bootstrap::install_cli_client_scheduler();
    crate::gateway::ensure_started(&[]).await?;
    let remote = crate::gateway::attach_gateway_client().await
        .ok_or("Cannot attach to the gateway; run 'operit2 gateway status'")?;
    Ok(CliCore {
        proxy: GeneratedCoreProxy::new(CliCoreBackend::Remote(remote)),
        localHostManager: None,
        _coreApplication: None,
    })
}

/// Same as [`cli_core_attached_to_gateway`] without terminal announcements,
/// for frontends like ACP that own stdout as a protocol transport.
pub(crate) async fn cli_core_attached_to_gateway_quiet() -> Result<CliCore, String> {
    crate::bootstrap::install_cli_client_scheduler();
    crate::gateway::ensure_started_quiet(&[]).await?;
    let remote = crate::gateway::attach_gateway_client().await
        .ok_or("Cannot attach to the gateway; run 'operit2 gateway status'")?;
    Ok(CliCore {
        proxy: GeneratedCoreProxy::new(CliCoreBackend::Remote(remote)),
        localHostManager: None,
        _coreApplication: None,
    })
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
