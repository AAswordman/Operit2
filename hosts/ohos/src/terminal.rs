use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use flate2::read::GzDecoder;
use operit_host_api::{
    HiddenTerminalCommandOutput, HostError, HostResult, TerminalCloseOutput, TerminalCommandOutput,
    TerminalHost, TerminalInfo, TerminalInputOutput, TerminalScreenOutput, TerminalSessionInfo,
    TerminalSessionListEntry, TerminalTypeInfo,
};
use operit_host_native_common::{NativePtyShellCommand, NativePtyTerminalHost};
use sha2::{Digest, Sha256};
use uuid::Uuid;

const PLATFORM: &str = "ohos";
const NATIVE_TERMINAL: &str = "native";
const QEMU_VROOT_TERMINAL: &str = "qemu-vroot";
const SHELL_TERMINAL_TYPE: &str = "shell";
const VROOT_ASSET_DIRECTORY: &str = "ohos-linux";
const VROOT_ROOTFS_DIRECTORY: &str = "rootfs";
const VROOT_ROOTFS_ARCHIVE: &str = "rootfs.tar.gz";
const VROOT_ROOTFS_SHA256: &str = "rootfs.tar.gz.sha256";
const VROOT_INSTALL_MARKER: &str = ".operit-rootfs.sha256";
pub(crate) const VROOT_HOST_WORKING_DIRECTORY_ENV: &str = "OPERIT_OHOS_HOST_WORKING_DIR";
pub(crate) const VROOT_HOST_MOUNT_ROOT: &str = "/mnt/host-root";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum OhosTerminalBackend {
    NativeShell,
    QemuVroot,
}

#[derive(Clone)]
struct OhosVrootRuntime {
    runtimeRoot: PathBuf,
    workspaceRoot: PathBuf,
    api: Arc<crate::linux_terminal::LinuxTerminalApi>,
    installationLock: Arc<Mutex<bool>>,
    customRootfs: Option<PathBuf>,
}

impl OhosVrootRuntime {
    /// Resolves immutable package assets separately from installed user data.
    fn assetDirectory(&self) -> PathBuf { self.runtimeRoot.join(VROOT_ASSET_DIRECTORY) }
    /// Resolves the architecture-specific archive staged by the app owner.
    fn rootfsArchivePath(&self) -> PathBuf { self.assetDirectory().join(VROOT_ROOTFS_ARCHIVE) }
    /// Resolves the archive's SHA-256 provenance file.
    fn rootfsSha256Path(&self) -> PathBuf { self.assetDirectory().join(VROOT_ROOTFS_SHA256) }
    /// Keeps each architecture's installation under a separate storage root.
    fn installationDirectory(&self) -> PathBuf {
        self.assetDirectory().join(std::env::consts::ARCH).join(VROOT_ROOTFS_DIRECTORY)
    }
    /// Selects the on-disk filesystem format expected by the compiled interpreter.
    fn rootfsDirectory(&self) -> PathBuf {
        if let Some(path) = &self.customRootfs { return path.clone(); }
        let root = self.installationDirectory();
        #[cfg(target_arch = "x86_64")]
        let root = root.join("data");
        root
    }
    /// Reports the actual packaged inputs; the loaded API has already been validated.
    fn isAvailable(&self) -> bool {
        self.customRootfs.as_ref().map_or_else(
            || self.rootfsArchivePath().is_file() && self.rootfsSha256Path().is_file(),
            |root| verifyGuestShell(root).is_ok())
    }
    /// Installs a verified root once without replacing an existing user's filesystem.
    fn ensureReady(&self) -> HostResult<()> {
        fs::create_dir_all(&self.workspaceRoot)?;
        let mut installed = self.installationLock.lock().map_err(|_| HostError::new("Linux rootfs installation state poisoned"))?;
        if *installed { return Ok(()); }
        if let Some(root) = &self.customRootfs {
            verifyGuestShell(root)?;
        } else {
            let root = self.installationDirectory();
            let expected = readRootfsSha256(&self.rootfsSha256Path())?;
            if root.exists() {
                if fs::read_to_string(root.join(VROOT_INSTALL_MARKER))?.trim() != expected {
                    return Err(HostError::new("Installed Linux rootfs has different provenance; its user data was preserved"));
                }
            } else {
                verifyRootfsArchiveSha256(&self.rootfsArchivePath(), &expected)?;
                let parent = root.parent().ok_or_else(|| HostError::new("Invalid Linux installation root"))?;
                fs::create_dir_all(parent)?;
                let staged = tempfile::Builder::new().prefix(".rootfs-install-").tempdir_in(parent)?;
                extractRootfsArchive(&self.rootfsArchivePath(), staged.path())?;
                fs::write(staged.path().join(VROOT_INSTALL_MARKER), expected)?;
                fs::rename(staged.path(), &root)?;
            }
            verifyRootfsPayload(&self.rootfsDirectory())?;
        }
        fs::OpenOptions::new().create(true).append(true).open(self.assetDirectory().join("resolv.conf"))?;
        *installed = true;
        Ok(())
    }
}

