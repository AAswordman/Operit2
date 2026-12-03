use operit_host_api::{HostError, HostResult};
use std::{path::Path, process::Command};

/// Uses only the application's bundled provider, libraries and media plugins.
pub fn command(storage: &Path) -> HostResult<Command> {
    let executable = std::env::current_exe().map_err(|e| HostError::new(e.to_string()))?;
    let root = executable
        .parent()
        .ok_or_else(|| HostError::new("The application directory is missing"))?
        .join("operit-linux-ui");
    let provider = root.join("bin/operit-linux-ui-provider");
    if !provider.is_file() {
        return Err(HostError::new("The application is missing its bundled Linux desktop runtime (operit-linux-ui); reinstall the complete application package"));
    }
    std::fs::create_dir_all(storage).map_err(|e| HostError::new(e.to_string()))?;
    let mut command = Command::new(provider);
    command
        .env("LD_LIBRARY_PATH", root.join("lib"))
        .env("GST_PLUGIN_SYSTEM_PATH_1_0", "")
        .env("GST_PLUGIN_PATH_1_0", root.join("lib/gstreamer-1.0"))
        .env("SPA_PLUGIN_DIR", root.join("lib/spa-0.2"))
        .env(
            "GST_REGISTRY",
            storage.join("native-gstreamer-registry.bin"),
        )
        .env("GST_REGISTRY_FORK", "no");
    Ok(command)
}
