#![allow(non_snake_case)]

pub use operit_host_native_common::ServiceDiscovery::ServiceDiscoveryProvider as LinuxServiceDiscoveryHost;

#[cfg(all(feature = "daemon", target_os = "linux"))]
#[path = "../../unix/daemon.rs"]
pub mod daemon;

#[cfg(target_os = "linux")]
use std::path::PathBuf;
#[cfg(target_os = "linux")]
use std::sync::Arc;

#[cfg(target_os = "linux")]
use operit_host_api::HostManager::HostManager;

pub mod bridge;
#[path = "../../common/chromium_browser.rs"]
pub mod chromium_browser;
#[cfg(target_os = "linux")]
#[path = "host_runtime_event.rs"]
pub mod host_runtime_event;
pub mod registry;
pub mod tools;
#[cfg(target_os = "linux")]
#[path = "../../common/ui_automation.rs"]
mod ui_automation;
#[cfg(target_os = "linux")]
mod ui_provider;

#[cfg(target_os = "linux")]
pub use host_runtime_event::LinuxHostRuntimeEventHost;
#[cfg(target_os = "linux")]
pub use operit_host_native_common::NativeHostJavaScriptRuntimeHost as LinuxHostJavaScriptRuntimeHost;
#[cfg(target_os = "linux")]
pub use operit_host_native_common::NativeHostRuntimeEventSchedulerHost as LinuxHostRuntimeEventSchedulerHost;
#[cfg(target_os = "linux")]
pub use operit_host_native_common::NativeHostRuntimeTaskSchedulerHost as LinuxHostRuntimeTaskSchedulerHost;
#[cfg(target_os = "linux")]
pub use plugin_sdk_ipc::LinuxPluginSdkIpcHost;
#[cfg(target_os = "linux")]
mod plugin_sdk_ipc;
pub use tools::audio::LinuxAudioPlaybackHost;
pub use tools::bluetooth::LinuxBluetoothHost;
pub use tools::browser::{LinuxBrowserAutomationHost, LinuxWebVisitHost};
pub use tools::fs::LinuxFileSystemHost;
pub use tools::http::LinuxHttpHost;
pub use tools::runtime::LinuxManagedRuntimeHost;
pub use tools::storage::LinuxRuntimeStorageHost;
pub use tools::system::LinuxSystemOperationHost;
pub use tools::terminal::LinuxTerminalHost;
pub use tools::tts::{LinuxTtsPlaybackHost, LinuxTtsSynthesisHost};

/// Creates the Linux-owned runtime host manager for explicit storage roots.
#[cfg(target_os = "linux")]
pub fn createRuntimeHostManager(
    runtimeRoot: PathBuf,
    workspaceRoot: PathBuf,
    webVisitHost: Arc<dyn operit_host_api::WebVisitHost>,
) -> HostManager {
    let archiveStagingHost = Arc::new(operit_host_native_common::NativeArchiveStagingHost::new(
        runtimeRoot.clone(),
    ));
    let uiProviderDirectory = runtimeRoot.join("ui-automation");
    let previewDirectory = uiProviderDirectory.clone();
    let videoDirectory = uiProviderDirectory.clone();
    let runtimeStorageHost = Arc::new(LinuxRuntimeStorageHost::new(runtimeRoot, workspaceRoot));
    let runtimeStorageWriteHost = runtimeStorageHost.clone();
    let runtimeSqliteHost = runtimeStorageHost.clone();
    let hostSecretStore = runtimeStorageHost.clone();
    HostManager::withFileSystemWebVisitSystemOperationAndManagedRuntimeHosts(
        Arc::new(LinuxFileSystemHost::new()),
        webVisitHost,
        Arc::new(LinuxHttpHost::new()),
        Arc::new(LinuxSystemOperationHost::new()),
        Arc::new(LinuxManagedRuntimeHost::new()),
        runtimeStorageHost,
        runtimeSqliteHost,
    )
    .withLocalInferenceHost(Arc::new(operit_host_local_inference::NativeLocalInferenceHost::new()))
    .withUiAutomationHost(Arc::new(ui_automation::ScriptUiAutomationHost::from_command(
        Arc::new(move || ui_provider::command(&uiProviderDirectory)),
    ).with_surface_video(Arc::new(move || ui_provider::video_command(&videoDirectory)))
      .with_window_previews(Arc::new(move || ui_provider::command(&previewDirectory)))))
    .withHostSecretStore(hostSecretStore)
    .withWebSocketHost(Arc::new(LinuxHttpHost::new()))
    .withHttpServerHost(Arc::new(operit_host_native_common::NativeHttpServerHost))
    .withTcpHost(Arc::new(operit_host_native_common::NativeTcpHost))
    .withIceHost(Arc::new(operit_host_native_common::NativeIceHost))
    .withSerialPortHost(Arc::new(operit_host_native_common::NativeSerialPortHost))
    .withArchiveStagingHost(archiveStagingHost)
    .withRuntimeStorageWriteHost(runtimeStorageWriteHost)
    .withAudioPlaybackHost(Arc::new(LinuxAudioPlaybackHost::new()))
    .withBluetoothHost(Arc::new(LinuxBluetoothHost::new()))
    .withTtsSynthesisHost(Arc::new(LinuxTtsSynthesisHost::new()))
    .withTtsPlaybackHost(Arc::new(LinuxTtsPlaybackHost::new()))
    .withHostRuntimeEventHost(Arc::new(LinuxHostRuntimeEventHost::new()))
    .withHostRuntimeEventSchedulerHost(Arc::new(LinuxHostRuntimeEventSchedulerHost::new()))
    .withHostJavaScriptRuntimeHost(Arc::new(LinuxHostJavaScriptRuntimeHost::new()))
    .withServiceDiscoveryHost(Arc::new(operit_host_native_common::ServiceDiscovery::ServiceDiscoveryProvider::default()))
    .withHostRuntimeTaskSchedulerHost(Arc::new(LinuxHostRuntimeTaskSchedulerHost::new()))
    .withPluginSdkIpcHost(Arc::new(LinuxPluginSdkIpcHost::new()))
}