/// Hosts OpenHarmony native system-shell and embedded Linux Alpine terminal sessions.
#[derive(Clone)]
pub struct OhosTerminalHost {
    nativeShell: NativePtyTerminalHost,
    vrootShell: NativePtyTerminalHost,
    vrootRuntime: OhosVrootRuntime,
    sessionBackends: Arc<Mutex<BTreeMap<String, OhosTerminalBackend>>>,
}

impl OhosTerminalHost {
    /// Resolves downloaded systems through the platform's declared storage layout.
    fn distributionDirectory(&self) -> HostResult<PathBuf> {
        let relative = operit_host_api::RuntimeStorageLayout::TERMINAL_ROOTFS_DIR_PATH
            .strip_prefix("runtime/")
            .ok_or_else(|| HostError::new("Invalid terminal storage definition"))?;
        Ok(self.vrootRuntime.runtimeRoot.join(relative))
    }

    /// Creates the OpenHarmony terminal host for explicit app runtime and workspace roots.
    pub fn new(runtimeRoot: PathBuf, workspaceRoot: PathBuf, bundleName: &str) -> HostResult<Self> {
        let valid_bundle_name = bundleName.split('.').all(|part| {
            !part.is_empty()
                && part.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        });
        if !valid_bundle_name {
            return Err(HostError::new("Invalid OpenHarmony terminal bundle name"));
        }
        let vrootRuntime = OhosVrootRuntime {
            runtimeRoot, workspaceRoot,
            api: crate::linux_terminal::LinuxTerminalApi::load()?,
            installationLock: Arc::default(), customRootfs: None,
        };
        let vrootShell = createVrootShell(&vrootRuntime)?;
        Ok(Self {
            nativeShell: NativePtyTerminalHost::systemShell(),
            vrootShell,
            vrootRuntime,
            sessionBackends: Arc::new(Mutex::new(BTreeMap::new())),
        })
    }

    /// Resolves one public terminal implementation and terminal-type pair.
    fn backendForTerminal(
        &self,
        terminal: &str,
        terminalType: &str,
    ) -> HostResult<OhosTerminalBackend> {
        match (terminal.trim(), terminalType.trim()) {
            (NATIVE_TERMINAL, SHELL_TERMINAL_TYPE) => Ok(OhosTerminalBackend::NativeShell),
            (QEMU_VROOT_TERMINAL, SHELL_TERMINAL_TYPE) => Ok(OhosTerminalBackend::QemuVroot),
            (implementation, kind) => Err(HostError::new(format!(
                "Unsupported OpenHarmony terminal implementation and type: {implementation}/{kind}"
            ))),
        }
    }

    /// Resolves the recorded backend for one terminal session identifier.
    fn backendForSession(&self, sessionId: &str) -> HostResult<OhosTerminalBackend> {
        let sessions = self
            .sessionBackends
            .lock()
            .map_err(|_| HostError::new("OpenHarmony terminal session mutex poisoned"))?;
        sessions.get(sessionId).copied().ok_or_else(|| {
            HostError::new(format!(
                "OpenHarmony terminal session does not exist: {sessionId}"
            ))
        })
    }

    /// Records the backend that owns a live terminal session identifier.
    fn recordSession(&self, sessionId: &str, backend: OhosTerminalBackend) -> HostResult<()> {
        let mut sessions = self
            .sessionBackends
            .lock()
            .map_err(|_| HostError::new("OpenHarmony terminal session mutex poisoned"))?;
        match sessions.insert(sessionId.to_string(), backend) {
            Some(previous) if previous != backend => Err(HostError::new(format!(
                "OpenHarmony terminal session backend conflicts for {sessionId}"
            ))),
            _ => Ok(()),
        }
    }

