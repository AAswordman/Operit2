use operit_host_api::{HostError, HostResult};
use std::{
    hash::{Hash, Hasher},
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
};

/// Publishes a complete executable atomically when multiple workers start on the first request.
fn embedded_executable(directory: &Path, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hash);
    let path = directory.join(format!("{name}-{:016x}.exe", hash.finish()));
    if !path.try_exists()? {
        std::fs::create_dir_all(directory)?;
        let mut file = tempfile::NamedTempFile::new_in(directory)?;
        file.write_all(bytes)?;
        if let Err(error) = file.into_temp_path().persist_noclobber(&path) {
            if error.error.kind() != io::ErrorKind::AlreadyExists {
                return Err(error.error);
            }
        }
    }
    if std::fs::read(&path)? != bytes {
        return Err(io::Error::other(format!(
            "The {name} helper does not match this host build"
        )));
    }
    Ok(path)
}

/// Wraps a helper in the native launcher that runs it with the session winlogon token.
fn system_command(directory: &Path, target: PathBuf) -> HostResult<Command> {
    let spawner = embedded_executable(
        directory, "privileged-spawn",
        include_bytes!(concat!(env!("OUT_DIR"), "/operit-privileged-spawn.exe")),
    ).map_err(|error| HostError::new(error.to_string()))?;
    let mut command = Command::new(spawner);
    command.arg(target);
    Ok(command)
}

/// Runs the build's native WGC/GDI Media Foundation helper.
pub fn video_command(directory: &Path) -> HostResult<Command> {
    let target = embedded_executable(
        directory, "video",
        include_bytes!(concat!(env!("OUT_DIR"), "/operit-device-video.exe")),
    ).map_err(|error| HostError::new(error.to_string()))?;
    let elevated = crate::daemon::process_is_elevated().map_err(|error| HostError::new(error.to_string()))?;
    if elevated {
        // A stream opened before a lock must also be able to switch to the secure desktop.
        return system_command(directory, target);
    }
    if crate::daemon::secure_desktop_active().map_err(|error| HostError::new(error.to_string()))? {
        return Err(HostError::new("Windows 已锁屏；锁屏远控需要先授予管理员权限。"));
    }
    Ok(Command::new(target))
}

/// Runs the same precompiled UIA provider for accessibility, device surfaces and previews.
pub fn command(directory: &Path) -> HostResult<Command> {
    let target = embedded_executable(
        directory, "automation",
        include_bytes!(concat!(env!("OUT_DIR"), "/operit-ui-automation.exe")),
    ).map_err(|error| HostError::new(error.to_string()))?;
    let secure = crate::daemon::secure_desktop_active().map_err(|error| HostError::new(error.to_string()))?;
    if secure {
        let elevated = crate::daemon::process_is_elevated().map_err(|error| HostError::new(error.to_string()))?;
        if !elevated {
            return Err(HostError::new("Windows 已锁屏；锁屏键鼠输入需要先授予管理员权限。"));
        }
        return system_command(directory, target);
    }
    Ok(Command::new(target))
}
