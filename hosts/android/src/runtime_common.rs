use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

use operit_host_api::{HostError, HostResult};
use operit_host_api::TerminalProfiles::TerminalMount;

pub(crate) const PROOT_NO_SECCOMP: &str = "PROOT_NO_SECCOMP";

#[allow(non_snake_case)]
pub(crate) fn requiredAndroidRuntimePath(name: &str) -> HostResult<PathBuf> {
    let path = env::var_os(name)
        .map(PathBuf::from)
        .ok_or_else(|| HostError::new(format!("{name} is required for Android managed runtime")))?;
    if path.exists() {
        Ok(path)
    } else {
        Err(HostError::new(format!(
            "Android managed runtime path does not exist: {}={}",
            name,
            path.to_string_lossy()
        )))
    }
}

#[allow(non_snake_case)]
pub(crate) fn validateRootfsExecutable(executable: &str) -> HostResult<()> {
    if !executable.starts_with('/') {
        return Ok(());
    }
    let rootfsDir = requiredAndroidRuntimePath("OPERIT_ANDROID_ROOTFS_DIR")?;
    let candidate = rootfsDir.join(executable.trim_start_matches('/'));
    if candidate.is_file() {
        Ok(())
    } else {
        Err(HostError::new(format!(
            "Android managed runtime executable does not exist in rootfs: {executable}"
        )))
    }
}

#[allow(non_snake_case)]
pub(crate) fn buildAndroidProotCommand(executable: &str, cwd: Option<&str>) -> HostResult<Command> {
    let rootfsDir = requiredAndroidRuntimePath("OPERIT_ANDROID_ROOTFS_DIR")?;
    buildAndroidProotCommandWithRootfs(executable, cwd, &rootfsDir, &[])
}

/// Builds proot with one explicit rootfs while preserving the standard app/workspace mounts.
pub(crate) fn buildAndroidProotCommandWithRootfs(executable: &str, cwd: Option<&str>, rootfsDir: &Path, mounts: &[TerminalMount]) -> HostResult<Command> {
    let runtimeDir = requiredAndroidRuntimePath("OPERIT_ANDROID_RUNTIME_DIR")?;
    let runtimeRoot = requiredAndroidRuntimePath("OPERIT_ANDROID_RUNTIME_ROOT")?;
    let workspaceRoot = requiredAndroidRuntimePath("OPERIT_ANDROID_WORKSPACE_ROOT")?;
    let internalRoot = requiredAndroidRuntimePath("OPERIT_ANDROID_INTERNAL_ROOT")?;
    let tmpDir = requiredAndroidRuntimePath("OPERIT_ANDROID_RUNTIME_TMP")?;
    let proot = requiredAndroidRuntimePath("OPERIT_ANDROID_PROOT")?;
    let loader = requiredAndroidRuntimePath("OPERIT_ANDROID_LOADER")?;
    let workingDir = androidProotWorkingDir(cwd)?;

    if !proot.is_file() {
        return Err(HostError::new(format!(
            "Android managed runtime proot does not exist: {}",
            proot.to_string_lossy()
        )));
    }
    if !loader.is_file() {
        return Err(HostError::new(format!(
            "Android managed runtime loader does not exist: {}",
            loader.to_string_lossy()
        )));
    }
    if !rootfsDir.is_dir() {
        return Err(HostError::new(format!(
            "Android managed runtime rootfs does not exist: {}",
            rootfsDir.to_string_lossy()
        )));
    }

    ensureRootfsAbsolutePath(&rootfsDir, &internalRoot)?;
    ensureRootfsAbsolutePath(&rootfsDir, &runtimeRoot)?;
    ensureRootfsAbsolutePath(&rootfsDir, &workspaceRoot)?;
    ensureRootfsAbsolutePath(&rootfsDir, Path::new("/data/local/tmp"))?;
    ensureRootfsAbsolutePath(&rootfsDir, &workingDir)?;
    for mount in mounts {
        ensureRootfsAbsolutePath(rootfsDir, Path::new(&mount.target))?;
    }
    std::fs::create_dir_all(rootfsDir.join("dev/pts"))?;
    std::fs::create_dir_all(&tmpDir)?;

    let mut command = Command::new(&proot);
    command.current_dir(&runtimeDir);
    command.env("PROOT_TMP_DIR", tmpDir);
    command.env("PROOT_LOADER", loader);
    command.env_remove(PROOT_NO_SECCOMP);
    command.env("LD_LIBRARY_PATH", "");
    command.env("HOME", "/root");
    command.env("LANG", "C.UTF-8");
    command.env(
        "PATH",
        "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
    );
    command.arg("-0");
    // Emulate hard links for package databases on Android filesystems restricted by SELinux.
    command.arg("--link2symlink");
    command.arg("-r").arg(&rootfsDir);
    command.arg("-b").arg("/proc");
    command.arg("-b").arg("/dev");
    command.arg("-b").arg("/sys");
    command.arg("-b").arg("/dev/pts");
    command.arg("-b").arg("/sdcard");
    command.arg("-b").arg("/storage");
    command.arg("-b").arg("/data/local/tmp:/data/local/tmp");
    command.arg("-b").arg(bindSamePath(&internalRoot));
    command.arg("-b").arg(bindSamePath(&runtimeRoot));
    command.arg("-b").arg(bindSamePath(&workspaceRoot));
    for mount in mounts {
        command.arg("-b").arg(format!("{}:{}!", mount.source, mount.target));
    }
    command.arg("-w").arg(&workingDir);
    command.arg(executable);
    Ok(command)
}