    /// Removes a recorded terminal session after its owner closes it.
    fn removeSession(&self, sessionId: &str) -> HostResult<()> {
        let mut sessions = self
            .sessionBackends
            .lock()
            .map_err(|_| HostError::new("OpenHarmony terminal session mutex poisoned"))?;
        sessions.remove(sessionId).map(|_| ()).ok_or_else(|| {
            HostError::new(format!(
                "OpenHarmony terminal session does not exist: {sessionId}"
            ))
        })
    }

    /// Returns the shared PTY host owned by one OpenHarmony terminal backend.
    fn ptyHost(&self, backend: OhosTerminalBackend) -> &NativePtyTerminalHost {
        match backend {
            OhosTerminalBackend::NativeShell => &self.nativeShell,
            OhosTerminalBackend::QemuVroot => &self.vrootShell,
        }
    }

    /// Verifies that the requested OpenHarmony terminal backend is ready to start.
    fn prepareBackend(&self, backend: OhosTerminalBackend) -> HostResult<()> {
        match backend {
            OhosTerminalBackend::NativeShell => Ok(()),
            OhosTerminalBackend::QemuVroot => self.vrootRuntime.ensureReady(),
        }
    }
}

impl TerminalHost for OhosTerminalHost {
    /// Only the embedded interpreter can route file operations through Core.
    fn mountRemoteDirectory(&self, terminal: &str, directory: Arc<dyn operit_host_api::TerminalDirectory>) -> HostResult<operit_host_api::TerminalDirectoryMount> {
        if terminal != QEMU_VROOT_TERMINAL { return Err(HostError::new("Remote mounts require an embedded Linux terminal")); }
        self.vrootRuntime.api.enablePeerMounts()?;
        operit_host_native_common::TerminalDirectory::mount(directory)
    }

    /// Launches raw PTY processes on the exact native or QEMU backend.
    fn openTerminalSession(&self, request: &operit_host_api::TerminalSessionRequest) -> HostResult<TerminalSessionInfo> {
        let backend = self.backendForTerminal(&request.terminal, &request.terminalType)?;
        self.prepareBackend(backend)?;
        let mut selected = request.clone();
        selected.terminal = "native".into();
        let session = self.ptyHost(backend).openTerminalSession(&selected)?;
        self.recordSession(&session.sessionId, backend)?;
        Ok(mapSessionInfo(session, backend))
    }

    /// Offers ARM64 Linux images executable by the registered embedded Linux runtime.
    fn terminalDistributions(&self) -> HostResult<Vec<operit_host_api::TerminalDistribution>> {
        #[cfg(target_arch = "aarch64")]
        let distributions = operit_host_native_common::TerminalRootfs::distributions();
        #[cfg(not(target_arch = "aarch64"))]
        let distributions = Vec::new();
        Ok(distributions)
    }

    /// Lists managed systems at the platform's declared runtime storage location.
    fn terminalDistributionStorage(&self) -> HostResult<Option<operit_host_api::TerminalDistributionStorage>> {
        Ok(Some(operit_host_native_common::TerminalRootfs::storage(
            &self.distributionDirectory()?, false,
        )?))
    }

    /// Removes only a selected managed system without touching the bundled Alpine runtime.
    fn removeTerminalDistribution(&self, instanceId: &str) -> HostResult<()> {
        operit_host_native_common::TerminalRootfs::remove(&self.distributionDirectory()?, instanceId)
    }

    /// Resolves all saved launch aliases before uninstalling a managed filesystem.
    fn terminalDistributionProfileIds(&self, instanceId: &str, profiles: &[operit_host_api::TerminalProfile]) -> HostResult<Vec<String>> {
        operit_host_native_common::TerminalRootfs::profileIds(&self.distributionDirectory()?, instanceId, profiles)
    }

    /// Serializes archive cleanup with all platform-supported distribution installers.
    fn clearTerminalDistributionCache(&self) -> HostResult<()> {
        operit_host_native_common::TerminalRootfs::clearCache(&self.distributionDirectory()?)
    }

