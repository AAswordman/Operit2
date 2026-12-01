//! macos frontend entry points; the gateway owns runtime hosts and Core services.

pub(super) use operit_host_macos_native::daemon as gateway_host;
use operit_host_macos_native::MacosRuntimeStorageHost;
use std::path::PathBuf;
use super::{BridgeStartup, StartupMetadata};

/// Resolves macOS storage roots from the native storage host.
pub(crate) fn default_native_storage_roots() -> Result<(PathBuf, PathBuf), String> {
    Ok((
        MacosRuntimeStorageHost::defaultRuntimeRoot(),
        MacosRuntimeStorageHost::defaultWorkspaceRoot(),
    ))
}

/// macOS has no process-global bridge registration to release here.
pub(crate) fn release_host() {}

impl crate::OperitFlutterBridge {
    /// Starts macOS using its native storage roots.
    pub(crate) fn new() -> Result<Self, String> {
        let (runtimeRoot, workspaceRoot) = default_native_storage_roots()?;
        Self::new_with_storage_roots(runtimeRoot, workspaceRoot)
    }

    /// Starts macOS with explicit storage roots.
    pub(crate) fn new_with_storage_roots(
        runtimeRoot: PathBuf,
        workspaceRoot: PathBuf,
    ) -> Result<Self, String> {
        crate::PlatformRuntimeFactory::startBridge(BridgeStartup {
            runtimeRoot,
            workspaceRoot,
            metadata: StartupMetadata::HostProvided,
        })
    }
}

/// Creates only the platform secret-store adapter without starting Core or owner services.
pub(crate) fn rescue_secret_store(default_runtime: &std::path::Path) -> Result<Option<std::sync::Arc<dyn operit_host_api::HostSecretStore>>, String> {
    Ok(Some(std::sync::Arc::new(operit_host_macos_native::MacosRuntimeStorageHost::new(
        default_runtime.to_path_buf(), default_runtime.with_file_name("workspaces"),
    ))))
}

/// Uses the gateway entry point shipped in this App distribution.
pub(crate) fn gateway_executable() -> Result<PathBuf, String> {
    let executable = std::env::current_exe().map_err(|error| error.to_string())?;
    let gateway = executable;
    if !gateway.is_file() {
        return Err(format!("The App gateway executable is missing: {}", gateway.display()));
    }
    Ok(gateway)
}
