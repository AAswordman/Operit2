//! Platform selection lives here so the factory file reads as one common pipeline.

use std::path::PathBuf;
use std::sync::Arc;

use operit_host_api::HostManager::HostManager;
use operit_link::LinkDeviceInfo;

use super::{BridgeStartup, StartupMetadata};

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "ios")]
mod ios;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_env = "ohos")]
mod ohos;
#[cfg(target_arch = "wasm32")]
mod web;
#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "android")]
use android as selected;
#[cfg(target_os = "ios")]
use ios as selected;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
use linux as selected;
#[cfg(target_os = "macos")]
use macos as selected;
#[cfg(target_env = "ohos")]
use ohos as selected;
#[cfg(target_arch = "wasm32")]
use web as selected;
#[cfg(target_os = "windows")]
use windows as selected;

/// Creates the host bundle for the one target selected by the compiler.
pub(crate) fn create_host_context(startup: &BridgeStartup) -> Result<HostManager, String> {
    selected::create_host_context(startup)
}

/// Reads startup identity from the selected host or owner boundary.
pub(crate) fn startup_device_info(
    context: &HostManager,
    metadata: &StartupMetadata,
) -> Result<LinkDeviceInfo, String> {
    selected::startup_device_info(context, metadata)
}

/// Resolves storage roots through the selected host contract.
pub(crate) fn default_native_storage_roots() -> Result<(PathBuf, PathBuf), String> {
    selected::default_native_storage_roots()
}

/// Installs owner media capabilities shared by mobile owner integrations.
pub(crate) fn install_owner_media(context: HostManager, system_speech: bool) -> HostManager {
    use crate::FlutterOwnerCapabilities::{FlutterAudioPlaybackHost, FlutterTtsPlaybackHost};

    context
        .withAudioPlaybackHost(Arc::new(FlutterAudioPlaybackHost))
        .withTtsPlaybackHost(Arc::new(FlutterTtsPlaybackHost {
            systemSpeech: system_speech,
        }))
}

/// Releases registrations that belong to the selected host boundary.
pub(crate) fn release_host() {
    selected::release_host();
}

/// Creates a minimal secret-store adapter through the selected Host distribution.
pub(crate) fn rescue_secret_store(
    root: &std::path::Path,
) -> Result<Option<std::sync::Arc<dyn operit_host_api::HostSecretStore>>, String> {
    selected::rescue_secret_store(root)
}

#[cfg(all(
    unix,
    not(any(target_os = "android", target_os = "ios", target_env = "ohos"))
))]
mod desktop_gateway;

/// Admits and switches a desktop identity while preserving the bridge transport.
#[cfg(all(
    unix,
    not(any(target_os = "android", target_os = "ios", target_env = "ohos"))
))]
pub(crate) fn switch_gateway_identity(
    bridge: &crate::OperitFlutterBridge,
    runtime: &std::path::Path,
    workspace: &std::path::Path,
) -> Result<String, String> {
    desktop_gateway::switch_identity(bridge, runtime, workspace)
}

/// Rejects live switching for embedded runtimes whose lifecycle requires a restart.
#[cfg(not(all(
    unix,
    not(any(target_os = "android", target_os = "ios", target_env = "ohos"))
)))]
pub(crate) fn switch_gateway_identity(
    _bridge: &crate::OperitFlutterBridge,
    _runtime: &std::path::Path,
    _workspace: &std::path::Path,
) -> Result<String, String> {
    Err("This runtime uses restart-based identity switching".into())
}

/// Attaches Unix desktop frontends to the App-owned identity gateway.
#[cfg(all(
    unix,
    not(any(target_os = "android", target_os = "ios", target_env = "ohos"))
))]
pub(crate) fn start_core(
    startup: &BridgeStartup,
    context: HostManager,
) -> Result<crate::OperitFlutterBridge, String> {
    let client = desktop_gateway::connect(startup, selected::gateway_executable()?)?;
    crate::OperitFlutterBridge::start_gateway_client(
        client,
        context,
        (startup.runtimeRoot.clone(), startup.workspaceRoot.clone()),
    )
}

/// Constructs the embedded Core on platforms without desktop gateway attachment.
#[cfg(not(all(
    unix,
    not(any(target_os = "android", target_os = "ios", target_env = "ohos"))
)))]
pub(crate) fn start_core(
    startup: &BridgeStartup,
    context: HostManager,
) -> Result<crate::OperitFlutterBridge, String> {
    let device = selected::startup_device_info(&context, &startup.metadata)?;
    crate::OperitFlutterBridge::start(
        operit_proxy_local::LocalCoreProxy::new(
            operit_runtime::core::application::OperitApplication::OperitApplication::newWithContext(
                context,
            ),
        ),
        device,
    )
}

/// Captures the current client before queueing work on a native bridge.
pub(crate) fn dispatch_client(
    bridge: &crate::OperitFlutterBridge,
) -> Arc<dyn operit_link::CoreLinkSharedClient + Send + Sync> {
    match &bridge.gatewayClient {
        Some(client) => client.currentClient(),
        None => bridge.localCore.clone(),
    }
}