    /// Installs independent rootfs instances without changing the bundled Alpine runtime.
    fn installTerminalDistribution(
        &self,
        distributionId: &str,
        instanceId: &str,
        name: &str,
        control: operit_host_api::HttpDownloadControl,
        progress: operit_host_api::TerminalInstallProgressCallback,
    ) -> HostResult<operit_host_api::TerminalProfile> {
        if !self.terminalDistributions()?.iter().any(|entry| entry.id == distributionId) {
            return Err(HostError::new("This interpreter does not support the selected distribution architecture"));
        }
        operit_host_native_common::TerminalRootfs::install(
            &self.distributionDirectory()?,
            distributionId,
            instanceId,
            name,
            QEMU_VROOT_TERMINAL,
            SHELL_TERMINAL_TYPE,
            control,
            progress,
        )
    }

    /// Removes only a fresh host-owned instance when durable profile registration fails.
    fn discardTerminalDistribution(&self, instanceId: &str) -> HostResult<()> {
        operit_host_native_common::TerminalRootfs::discard(&self.distributionDirectory()?, instanceId)
    }

    /// Registers a separate root filesystem for the embedded Linux implementation.
    fn terminalProfileSupport(&self) -> HostResult<Vec<operit_host_api::TerminalProfileSupport>> {
        Ok(self
            .terminalInfo()?
            .types
            .into_iter()
            .map(|entry| operit_host_api::TerminalProfileSupport {
                fields: if entry.terminal == QEMU_VROOT_TERMINAL {
                    vec!["rootfs".into()]
                } else {
                    Vec::new()
                },
                terminal: entry.terminal,
                terminalType: entry.terminalType,
                fieldChoices: None,
            })
            .collect())
    }
    /// Builds a embedded Linux profile without applying Alpine installation steps to a foreign distro.
    fn configuredTerminal(
        &self,
        profile: &operit_host_api::TerminalProfile,
    ) -> HostResult<Arc<dyn TerminalHost>> {
        self.backendForTerminal(&profile.terminal, &profile.terminalType)?;
        if profile.terminal != QEMU_VROOT_TERMINAL || profile.options.len() != 1 {
            return Err(HostError::new(
                "Only rootfs can be configured for embedded Linux",
            ));
        }
        let rootfs = profile
            .options
            .get("rootfs")
            .ok_or_else(|| HostError::new("embedded Linux rootfs is required"))?;
        let mut runtime = self.vrootRuntime.clone();
        runtime.installationLock = Arc::default();
        runtime.customRootfs = Some(PathBuf::from(rootfs));
        runtime.ensureReady()?;
        Ok(Arc::new(Self {
            nativeShell: NativePtyTerminalHost::systemShell(),
            vrootShell: createVrootShell(&runtime)?,
            vrootRuntime: runtime,
            sessionBackends: Arc::default(),
        }))
    }

    /// Resolves Linux guest paths separately from native OpenHarmony paths.
    fn resolveWorkingDirectory(
        &self,
        terminal: &str,
        terminalType: &str,
        workingDir: &str,
        resolveHostDirectory: &dyn Fn(&str) -> HostResult<String>,
    ) -> HostResult<String> {
        match self.backendForTerminal(terminal, terminalType)? {
            OhosTerminalBackend::QemuVroot => {
                operit_host_api::TerminalWorkingDirectory::resolveLinuxGuestDirectory(
                    workingDir,
                    &|path| resolveHostDirectory(path).map(|native| format!("{VROOT_HOST_MOUNT_ROOT}{native}")),
                )
            }
            OhosTerminalBackend::NativeShell => resolveHostDirectory(workingDir),
        }
    }

    /// Returns OpenHarmony native-shell and embedded Linux terminal capabilities.
    fn terminalInfo(&self) -> HostResult<TerminalInfo> {
        Ok(TerminalInfo {
            platform: PLATFORM.to_string(),
            terminal: QEMU_VROOT_TERMINAL.to_string(),
            terminalType: SHELL_TERMINAL_TYPE.to_string(),
            types: vec![
                TerminalTypeInfo {
                    terminal: QEMU_VROOT_TERMINAL.to_string(),
                    terminalType: SHELL_TERMINAL_TYPE.to_string(),
                    available: self.vrootRuntime.isAvailable(),
                    description: "OpenHarmony embedded Linux Alpine Linux shell".to_string(),
                    nameKey: Some("terminalBuiltinOhosLinux".into()),
                },
                TerminalTypeInfo {
                    terminal: NATIVE_TERMINAL.to_string(),
                    terminalType: SHELL_TERMINAL_TYPE.to_string(),
                    available: Path::new("/bin/sh").is_file(),
                    description: "OpenHarmony system /bin/sh terminal".to_string(),
                    nameKey: Some("terminalBuiltinOhosSystem".into()),
                },
            ],
        })
    }

