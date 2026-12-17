//! Native conditional publication for user-selected external workspaces.
use super::{FileExistence, HostError, HostResult};
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::{Component, Path};

pub(super) fn entry(root: &Path, path: &Path) -> HostResult<FileExistence> {
    let relative = path
        .strip_prefix(root)
        .map_err(|_| HostError::new("Outside workspace"))?;
    if !root.is_absolute() || !fs::symlink_metadata(root)?.is_dir() {
        return Err(HostError::new("Workspace directory unavailable"));
    }
    let mut current = root.to_owned();
    let mut meta = fs::symlink_metadata(root)?;
    for segment in relative.components() {
        let Component::Normal(name) = segment else {
            return Err(HostError::new("Invalid workspace path"));
        };
        if !meta.is_dir() {
            return Err(HostError::new("File blocks workspace directory"));
        }
        current.push(name);
        meta = match fs::symlink_metadata(&current) {
            Ok(m) if m.is_dir() || m.is_file() => m,
            Ok(_) => return Err(HostError::new("Link or special file in workspace")),
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return Ok(FileExistence {
                    exists: false,
                    isDirectory: false,
                    size: 0,
                })
            }
            Err(e) => return Err(e.into()),
        };
    }
    Ok(FileExistence {
        exists: true,
        isDirectory: meta.is_dir(),
        size: meta.len() as i64,
    })
}

fn matches(path: &Path, expected: &[u8]) -> HostResult<bool> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Ok(false);
    }
    let mut bytes = Vec::new();
    File::open(path)?
        .take(expected.len() as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes == expected)
}

// A competing create always wins. Never use a replacing rename for the final path.
pub(super) fn publish(
    root: &Path,
    path: &Path,
    expected: Option<&[u8]>,
    bytes: &[u8],
    recovery: &str,
) -> HostResult<Option<String>> {
    let parent = path
        .parent()
        .ok_or_else(|| HostError::new("Missing workspace parent"))?;
    if path == root
        || !recovery.starts_with(".operit-previous-")
        || recovery.contains(['/', '\\', ':'])
    {
        return Err(HostError::new("Invalid recovery name"));
    }
    let old = entry(root, path)?;
    if old.isDirectory || old.exists != expected.is_some() {
        return Err(HostError::new("Destination changed since preview"));
    }
    if !old.exists {
        fs::create_dir_all(parent)?;
    }
    entry(root, parent)?;
    let backup = parent.join(recovery);
    let mut permissions = None;
    if let Some(expected) = expected {
        if !matches(path, expected)? {
            return Err(HostError::new("Destination edited since preview"));
        }
        permissions = Some(fs::symlink_metadata(path)?.permissions());
        if backup.try_exists()? {
            return Err(HostError::new("Recovery name occupied"));
        }
        fs::rename(path, &backup)?;
        if !matches(&backup, expected)
            .map_err(|e| HostError::new(format!("Check {recovery}: {e}")))?
        {
            return Err(HostError::new(format!(
                "Concurrent edit preserved in {recovery}"
            )));
        }
    }
    let write = || -> HostResult<()> {
        entry(root, parent)?;
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        #[cfg(not(target_os = "android"))]
        if let Some(mode) = permissions {
            file.set_permissions(mode)?;
        }
        #[cfg(target_os = "android")]
        let _ = permissions;
        file.write_all(bytes)?;
        file.sync_all()?;
        if !matches(path, bytes)? {
            return Err(HostError::new("Concurrent edit during publication"));
        }
        Ok(())
    };
    if let Err(e) = write() {
        return Err(HostError::new(if old.exists {
            format!("Check destination and previous version {recovery}: {e}")
        } else {
            format!("Check incomplete destination: {e}")
        }));
    }
    Ok(old.exists.then(|| recovery.to_owned()))
}
