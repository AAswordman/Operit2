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
    buildAndroidProotCommandWithRootfs(executable, cwd, &rootfsDir, &[], false)
}

/// Builds proot with one explicit rootfs while preserving the standard app/workspace mounts.
pub(crate) fn buildAndroidProotCommandWithRootfs(executable: &str, cwd: Option<&str>, rootfsDir: &Path, mounts: &[TerminalMount], killOnExit: bool) -> HostResult<Command> {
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

    #[cfg(target_os = "android")]
    repairAndroidMountPlaceholders(rootfsDir)?;
    ensureRootfsAbsolutePath(&rootfsDir, &internalRoot)?;
    ensureRootfsAbsolutePath(&rootfsDir, &runtimeRoot)?;
    ensureRootfsAbsolutePath(&rootfsDir, &workspaceRoot)?;
    ensureRootfsAbsolutePath(&rootfsDir, Path::new("/data/local/tmp"))?;
    let endpoint = documentEndpoint(cwd)?;
    if endpoint.is_none() { ensureRootfsAbsolutePath(rootfsDir, &workingDir)?; }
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
    if let Some(endpoint) = endpoint {
        command.arg(format!("--operit-document-fs={endpoint}"));
    }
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
    if killOnExit {
        // Termux proot long option (no short -k): terminate remaining tracees
        // as soon as the session's main command exits instead of waiting on orphans.
        command.arg("--kill-on-exit");
    }
    command.arg(executable);
    Ok(command)
}

/// Selects only the endpoint belonging to this process's directory.
pub(crate) fn documentEndpoint(cwd: Option<&str>) -> HostResult<Option<String>> {
    if let Some(root) = cwd.filter(|path| path.starts_with("/mnt/operit/")) {
        operit_host_native_common::TerminalDirectory::directory(root)?;
        return Ok(Some(format!("operit-peer-{}", root.rsplit('/').next().unwrap())));
    }
    if !requiresAndroidDocumentBridge(cwd) { return Ok(None); }
    crate::document_filesystem::terminalBridgeEndpoint()?.map(Some)
        .ok_or_else(|| HostError::new("Android document terminal bridge is not active"))
}

/// Enables the document extension only when the selected working directory uses that VFS backend.
pub(crate) fn requiresAndroidDocumentBridge(path: Option<&str>) -> bool {
    path.is_some_and(|path| {
        let path = Path::new(path);
        path.starts_with("/virtual/android/documents") || path.starts_with("/mnt/android/documents")
    })
}

#[cfg(test)]
mod document_bridge_tests {
    use super::*;

    /// Enables the bridge for exact document namespace paths, not neighboring VFS roots.
    #[test]
    fn document_bridge_follows_selected_directory() {
        for path in [
            "/virtual/android/documents/tree/project",
            "/mnt/android/documents/tree/project",
        ] {
            assert!(requiresAndroidDocumentBridge(Some(path)));
        }
        for path in [
            None,
            Some("/operitapp/workspaces/project"),
            Some("/virtual/android/documents-old/project"),
            Some("/virtual/linux/home/project"),
        ] {
            assert!(!requiresAndroidDocumentBridge(path));
        }
    }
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
    std::fs::create_dir_all(rootfsDir.join(value.trim_start_matches('/')))?;
    Ok(())
}

/// Restores owner access to empty top-level Android bind mount placeholders.
#[cfg(target_os = "android")]
fn repairAndroidMountPlaceholders(rootfsDir: &Path) -> HostResult<()> {
    use std::fs::{self, OpenOptions, Permissions};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    use std::sync::Mutex;

    static REPAIR_LOCK: Mutex<()> = Mutex::new(());
    let _guard = REPAIR_LOCK
        .lock()
        .expect("Android mount repair lock poisoned");
    let openDirectory = |path: &Path, flags| {
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_PATH | libc::O_DIRECTORY | flags)
            .open(path)
    };
    let root = openDirectory(rootfsDir, 0)?;
    let rootHandle = PathBuf::from(format!("/proc/self/fd/{}", root.as_raw_fd()));
    for name in ["storage", "sdcard"] {
        let directory = match openDirectory(&rootHandle.join(name), libc::O_NOFOLLOW) {
            Ok(directory) => directory,
            Err(error)
                if matches!(error.raw_os_error(), Some(libc::ENOENT | libc::ENOTDIR | libc::ELOOP)) =>
            {
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        let original = directory.metadata()?.permissions();
        if original.mode() & 0o777 != 0 {
            continue;
        }
        // Use the open directory throughout so replacement of the named entry cannot redirect chmod.
        let handle = format!("/proc/self/fd/{}", directory.as_raw_fd());
        fs::set_permissions(&handle, Permissions::from_mode(original.mode() | 0o700))?;
        let firstEntry = fs::read_dir(&handle).and_then(|mut entries| entries.next().transpose());
        if !matches!(&firstEntry, Ok(None)) {
            fs::set_permissions(&handle, original)?;
        }
        firstEntry?;
    }
    Ok(())
}

#[cfg(all(test, target_os = "android"))]
mod mount_placeholder_tests {
    use super::*;
    use std::fs::{self, Permissions};
    use std::os::unix::fs::{symlink, PermissionsExt};

    /// Repairs empty bind mount directories while preserving other entries and linked targets.
    #[test]
    fn repairs_only_empty_android_mount_placeholders() {
        let fixture = tempfile::tempdir().unwrap();
        let root = fixture.path().join("rootfs");
        let storage = root.join("storage");
        let populated = root.join("sdcard");
        let unrelated = root.join("other");
        let outside = fixture.path().join("outside");
        for directory in [&storage, &populated, &unrelated, &outside] {
            fs::create_dir_all(directory).unwrap();
        }
        fs::write(populated.join("keep"), b"data").unwrap();
        for directory in [&storage, &populated, &unrelated, &outside] {
            fs::set_permissions(directory, Permissions::from_mode(0)).unwrap();
        }

        let target = Path::new("/storage/emulated/0/workspace");
        assert!(ensureRootfsAbsolutePath(&root, target).is_err());
        repairAndroidMountPlaceholders(&root).unwrap();
        assert_eq!(fs::metadata(&storage).unwrap().permissions().mode() & 0o777, 0o700);
        ensureRootfsAbsolutePath(&root, target).unwrap();
        assert!(storage.join("emulated/0/workspace").is_dir());
        assert_eq!(fs::metadata(&populated).unwrap().permissions().mode() & 0o777, 0);
        assert_eq!(fs::metadata(&unrelated).unwrap().permissions().mode() & 0o777, 0);

        fs::set_permissions(&populated, Permissions::from_mode(0o700)).unwrap();
        assert_eq!(fs::read(populated.join("keep")).unwrap(), b"data");
        fs::rename(&populated, root.join("populated")).unwrap();
        symlink(&outside, &populated).unwrap();
        repairAndroidMountPlaceholders(&root).unwrap();
        assert_eq!(fs::metadata(&outside).unwrap().permissions().mode() & 0o777, 0);

        for directory in [unrelated, outside] {
            fs::set_permissions(directory, Permissions::from_mode(0o700)).unwrap();
        }
    }
}
