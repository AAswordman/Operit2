//! Selects the daemon host supplied by the CLI platform package.

/// Resolves the App's dedicated Core launcher or the standalone distribution's executable.
#[cfg(any(windows, target_os = "linux"))]
pub(crate) fn gateway_executable() -> Result<std::path::PathBuf, String> {
    match crate::desktop_app_root() {
        Some(root) => Ok(root.join(format!("operit-core{}", std::env::consts::EXE_SUFFIX))),
        None => std::env::current_exe().map_err(|error| error.to_string()),
    }
}

/// Uses the linked App entry point or standalone executable on macOS.
#[cfg(target_os = "macos")]
pub(crate) fn gateway_executable() -> Result<std::path::PathBuf, String> {
    std::env::current_exe().map_err(|error| error.to_string())
}

#[cfg(target_os = "linux")]
pub(crate) use operit_host_linux_native::daemon;
#[cfg(target_os = "macos")]
pub(crate) use operit_host_macos_native::daemon;
#[cfg(windows)]
pub(crate) use operit_host_windows_native::daemon;
