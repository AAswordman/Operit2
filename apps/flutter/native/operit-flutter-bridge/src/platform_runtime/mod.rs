//! Platform selection lives here so the factory file reads as one common pipeline.

use std::path::{Path, PathBuf};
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
#[cfg(any(target_os = "android", target_os = "ios", target_env = "ohos"))]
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
pub(crate) fn switch_identity(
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

/// Embedded runtimes own their Core in-process; there is no external gateway to stop.
#[cfg(not(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos")))))]
pub(crate) fn stop_gateway(
    _bridge: &crate::OperitFlutterBridge,
) -> Result<(), String> {
    Err("This runtime has no external gateway to stop".into())
}

/// Requires an identity root rather than deriving or guessing alternate storage locations.
fn identity_base<'a>(root: &'a Path, identity: &str) -> Result<&'a Path, String> {
    if root.file_name().and_then(|name| name.to_str()) != Some(identity) {
        return Err("Runtime and workspace roots must belong to the same identity".into());
    }
    let identities = root.parent().ok_or("Identity root has no parent")?;
    if identities.file_name().and_then(|name| name.to_str()) != Some("identities") {
        return Err("Identity roots must be inside their configured identities directory".into());
    }
    identities
        .parent()
        .ok_or("Identity root has no storage base".into())
}

/// Checks the complete storage profile and database before starting another identity.
#[cfg(not(target_arch = "wasm32"))]
fn check_identity<'a>(
    bridge: &crate::OperitFlutterBridge,
    runtime: &'a Path,
    workspace: &Path,
) -> Result<&'a str, String> {
    let identity = runtime.file_name().and_then(|name| name.to_str())
        .ok_or("Identity runtime root must name an identity")?;
    let initial = &bridge.startup;
    let original = initial.runtimeRoot.file_name().and_then(|name| name.to_str())
        .ok_or("Initial runtime root must name an identity")?;
    if identity_base(runtime, identity)? != identity_base(&initial.runtimeRoot, original)?
        || identity_base(workspace, identity)? != identity_base(&initial.workspaceRoot, original)?
    {
        return Err("Live identity switching must retain its configured storage profile".into());
    }
    operit_host_data_rescue::bootstrap::check_identity(runtime, workspace)?;
    Ok(identity)
}

/// Keeps the owner, scheduler and Flutter connections alive across embedded Core changes.
#[cfg(any(target_os = "android", target_os = "ios", target_env = "ohos"))]
pub(crate) async fn switch_embedded_identity(
    bridge: &crate::OperitFlutterBridge,
    runtime: &Path,
    workspace: &Path,
) -> Result<String, String> {
    let _switch = bridge.identitySwitch.lock().await;
    let identity = check_identity(bridge, runtime, workspace)?;
    let active = bridge.localCore.application().ok_or("Missing embedded Core owner")?;
    let (core, device) = embedded_core(&BridgeStartup {
        runtimeRoot: runtime.to_owned(),
        workspaceRoot: workspace.to_owned(),
        metadata: bridge.startup.metadata.clone(),
    }).await?;
    let next = crate::OperitFlutterBridge::startApplication(core, device, Some(&active)).await?;
    bridge.platform.beforeShutdown(bridge);
    bridge.localCore.replaceApplication(next);
    Ok(identity.to_owned())
}

/// Attaches desktop frontends to the App-owned identity gateway.
#[cfg(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos"))))]
pub(crate) fn start_core(
    startup: BridgeStartup,
) -> Result<crate::OperitFlutterBridge, String> {
    let client = desktop_gateway::connect(&startup, selected::gateway_executable()?)?;
    crate::OperitFlutterBridge::start_gateway_client(client, startup)
}

/// Constructs the embedded Core on platforms without desktop gateway attachment.
#[cfg(not(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos")))))]
pub(crate) async fn start_core(
    startup: BridgeStartup,
) -> Result<crate::OperitFlutterBridge, String> {
    let (core, device) = embedded_core(&startup).await?;
    crate::OperitFlutterBridge::start(core, device, startup).await
}

/// Assembles the platform hosts for exactly one pair of identity roots.
#[cfg(not(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos")))))]
async fn embedded_core(
    startup: &BridgeStartup,
) -> Result<(operit_proxy_local::LocalCoreProxy, operit_link::LinkDeviceInfo), String> {
    let context = operit_runtime::services::OwnerViewHosts::installOwnerViewHosts(
        selected::create_host_context(startup)?,
    ).map_err(|error| error.to_string())?;
    let device = selected::startup_device_info(&context, &startup.metadata)?;
    Ok((
        operit_proxy_local::LocalCoreProxy::new(
            Box::pin(
                operit_runtime::core::application::OperitApplication::OperitApplication::newWithContext(context),
            ).await,
        ),
        device,
    ))
}
