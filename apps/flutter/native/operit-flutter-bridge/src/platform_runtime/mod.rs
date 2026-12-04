//! Platform selection lives here so the factory file reads as one common pipeline.

use std::path::PathBuf;
use std::sync::Arc;

use operit_host_api::HostManager::HostManager;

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

#[cfg(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos"))))]
mod desktop_gateway;

/// Admits and switches a desktop identity while preserving the bridge transport.
#[cfg(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos"))))]
pub(crate) fn switch_gateway_identity(
    bridge: &crate::OperitFlutterBridge,
    runtime: &std::path::Path,
    workspace: &std::path::Path,
) -> Result<String, String> {
    desktop_gateway::switch_identity(bridge, runtime, workspace)
}

/// Asks the attached desktop identity gateway to shut down (explicit full stop).
#[cfg(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos"))))]
pub(crate) fn stop_gateway(bridge: &crate::OperitFlutterBridge) -> Result<(), String> {
    desktop_gateway::stop_gateway(bridge)
}

/// Rejects live switching for embedded runtimes whose lifecycle requires a restart.
#[cfg(not(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos")))))]
pub(crate) fn switch_gateway_identity(
    _bridge: &crate::OperitFlutterBridge,
    _runtime: &std::path::Path,
    _workspace: &std::path::Path,
) -> Result<String, String> {
    Err("This runtime uses restart-based identity switching".into())
}

/// Embedded runtimes own their Core in-process; there is no external gateway to stop.
#[cfg(not(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos")))))]
pub(crate) fn stop_gateway(
    _bridge: &crate::OperitFlutterBridge,
) -> Result<(), String> {
    Err("This runtime has no external gateway to stop".into())
}

/// Rejects live switching for embedded runtimes whose lifecycle requires a restart.
#[cfg(not(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos")))))]
pub(crate) fn switch_gateway_identity(
    _bridge: &crate::OperitFlutterBridge,
    _runtime: &std::path::Path,
    _workspace: &std::path::Path,
) -> Result<String, String> {
    Err("This runtime uses restart-based identity switching".into())
}

/// Attaches desktop frontends to the App-owned identity gateway.
#[cfg(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos"))))]
pub(crate) fn start_core(
    startup: &BridgeStartup,
) -> Result<crate::OperitFlutterBridge, String> {
    let client = desktop_gateway::connect(startup, selected::gateway_executable()?)?;
    crate::OperitFlutterBridge::start_gateway_client(
        client,
        (startup.runtimeRoot.clone(), startup.workspaceRoot.clone()),
    )
}

/// Constructs the embedded Core on platforms without desktop gateway attachment.
#[cfg(not(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos")))))]
pub(crate) fn start_core(
    startup: &BridgeStartup,
) -> Result<crate::OperitFlutterBridge, String> {
    let context = operit_runtime::services::OwnerViewHosts::installOwnerViewHosts(
        selected::create_host_context(startup)?,
    ).map_err(|error| error.to_string())?;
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
