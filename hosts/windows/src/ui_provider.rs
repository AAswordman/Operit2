use operit_host_api::{HostError, HostResult};
use std::{
    hash::{Hash, Hasher},
    io::{self, Write},
    path::Path,
    process::Command,
};

/// Publishes complete executables atomically when multiple workers start on the first request.
fn embedded_command(directory: &Path, name: &str, bytes: &[u8]) -> io::Result<Command> {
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
    Ok(Command::new(path))
}

/// Runs the build's native WGC/Media Foundation helper.
pub fn video_command(directory: &Path) -> HostResult<Command> {
    let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/operit-device-video.exe"));
    embedded_command(directory, "video", bytes).map_err(|error| HostError::new(error.to_string()))
}

/// Runs the same precompiled UIA provider for accessibility, device surfaces and previews.
pub fn command(directory: &Path) -> HostResult<Command> {
    let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/operit-ui-automation.exe"));
    embedded_command(directory, "automation", bytes)
        .map_err(|error| HostError::new(error.to_string()))
}