    /// Starts a PTY session in one exact OpenHarmony terminal implementation.
    fn startPtySession(
        &self,
        sessionName: &str,
        terminal: &str,
        terminalType: &str,
        workingDir: &str,
        rows: u16,
        cols: u16,
    ) -> HostResult<String> {
        let backend = self.backendForTerminal(terminal, terminalType)?;
        self.prepareBackend(backend)?;
        if backend == OhosTerminalBackend::QemuVroot && !Path::new(workingDir).is_absolute() {
            return Err(HostError::new(format!(
                "OpenHarmony qemu-vroot working directory must be absolute: {workingDir}"
            )));
        }
        let sessionId = self.ptyHost(backend).startPtySession(
            sessionName,
            NATIVE_TERMINAL,
            SHELL_TERMINAL_TYPE,
            workingDir,
            rows,
            cols,
        )?;
        self.recordSession(&sessionId, backend)?;
        Ok(sessionId)
    }

    /// Reads pending PTY bytes from a recorded OpenHarmony terminal session.
    /// Awaits binary output from the backend that owns this exact session.
    fn nextPtySessionOutput<'a>(&'a self, sessionId: &'a str) -> operit_host_api::TerminalPtyOutputFuture<'a> {
        Box::pin(async move {
            let backend = self.backendForSession(sessionId)?;
            self.ptyHost(backend).nextPtySessionOutput(sessionId).await
        })
    }

    fn readPtySession(&self, sessionId: &str) -> HostResult<Vec<u8>> {
        let backend = self.backendForSession(sessionId)?;
        self.ptyHost(backend).readPtySession(sessionId)
    }

    /// Writes PTY bytes to a recorded OpenHarmony terminal session.
    fn writePtySession(&self, sessionId: &str, data: &[u8]) -> HostResult<usize> {
        let backend = self.backendForSession(sessionId)?;
        self.ptyHost(backend).writePtySession(sessionId, data)
    }

    /// Resizes one recorded OpenHarmony terminal PTY.
    fn resizePtySession(&self, sessionId: &str, rows: u16, cols: u16) -> HostResult<()> {
        let backend = self.backendForSession(sessionId)?;
        self.ptyHost(backend)
            .resizePtySession(sessionId, rows, cols)
    }

    /// Polls one recorded OpenHarmony terminal PTY for an exit code.
    fn pollPtyExitCode(&self, sessionId: &str) -> HostResult<Option<i32>> {
        let backend = self.backendForSession(sessionId)?;
        self.ptyHost(backend).pollPtyExitCode(sessionId)
    }

    /// Awaits the exit notification from the selected OpenHarmony backend.
    fn waitPtyExitCode<'a>(&'a self, sessionId: &'a str) -> operit_host_api::HostOperationFuture<'a, i32> {
        Box::pin(async move {
            let backend = self.backendForSession(sessionId)?;
            self.ptyHost(backend).waitPtyExitCode(sessionId).await
        })
    }


    /// Closes one recorded OpenHarmony terminal PTY.
    fn closePtySession(&self, sessionId: &str) -> HostResult<()> {
        let backend = self.backendForSession(sessionId)?;
        self.ptyHost(backend).closePtySession(sessionId)?;
        self.removeSession(sessionId)
    }

    /// Lists all visible OpenHarmony native-shell and embedded Linux sessions.
    fn listSessions(&self) -> HostResult<Vec<TerminalSessionListEntry>> {
        let nativeSessions = self.nativeShell.listSessions()?;
        let vrootSessions = self.vrootShell.listSessions()?;
        let mut sessions = Vec::with_capacity(nativeSessions.len() + vrootSessions.len());
        for session in nativeSessions {
            self.recordSession(&session.sessionId, OhosTerminalBackend::NativeShell)?;
            sessions.push(mapSessionEntry(session, OhosTerminalBackend::NativeShell));
        }
        for session in vrootSessions {
            self.recordSession(&session.sessionId, OhosTerminalBackend::QemuVroot)?;
            sessions.push(mapSessionEntry(session, OhosTerminalBackend::QemuVroot));
        }
        Ok(sessions)
    }

