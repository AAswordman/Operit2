use std::env;
use std::path::PathBuf;

pub(crate) fn client_root_dir() -> PathBuf {
    platform_files_root_dir().join("client")
}

/// Resolves client files only for a registered CLI selection.
pub(crate) fn link_dir() -> Result<PathBuf, String> {
    Ok(crate::bootstrap::active_cli_runtime_root()?.join("client").join("link"))
}

/// Returns the selected identity's link configuration.
pub(crate) fn link_host_config_path() -> Result<PathBuf, String> {
    Ok(link_dir()?.join("host_config.json"))
}

/// Returns the selected identity's link state.
pub(crate) fn link_host_state_path() -> Result<PathBuf, String> {
    Ok(link_dir()?.join("host_state.json"))
}

#[cfg(windows)]
fn platform_files_root_dir() -> PathBuf {
    let appdata =
        env::var_os("APPDATA").expect("APPDATA is required for Operit2 CLI client storage");
    PathBuf::from(appdata).join("app.operit").join("Operit2")
}

#[cfg(target_os = "linux")]
fn platform_files_root_dir() -> PathBuf {
    let home = env::var_os("HOME").expect("HOME is required for Operit2 CLI client storage");
    PathBuf::from(home)
        .join(".local")
        .join("share")
        .join("app.operit")
        .join("Operit2")
}

#[cfg(target_os = "macos")]
fn platform_files_root_dir() -> PathBuf {
    let home = env::var_os("HOME").expect("HOME is required for Operit2 CLI client storage");
    PathBuf::from(home)
        .join("Library")
        .join("Application Support")
        .join("app.operit")
        .join("Operit2")
}
