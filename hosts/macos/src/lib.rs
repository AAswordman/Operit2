#![allow(non_snake_case)]
#[cfg(target_os = "macos")]
#[path = "../../common/ui_automation.rs"]
mod ui_automation;
#[cfg(target_os = "macos")]
mod window_preview;

#[cfg(all(test, target_os = "macos"))]
#[path = "../tests/surface_control.rs"]
mod surface_control_tests;

#[cfg(target_os = "macos")]
pub use operit_host_apple_native::AppleServiceDiscoveryHost as MacosServiceDiscoveryHost;

#[cfg(all(feature = "daemon", target_os = "macos"))]
#[path = "../../unix/daemon.rs"]
pub mod daemon;

#[cfg(target_os = "macos")]
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::sync::Arc;

#[cfg(target_os = "macos")]
use operit_host_api::HostManager::HostManager;

pub use operit_host_apple_native::{
    AppleAudioPlaybackHost as MacosAudioPlaybackHost, AppleBluetoothHost as MacosBluetoothHost,
    AppleFileSystemHost as MacosFileSystemHost,
    AppleHostJavaScriptRuntimeHost as MacosHostJavaScriptRuntimeHost,
    AppleHostRuntimeEventHost as MacosHostRuntimeEventHost,
    AppleHostRuntimeEventSchedulerHost as MacosHostRuntimeEventSchedulerHost,
    AppleHostRuntimeTaskSchedulerHost as MacosHostRuntimeTaskSchedulerHost,
    AppleHttpHost as MacosHttpHost, AppleLocalInferenceCommand as MacosLocalInferenceCommand,
    AppleLocalInferenceHost as MacosLocalInferenceHost, AppleMusicCommand as MacosMusicCommand,
    AppleRuntimeStorageHost as MacosRuntimeStorageHost,
    AppleSystemOperationHost as MacosSystemOperationHost, AppleTerminalHost as MacosTerminalHost,
    AppleTtsPlaybackCommand as MacosTtsPlaybackCommand,
    AppleTtsPlaybackHost as MacosTtsPlaybackHost, AppleTtsSynthesisHost as MacosTtsSynthesisHost,
};

pub use operit_host_apple_native::ApplePluginSdkIpcHost as MacosPluginSdkIpcHost;

#[cfg(target_os = "macos")]
pub use operit_host_apple_native::{
    AppleBrowserAutomationHost as MacosBrowserAutomationHost,
    AppleManagedRuntimeHost as MacosManagedRuntimeHost, AppleWebVisitHost as MacosWebVisitHost,
};

/// Creates the macOS-owned runtime host manager for explicit storage roots.
#[cfg(target_os = "macos")]
pub fn createRuntimeHostManager(
    runtimeRoot: PathBuf,
    workspaceRoot: PathBuf,
    webVisitHost: Arc<dyn operit_host_api::WebVisitHost>,
) -> HostManager {
    let preview_directory = runtimeRoot.join("native/window-preview");
    let archiveStagingHost = Arc::new(operit_host_native_common::NativeArchiveStagingHost::new(
        runtimeRoot.clone(),
    ));
    let runtimeStorageHost = Arc::new(MacosRuntimeStorageHost::new(runtimeRoot, workspaceRoot));
    let runtimeStorageWriteHost = runtimeStorageHost.clone();
    let runtimeSqliteHost = runtimeStorageHost.clone();
    let hostSecretStore = runtimeStorageHost.clone();
    HostManager::withFileSystemWebVisitSystemOperationAndManagedRuntimeHosts(
        Arc::new(MacosFileSystemHost::new()),
        webVisitHost,
        Arc::new(MacosHttpHost::new()),
        Arc::new(MacosSystemOperationHost::new()),
        Arc::new(MacosManagedRuntimeHost::new()),
        runtimeStorageHost,
        runtimeSqliteHost,
    )
    .withLocalInferenceHost(Arc::new(operit_host_local_inference::NativeLocalInferenceHost::new()))
    .withUiAutomationHost(Arc::new(mac_automation_host(preview_directory)))
    .withHostSecretStore(hostSecretStore)
    .withWebSocketHost(Arc::new(MacosHttpHost::new()))
    .withHttpServerHost(Arc::new(operit_host_native_common::NativeHttpServerHost))
    .withTcpHost(Arc::new(operit_host_native_common::NativeTcpHost))
    .withIceHost(Arc::new(operit_host_native_common::NativeIceHost))
    .withSerialPortHost(Arc::new(operit_host_native_common::NativeSerialPortHost))
    .withArchiveStagingHost(archiveStagingHost)
    .withRuntimeStorageWriteHost(runtimeStorageWriteHost)
    .withHostRuntimeEventHost(Arc::new(MacosHostRuntimeEventHost::new()))
    .withHostRuntimeEventSchedulerHost(Arc::new(MacosHostRuntimeEventSchedulerHost::new()))
    .withHostJavaScriptRuntimeHost(Arc::new(MacosHostJavaScriptRuntimeHost::new()))
    .withServiceDiscoveryHost(Arc::new(operit_host_apple_native::AppleServiceDiscoveryHost::default()))
    .withHostRuntimeTaskSchedulerHost(Arc::new(MacosHostRuntimeTaskSchedulerHost::new()))
    .withPluginSdkIpcHost(Arc::new(MacosPluginSdkIpcHost::new()))
}

/// Keep a stable executable path per channel. On macOS a long-lived still
/// capture worker and a preview launched from the same path can interrupt
/// each other's replayd connection, even though their pipes are independent.
#[cfg(target_os = "macos")]
fn mac_automation_host(directory: PathBuf) -> ui_automation::ScriptUiAutomationHost {
    let channel = |role: &str| {
        let path = directory.join(role);
        Arc::new(move || window_preview::command(&path))
    };
    ui_automation::ScriptUiAutomationHost::from_command(channel("automation"))
        .with_surface_input(channel("input"))
        .with_surface_capture(channel("capture"))
        .with_shared_window_previews(channel("preview"))
        .with_surface_video(Arc::new(move |slot| window_preview::command(&directory.join(format!("video-{slot}")))))
}