    /// Creates or returns a named embedded Linux Alpine session used by tools and plugins.
    fn createOrGetSession(&self, sessionName: &str) -> HostResult<TerminalSessionInfo> {
        self.createOrGetTypedSession(sessionName, SHELL_TERMINAL_TYPE)
    }

    /// Creates or reuses the requested interpreter in the configured embedded Linux backend.
    fn createOrGetTypedSession(
        &self,
        sessionName: &str,
        terminalType: &str,
    ) -> HostResult<TerminalSessionInfo> {
        let backend = self.backendForTerminal(QEMU_VROOT_TERMINAL, terminalType)?;
        self.prepareBackend(backend)?;
        let session = self
            .vrootShell
            .createOrGetTypedSession(sessionName, terminalType)?;
        self.recordSession(&session.sessionId, backend)?;
        Ok(mapSessionInfo(session, backend))
    }

    /// Creates sessions in the exact selected backend rather than assuming embedded Linux.
    fn createOrGetTerminalSession(&self, name: &str, terminal: &str, kind: &str) -> HostResult<TerminalSessionInfo> {
        let backend = self.backendForTerminal(terminal, kind)?;
        self.prepareBackend(backend)?;
        let session = self.ptyHost(backend).createOrGetTypedSession(name, kind)?;
        self.recordSession(&session.sessionId, backend)?;
        Ok(mapSessionInfo(session, backend))
    }

    /// Executes one command in a recorded OpenHarmony terminal session.
    fn executeInSession(
        &self,
        sessionId: &str,
        command: &str,
        timeoutMs: u64,
    ) -> HostResult<TerminalCommandOutput> {
        let backend = self.backendForSession(sessionId)?;
        self.ptyHost(backend)
            .executeInSession(sessionId, command, timeoutMs)
            .map(|output| mapCommandOutput(output, backend))
    }

    /// Executes one hidden command in the primary embedded Linux Alpine environment.
    fn executeInSessionStreaming(
        &self,
        sessionId: &str,
        command: &str,
        timeoutMs: u64,
        onOutput: &mut dyn FnMut(&[u8]) -> HostResult<()>,
    ) -> HostResult<TerminalCommandOutput> {
        let backend = self.backendForSession(sessionId)?;
        self.ptyHost(backend)
            .executeInSessionStreaming(sessionId, command, timeoutMs, onOutput)
            .map(|output| mapCommandOutput(output, backend))
    }

    /// Preserves the selected backend while observing its command through producer events.
    fn beginInSessionStreaming(self: Arc<Self>, sessionId: String, command: String, timeoutMs: u64)
        -> HostResult<Box<dyn operit_host_api::TerminalCommand::TerminalCommandExecution>> {
        let backend = self.backendForSession(&sessionId)?;
        let execution = Arc::new(self.ptyHost(backend).clone())
            .beginInSessionStreaming(sessionId, command, timeoutMs)?;
        Ok(operit_host_api::TerminalCommand::mapTerminalCommandExecution(
            execution, move |output| Ok(mapCommandOutput(output, backend)),
        ))
    }

    /// Executes one hidden command in the primary embedded Linux Alpine environment.
    fn executeHiddenCommand(
        &self,
        command: &str,
        executorKey: &str,
        timeoutMs: u64,
    ) -> HostResult<HiddenTerminalCommandOutput> {
        let backend = OhosTerminalBackend::QemuVroot;
        self.prepareBackend(backend)?;
        self.vrootShell
            .executeHiddenCommand(command, executorKey, timeoutMs)
            .map(|output| mapHiddenCommandOutput(output, backend))
    }

    /// Sends text or a control sequence to a recorded OpenHarmony terminal session.
    fn inputInSession(
        &self,
        sessionId: &str,
        input: Option<&str>,
        control: Option<&str>,
    ) -> HostResult<TerminalInputOutput> {
        let backend = self.backendForSession(sessionId)?;
        self.ptyHost(backend)
            .inputInSession(sessionId, input, control)
    }

    /// Closes one recorded OpenHarmony terminal session.
    fn closeSession(&self, sessionId: &str) -> HostResult<TerminalCloseOutput> {
        let backend = self.backendForSession(sessionId)?;
        let output = self.ptyHost(backend).closeSession(sessionId)?;
        self.removeSession(sessionId)?;
        Ok(output)
    }

