//! Guest symlinks use inode metadata on hosts that forbid native symbolic links.

use operit_host_api::HostResult;
use std::fs;
use std::path::Path;

/// Stores a guest link on an ordinary inode without requesting host lnk_file permissions.
#[cfg(target_env = "ohos")]
pub fn create(target: &Path, path: &Path) -> HostResult<()> {
    createStored(target, path)
}

/// Writes the shared metadata format on Linux-compatible application filesystems.
#[cfg(target_os = "linux")]
pub(crate) fn createStored(target: &Path, path: &Path) -> HostResult<()> {
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let bytes = target.as_os_str().as_bytes();
    if bytes.is_empty() || bytes.len() >= 4096 || bytes.contains(&0) {
        return Err(operit_host_api::HostError::new(
            "Invalid rootfs symlink target",
        ));
    }
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    let result = unsafe {
        libc::fsetxattr(
            file.as_raw_fd(),
            b"user.operit.symlink\0".as_ptr().cast(),
            bytes.as_ptr().cast(),
            bytes.len(),
            0,
        )
    };
    if result != 0 {
        return Err(operit_host_api::HostError::new(format!(
            "Cannot store rootfs guest symlink metadata at {}: {}",
            path.display(),
            std::io::Error::last_os_error()
        )));
    }
    Ok(())
}

/// Uses native links on hosts whose application sandbox supports them.
#[cfg(all(unix, not(target_env = "ohos")))]
pub fn create(target: &Path, path: &Path) -> HostResult<()> {
    std::os::unix::fs::symlink(target, path).map_err(Into::into)
}

/// Rejects installation on hosts without Unix filesystem semantics.
#[cfg(not(unix))]
pub fn create(_target: &Path, _path: &Path) -> HostResult<()> {
    Err(operit_host_api::HostError::new(
        "Rootfs symlinks require a Unix host",
    ))
}

/// Reads the guest target from an inode without following it in the host namespace.
#[cfg(target_os = "linux")]
fn target(path: &Path) -> HostResult<Option<std::path::PathBuf>> {
    use std::os::fd::AsRawFd;
    use std::os::unix::ffi::OsStringExt;
    use std::os::unix::fs::PermissionsExt;
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_type().is_symlink() {
        return Ok(Some(fs::read_link(path)?));
    }
    if !metadata.is_file() || metadata.len() != 0 || metadata.permissions().mode() & 0o777 != 0o600
    {
        return Ok(None);
    }
    let file = fs::File::open(path)?;
    let mut bytes = vec![0u8; 4096];
    let count = unsafe {
        libc::fgetxattr(
            file.as_raw_fd(),
            b"user.operit.symlink\0".as_ptr().cast(),
            bytes.as_mut_ptr().cast(),
            bytes.len(),
        )
    };
    if count < 0 {
        let error = std::io::Error::last_os_error();
        if error.raw_os_error() == Some(libc::ENODATA) {
            return Ok(None);
        }
        return Err(error.into());
    }
    bytes.truncate(count as usize);
    if bytes.is_empty() || bytes.len() >= 4096 || bytes.contains(&0) {
        return Err(operit_host_api::HostError::new(
            "Invalid rootfs symlink metadata",
        ));
    }
    Ok(Some(std::ffi::OsString::from_vec(bytes).into()))
}

/// Resolves guest links within the supplied root instead of using host canonicalization.
#[cfg(target_env = "ohos")]
pub fn resolve(root: &Path, relative: &Path) -> HostResult<std::path::PathBuf> {
    resolveStored(root, relative)
}

/// Resolves the metadata format independently of the host's native symlink permissions.
#[cfg(target_os = "linux")]
pub(crate) fn resolveStored(root: &Path, relative: &Path) -> HostResult<std::path::PathBuf> {
    use operit_host_api::HostError;
    use std::collections::VecDeque;
    use std::path::{Component, PathBuf};
    let mut pending: VecDeque<_> = relative
        .components()
        .map(|part| part.as_os_str().to_os_string())
        .collect();
    let mut resolved = PathBuf::new();
    let mut links = 0;
    while let Some(part) = pending.pop_front() {
        match Path::new(&part).components().next() {
            Some(Component::RootDir) => resolved.clear(),
            Some(Component::CurDir) => {}
            Some(Component::ParentDir) => {
                if !resolved.pop() {
                    return Err(HostError::new("Rootfs link escapes its instance"));
                }
            }
            Some(Component::Normal(_)) => {
                let path = root.join(&resolved).join(&part);
                if let Some(link) = target(&path)? {
                    links += 1;
                    if links > 40 {
                        return Err(HostError::new("Too many rootfs symbolic links"));
                    }
                    for component in link.components().rev() {
                        pending.push_front(component.as_os_str().to_os_string());
                    }
                } else {
                    resolved.push(part);
                }
            }
            _ => return Err(HostError::new("Invalid rootfs path")),
        }
    }
    Ok(root.join(resolved))
}

/// Resolves native links and checks confinement before opening a guest executable.
#[cfg(not(target_env = "ohos"))]
pub fn resolve(root: &Path, relative: &Path) -> HostResult<std::path::PathBuf> {
    let path = root.join(relative).canonicalize()?;
    if !path.starts_with(root.canonicalize()?) {
        return Err(operit_host_api::HostError::new(
            "Rootfs executable escapes its instance",
        ));
    }
    Ok(path)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    /// Preserves absolute and relative link semantics using only regular host inodes.
    #[test]
    fn resolves_stored_links_without_native_symlinks() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("bin")).unwrap();
        fs::write(root.path().join("bin/busybox"), b"executable").unwrap();
        createStored(Path::new("/bin/busybox"), &root.path().join("bin/arch")).unwrap();
        createStored(Path::new("arch"), &root.path().join("bin/sh")).unwrap();
        assert!(fs::symlink_metadata(root.path().join("bin/arch"))
            .unwrap()
            .is_file());
        assert_eq!(
            resolveStored(root.path(), Path::new("bin/sh")).unwrap(),
            root.path().join("bin/busybox")
        );
        fs::rename(root.path().join("bin/arch"), root.path().join("bin/moved")).unwrap();
        assert_eq!(
            target(&root.path().join("bin/moved")).unwrap().unwrap(),
            Path::new("/bin/busybox")
        );
        assert!(createStored(Path::new("bad"), &root.path().join("bin/moved")).is_err());
    }

    /// Rejects cycles and upward traversal instead of opening a host path.
    #[test]
    fn confines_stored_link_resolution() {
        let root = tempfile::tempdir().unwrap();
        createStored(Path::new("cycle"), &root.path().join("cycle")).unwrap();
        assert!(resolveStored(root.path(), Path::new("cycle")).is_err());
        createStored(Path::new("../outside"), &root.path().join("escape")).unwrap();
        assert!(resolveStored(root.path(), Path::new("escape")).is_err());
    }
}
