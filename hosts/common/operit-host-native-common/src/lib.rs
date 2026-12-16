#![allow(non_snake_case)]

#[cfg(feature = "app-install")]
pub mod AppInstaller;

#[cfg(feature = "terminal-rootfs")]
pub mod TerminalRootfs;

#[cfg(feature = "terminal-rootfs")]
pub mod RootfsSymlink;

pub mod DartPort;
pub mod SharedBuffer;

#[cfg(not(any(target_os = "espidf", target_arch = "wasm32")))]
pub mod TerminalDirectory;

#[cfg(feature = "daemon")]
pub mod DaemonHost;
#[cfg(feature = "gateway-client")]
pub mod GatewayControlClient;
#[cfg(feature = "gateway-client")]
pub mod GatewayLinkTransport;
#[cfg(feature = "gateway-client")]
pub mod GatewayLinkClient;
#[cfg(feature = "gateway-client")]
mod SharedMemoryHost;

#[cfg(all(
    feature = "serial",
    not(any(target_os = "ios", target_os = "espidf", target_arch = "wasm32"))
))]
mod SerialPort;
#[cfg(all(
    feature = "serial",
    not(any(target_os = "ios", target_os = "espidf", target_arch = "wasm32"))
))]
pub use SerialPort::NativeSerialPortHost;

#[cfg(feature = "fs")]
pub use operit_host_native_filesystem::{grepCode, FileCopyPermissions, NativeFileAppendHandle, PosixFileSystemHost};
#[cfg(feature = "http")]
pub use operit_host_native_http::{NativeHttpHost, NativeHttpServerHost};
#[cfg(feature = "web-visit")]
pub use operit_host_native_http::NativeHttpWebVisitHost;
#[cfg(all(feature = "scheduler", not(target_arch = "wasm32")))]
pub use operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost;
#[cfg(all(feature = "scheduler", not(target_arch = "wasm32")))]
pub use operit_host_native_scheduler::NativeHostRuntimeEventSchedulerHost;
#[cfg(feature = "storage")]
pub use operit_host_native_storage::NativeArchiveStagingHost;
#[cfg(feature = "storage")]
pub use operit_host_native_storage::{NativeFileSecretStore, NativeRuntimeStorageHost};
#[cfg(feature = "terminal")]
pub use operit_host_native_terminal::{NativePtyShellCommand, NativePtyTerminalHost};
#[cfg(feature = "terminal")]
mod ManagedRuntimePty;
#[cfg(feature = "terminal")]
pub use ManagedRuntimePty::{TerminalManagedRuntimeLaunch, TerminalManagedRuntimeProcess};

#[cfg(not(any(target_os = "espidf", target_arch = "wasm32")))]
pub mod ServiceDiscovery;

#[cfg(all(
    feature = "tcp",
    not(any(target_os = "espidf", target_arch = "wasm32"))
))]
pub mod Tcp;
#[cfg(all(
    feature = "tcp",
    not(any(target_os = "espidf", target_arch = "wasm32"))
))]
pub use Tcp::NativeTcpHost;
#[cfg(all(feature = "tcp", not(any(target_os = "espidf", target_arch = "wasm32"))))]
pub use operit_host_native_ice::NativeIceHost;

#[cfg(not(any(target_os = "espidf", target_arch = "wasm32")))]
pub use operit_host_native_scheduler::{
    runNativeBlockingOperation, scheduleNativeBlockingTask, scheduleNativeServiceTask, scheduleNativeServiceTasks,
    runTerminalCommandSynchronously, waitForTerminalPrompt,
    NativeHostRuntimeTaskSchedulerHost, NativeTaskHandle,
};
#[cfg(all(unix, not(target_os = "espidf")))]
pub use operit_host_native_scheduler::{scheduleNativeFdReader, NativeFdReader, NativeFdWriter};