    /// Atomically close only the named idle session on its owning backend.
    fn closeSessionIfIdle(&self, sessionId: &str, sessionName: &str) -> HostResult<TerminalCloseOutput> {
        let backend = self.backendForSession(sessionId)?;
        let output = self.ptyHost(backend).closeSessionIfIdle(sessionId, sessionName)?;
        self.removeSession(sessionId)?;
        Ok(output)
    }

    /// Reads the screen state from a recorded OpenHarmony terminal session.
    fn getSessionScreen(&self, sessionId: &str) -> HostResult<TerminalScreenOutput> {
        let backend = self.backendForSession(sessionId)?;
        self.ptyHost(backend)
            .getSessionScreen(sessionId)
            .map(|output| mapScreenOutput(output, backend))
    }
}

/// Uses the shared POSIX command protocol over an interpreter-owned software PTY.
fn createVrootShell(runtime: &OhosVrootRuntime) -> HostResult<NativePtyTerminalHost> {
    let api = runtime.api.clone();
    let root = runtime.rootfsDirectory();
    let mut mounts = vec![runtime.runtimeRoot.clone(), runtime.workspaceRoot.clone()];
    mounts.sort(); mounts.dedup();
    NativePtyTerminalHost::customShell(NativePtyShellCommand {
        program: "/bin/sh".into(),
        arguments: vec!["-c".into(),
            "cd \"$OPERIT_OHOS_HOST_WORKING_DIR\" || exit; exec /bin/sh \"$@\"".into(),
            "operit-shell".into(), "-i".into()],
        description: "OpenHarmony embedded Linux shell".into(),
        processWorkingDirectory: "/".into(),
        defaultSessionWorkingDirectory: format!("{VROOT_HOST_MOUNT_ROOT}{}", runtime.workspaceRoot.display()),
        environment: vec![("PATH".into(), "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin".into()),
            ("HOME".into(), "/root".into()), ("SHELL".into(), "/bin/sh".into()),
            ("NODE_OPTIONS".into(), "--jitless".into()),
            ("OPERIT_LINUX_RESOLVER".into(), format!("{VROOT_HOST_MOUNT_ROOT}{}/resolv.conf", runtime.assetDirectory().display()))],
        sessionWorkingDirectoryEnvironment: VROOT_HOST_WORKING_DIRECTORY_ENV.into(),
    }).map(|host| host.withPtyFactory(move |size, directories| {
        let mut paths = mounts.clone();
        for directory in directories.iter().map(std::path::PathBuf::from) {
            if !paths.iter().any(|root| directory.starts_with(root)) { paths.push(directory); }
        }
        api.open(&root, &paths, size)
    }))
}

/// Returns the public implementation name for one OpenHarmony terminal backend.
fn terminalName(backend: OhosTerminalBackend) -> &'static str {
    match backend {
        OhosTerminalBackend::NativeShell => NATIVE_TERMINAL,
        OhosTerminalBackend::QemuVroot => QEMU_VROOT_TERMINAL,
    }
}

/// Maps an inner terminal session descriptor to its OpenHarmony public identity.
fn mapSessionInfo(
    mut session: TerminalSessionInfo,
    backend: OhosTerminalBackend,
) -> TerminalSessionInfo {
    session.platform = PLATFORM.to_string();
    session.terminal = terminalName(backend).to_string();
    session.terminalType = SHELL_TERMINAL_TYPE.to_string();
    session
}

/// Maps an inner terminal command result to its OpenHarmony public identity.
fn mapCommandOutput(
    mut output: TerminalCommandOutput,
    backend: OhosTerminalBackend,
) -> TerminalCommandOutput {
    output.platform = PLATFORM.to_string();
    output.terminal = terminalName(backend).to_string();
    output.terminalType = SHELL_TERMINAL_TYPE.to_string();
    output
}

/// Maps an inner hidden terminal command result to its OpenHarmony public identity.
fn mapHiddenCommandOutput(
    mut output: HiddenTerminalCommandOutput,
    backend: OhosTerminalBackend,
) -> HiddenTerminalCommandOutput {
    output.platform = PLATFORM.to_string();
    output.terminal = terminalName(backend).to_string();
    output.terminalType = SHELL_TERMINAL_TYPE.to_string();
    output
}