#[allow(non_snake_case)]
fn androidProotWorkingDir(cwd: Option<&str>) -> HostResult<PathBuf> {
    let Some(value) = cwd else {
        return Ok(PathBuf::from("/root"));
    };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(HostError::new(
            "Android managed runtime cwd must not be blank",
        ));
    }
    if !trimmed.starts_with('/') {
        return Err(HostError::new(format!(
            "Android managed runtime cwd must be absolute: {trimmed}"
        )));
    }
    Ok(PathBuf::from(trimmed))
}

#[allow(non_snake_case)]
fn bindSamePath(path: &Path) -> String {
    let value = path.to_string_lossy();
    format!("{value}:{value}")
}

#[allow(non_snake_case)]
fn ensureRootfsAbsolutePath(rootfsDir: &Path, absolutePath: &Path) -> HostResult<()> {
    let value = absolutePath.to_string_lossy();
    if !value.starts_with('/') {
        return Err(HostError::new(format!(
            "Android managed runtime path must be absolute: {value}"
        )));
    }
    let target = rootfsDir.join(value.trim_start_matches('/'));
    repairInaccessibleMountPointAncestors(rootfsDir, &target)?;
    std::fs::create_dir_all(&target)?;
    Ok(())
}

/// Restores traversal on empty mount-point placeholder directories left with mode 000.
///
/// Rootfs distributions ship `storage`/`sdcard` placeholders that some extractors
/// create without any permission bits. The app uid cannot traverse them, so
/// `create_dir_all` for the workspace bind chain fails with EACCES and the
/// terminal never starts. Only empty, permission-less directories are repaired;
/// populated or already-accessible directories are left untouched.
///
/// A mode-000 directory cannot be listed by its own owner either, so emptiness is
/// decided by temporarily granting owner read/execute and restoring the original
/// mode unless the directory proves empty. Skipping the repair on an unreadable
/// directory would make the whole function a no-op for exactly the directories it
/// exists for.
fn repairInaccessibleMountPointAncestors(rootfsDir: &Path, target: &Path) -> HostResult<()> {
    use std::os::unix::fs::PermissionsExt;
    let Ok(relative) = target.strip_prefix(rootfsDir) else { return Ok(()); };
    let mut current = rootfsDir.to_path_buf();
    for component in relative.components() {
        current.push(component);
        let Ok(metadata) = std::fs::symlink_metadata(&current) else { continue; };
        if !metadata.is_dir() || metadata.permissions().mode() & 0o777 != 0 {
            continue;
        }
        let original = metadata.permissions();
        // Probe with owner-only access: enough to enumerate, nothing world-readable.
        if std::fs::set_permissions(&current, std::fs::Permissions::from_mode(0o700)).is_err() {
            continue;
        }
        let isEmpty = std::fs::read_dir(&current)
            .map(|mut entries| entries.next().is_none())
            .unwrap_or(false);
        let granted = if isEmpty {
            std::fs::Permissions::from_mode(0o755)
        } else {
            original
        };
        std::fs::set_permissions(&current, granted)?;
    }
    Ok(())
}

#[cfg(test)]
mod mount_point_repair_tests {
    use super::repairInaccessibleMountPointAncestors;
    use std::os::unix::fs::PermissionsExt;

    fn tempRoot(tag: &str) -> std::path::PathBuf {
        let root = std::env::temp_dir().join(format!(
            "operit-mount-repair-{tag}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    /// Empty mode-000 placeholders on the bind chain regain traversal bits.
    #[test]
    fn empty_mode000_placeholder_is_repaired() {
        let root = tempRoot("repair");
        let storage = root.join("storage");
        std::fs::create_dir_all(&storage).unwrap();
        std::fs::set_permissions(&storage, std::fs::Permissions::from_mode(0o000)).unwrap();
        let target = root.join("storage/emulated/0/Documents/workspace");
        repairInaccessibleMountPointAncestors(&root, &target).unwrap();
        assert_eq!(std::fs::metadata(&storage).unwrap().permissions().mode() & 0o777, 0o755);
        std::fs::create_dir_all(&target).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Populated mode-000 directories are foreign data; repair must not touch them.
    #[test]
    fn populated_mode000_directory_is_left_untouched() {
        let root = tempRoot("populated");
        let storage = root.join("storage");
        std::fs::create_dir_all(&storage).unwrap();
        std::fs::write(storage.join("payload"), b"data").unwrap();
        std::fs::set_permissions(&storage, std::fs::Permissions::from_mode(0o000)).unwrap();
        let target = root.join("storage/emulated");
        repairInaccessibleMountPointAncestors(&root, &target).unwrap();
        assert_eq!(std::fs::metadata(&storage).unwrap().permissions().mode() & 0o777, 0o000);
        std::fs::set_permissions(&storage, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Already-accessible directories keep their original mode.
    #[test]
    fn accessible_directory_mode_is_preserved() {
        let root = tempRoot("preserve");
        let storage = root.join("storage");
        std::fs::create_dir_all(&storage).unwrap();
        std::fs::set_permissions(&storage, std::fs::Permissions::from_mode(0o700)).unwrap();
        let target = root.join("storage/emulated");
        repairInaccessibleMountPointAncestors(&root, &target).unwrap();
        assert_eq!(std::fs::metadata(&storage).unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