/// Maps an inner terminal screen result to its OpenHarmony public identity.
fn mapScreenOutput(
    mut output: TerminalScreenOutput,
    backend: OhosTerminalBackend,
) -> TerminalScreenOutput {
    output.platform = PLATFORM.to_string();
    output.terminal = terminalName(backend).to_string();
    output.terminalType = SHELL_TERMINAL_TYPE.to_string();
    output
}

/// Maps an inner terminal session listing entry to its OpenHarmony public identity.
fn mapSessionEntry(
    mut session: TerminalSessionListEntry,
    backend: OhosTerminalBackend,
) -> TerminalSessionListEntry {
    session.platform = PLATFORM.to_string();
    session.terminal = terminalName(backend).to_string();
    session.terminalType = SHELL_TERMINAL_TYPE.to_string();
    session
}

/// Reads the canonical SHA-256 value from one packaged checksum file.
fn readRootfsSha256(path: &Path) -> HostResult<String> {
    let content = fs::read_to_string(path).map_err(|error| {
        HostError::new(format!(
            "OpenHarmony vroot rootfs checksum cannot be read: {}: {error}",
            path.to_string_lossy()
        ))
    })?;
    let value = content.split_whitespace().next().ok_or_else(|| {
        HostError::new(format!(
            "OpenHarmony vroot rootfs checksum is empty: {}",
            path.to_string_lossy()
        ))
    })?;
    if value.len() != 64 || !value.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(HostError::new(format!(
            "OpenHarmony vroot rootfs checksum is invalid: {}",
            path.to_string_lossy()
        )));
    }
    Ok(value.to_ascii_lowercase())
}

/// Verifies that one packaged rootfs archive has the expected SHA-256 value.
fn verifyRootfsArchiveSha256(path: &Path, expectedChecksum: &str) -> HostResult<()> {
    let mut reader = BufReader::new(File::open(path).map_err(|error| {
        HostError::new(format!(
            "OpenHarmony vroot rootfs archive cannot be opened: {}: {error}",
            path.to_string_lossy()
        ))
    })?);
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    let actualChecksum = format!("{:x}", digest.finalize());
    if actualChecksum != expectedChecksum {
        return Err(HostError::new(format!(
            "OpenHarmony vroot rootfs checksum mismatch: expected {expectedChecksum}, got {actualChecksum}"
        )));
    }
    Ok(())
}

/// Extracts one gzip-compressed Alpine rootfs archive into a newly created directory.
fn extractRootfsArchive(archivePath: &Path, destination: &Path) -> HostResult<()> {
    let archiveFile = File::open(archivePath)?;
    let decoder = GzDecoder::new(BufReader::new(archiveFile));
    operit_host_native_common::TerminalRootfs::extractBundled(decoder, destination).map_err(|error| {
        HostError::new(format!(
            "OpenHarmony vroot rootfs extraction failed: {}", error.message
        ))
    })
}

/// Checks the shell launched by downloaded systems through the guest link resolver.
fn verifyGuestShell(root: &Path) -> HostResult<()> {
    let shell = operit_host_native_common::RootfsSymlink::resolve(root, Path::new("bin/sh"))?;
    verifyExecutable(&shell)
}

/// Verifies the runtimes supplied by the offline Alpine image.
fn verifyRootfsPayload(root: &Path) -> HostResult<()> {
    verifyExecutable(&root.join("bin/busybox"))?;
    #[cfg(target_arch = "x86_64")]
    if !root.parent().is_some_and(|parent| parent.join("meta.db").is_file()) {
        return Err(HostError::new("iSH requires its fakefs metadata database beside data/"));
    }
    Ok(())
}

/// Checks the guest executable against the embedded interpreter.
fn verifyExecutable(path: &Path) -> HostResult<()> {
    let mut file = File::open(path)?;
    let mut header = [0u8; 20];
    file.read_exact(&mut header)?;
    #[cfg(target_arch = "x86_64")]
    let architecture = (1, 3u16);
    #[cfg(not(target_arch = "x86_64"))]
    let architecture = (2, 183u16);
    if &header[..4] != b"\x7fELF" || header[4] != architecture.0 || u16::from_le_bytes([header[18], header[19]]) != architecture.1 {
        return Err(HostError::new("Linux rootfs executable architecture does not match this interpreter"));
    }
    Ok(())
}
