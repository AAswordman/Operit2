use operit_host_api::TerminalPtyOutput::TerminalPtyOutputBuffer;
use operit_host_api::terminalSessionKey as sessionKey;
use operit_host_api::TerminalProfiles::{profileMounts, TerminalMount};
use operit_host_api::TerminalText::{appendPtyOutput as appendAndroidPtyOutput, dropCommandEcho, nonBlank, renderTerminalText, rfindBytes, stripPtyDeviceStatusReports, stripPtyPromptMarkers, scanPtyOutput, updatePtyCursor as updateAndroidPtyCursor, PtyCursor as AndroidPtyCursor};
use std::collections::{BTreeMap, VecDeque};
use std::env;
use std::ffi::CString;
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use operit_host_api::{
    HiddenTerminalCommandOutput, HostError, HostResult, TerminalCloseOutput, TerminalCommandOutput,
    TerminalHost, TerminalInfo, TerminalInputOutput, TerminalScreenOutput, TerminalSessionInfo,
    TerminalSessionListEntry, TerminalTypeInfo,
};
use uuid::Uuid;

use crate::runtime_common::requiredAndroidRuntimePath;
use crate::terminal_termux::{self, TermuxControl, TermuxLauncher};

#[cfg(target_os = "android")]
use std::ptr;

static NEXT_TERMINAL_ID: AtomicU64 = AtomicU64::new(1);
const PTY_OUTPUT_LIMIT: usize = 16 * 1024 * 1024;
const PTY_PROMPT_MARKER_PREFIX: &[u8] = b"\x1b]133;OperitPrompt=";
const PTY_PROMPT_MARKER_END: u8 = 7;
const PLATFORM: &str = "android";
const PROOT_TERMINAL: &str = "proot";
const CHROOT_TERMINAL: &str = "chroot";
const TERMUX_TERMINAL: &str = "termux";
const ANDROID_SYSTEM_TERMINAL: &str = "android-system";
const MT_EXTENSION: &str = "mtExtension";
const PRIMARY_TERMINAL_TYPE: &str = "bash";

/// Keeps downloaded Linux systems and installation files in the owner's fixed private storage.
pub(crate) fn androidTerminalRootfsDirectory() -> HostResult<std::path::PathBuf> {
    Ok(requiredAndroidRuntimePath("OPERIT_ANDROID_INTERNAL_ROOT")?.join("android-runtime/distributions"))
}

/// Mounts opaque document resources at their VFS addresses without exposing provider paths.
fn mountAndroidWorkingDirectory(
    vfsPath: &str,
    path: &str,
    documentOperation: &dyn Fn(serde_json::Value) -> HostResult<serde_json::Value>,
) -> HostResult<String> {
    let Some(resource) = operit_host_api::FileSystemResource::FileSystemResource::parse(path)? else {
        return Ok(path.to_string());
    };
    if resource.backend != "android_documents" {
        return Err(HostError::new("Unsupported Android terminal filesystem backend"));
    }
    let value = documentOperation(serde_json::json!({
        "operation": "mountTerminalDirectory", "path": path, "mountPoint": vfsPath,
    }))?;
    if value.as_str() != Some(vfsPath) {
        return Err(HostError::new("Android document bridge returned an invalid mount point"));
    }
    Ok(vfsPath.to_string())
}
type RawFd = i32;
#[cfg(target_os = "android")]
type AndroidPid = libc::pid_t;
#[cfg(not(target_os = "android"))]
type AndroidPid = i32;

#[cfg(target_os = "android")]
#[link(name = "log")]
extern "C" {
    fn __android_log_write(
        priority: libc::c_int,
        tag: *const libc::c_char,
        text: *const libc::c_char,
    ) -> libc::c_int;
}

#[derive(Clone, Default)]
pub struct AndroidTerminalHost {
    state: Arc<Mutex<AndroidTerminalState>>,
    profile: Option<operit_host_api::TerminalProfile>,
    termuxLauncher: Option<TermuxLauncher>,
    manualBashAccess: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
}

#[derive(Default)]
struct AndroidTerminalState {
    sessionNameToId: BTreeMap<String, String>,
    hiddenExecutorKeyToSessionId: BTreeMap<String, String>,
    ptySessions: BTreeMap<String, AndroidPtySession>,
}

struct AndroidPtySession {
    sessionName: String,
    terminal: String,
    terminalType: String,
    workingDir: String,
    process: AndroidPtyProcess,
    masterFd: RawFd,
    writer: Arc<Mutex<RawFd>>,
    reader: Option<Box<dyn FnOnce() + Send>>,
    output: Arc<TerminalPtyOutputBuffer>,
    commandOutput: AndroidPtyCommandOutput,
    screenOutput: Arc<Mutex<VecDeque<u8>>>,
    commandRunning: bool,
    processOwned: bool,
    fullAccess: bool,
    exitCode: Option<i32>,
}

type AndroidPtyCommandOutput = Arc<operit_host_api::TerminalCommand::TerminalCommandBuffer>;

/// Keeps remote process ownership distinct from local child PIDs.
enum AndroidPtyProcess {
    Local(AndroidPid, Vec<String>),
    Shizuku(i32),
    Termux(TermuxControl),
}

type AndroidPtyCursorState = Arc<Mutex<AndroidPtyCursor>>;

impl Drop for AndroidPtySession {
    /// Releases session resources when a caller drops an open session.
    fn drop(&mut self) {
        if let Err(error) = self.shutdown() { androidLogError(&error.message); }
    }
}

impl AndroidPtySession {
    /// Releases both PTY handles and reaps the child exactly once.
    fn shutdown(&mut self) -> HostResult<()> {
        self.output.close();
        self.commandOutput.fail(HostError::new("Terminal session was closed"));
        // Snapshot and signal before closing the PTY can make the tracer exit.
        let terminated = match &mut self.process {
            AndroidPtyProcess::Local(pid, arguments) => {
                let process = AndroidPtyProcess::Local(std::mem::replace(pid, 0), std::mem::take(arguments));
                terminateAndroidPtyProcess(&process)
            }
            process => terminateAndroidPtyProcess(process),
        };
        let fd = {
            let mut writer = self.writer.lock().unwrap_or_else(|error| error.into_inner());
            std::mem::replace(&mut *writer, -1)
        };
        if fd >= 0 {
            #[cfg(target_os = "android")]
            unsafe { libc::close(fd); }
        }
        if let Some(close) = self.reader.take() { close(); }
        terminated
    }
}

impl AndroidTerminalHost {
    pub fn new() -> Self {
        Self::default()
    }

    /// Binds Termux service launches to the Android application that hosts the runtime UI.
    pub fn withTermuxLauncher(mut self, launcher: TermuxLauncher) -> Self {
        self.termuxLauncher = Some(launcher);
        self
    }

    /// Read the current permission mode for each new manual native Bash PTY.
    pub fn withManualBashAccess(mut self, access: Arc<dyn Fn() -> bool + Send + Sync>) -> Self {
        self.manualBashAccess = Some(access);
        self
    }

    fn manualFullAccess(&self, terminal: &str, kind: &str) -> bool {
        terminal == ANDROID_SYSTEM_TERMINAL && kind == "bash"
            && self.manualBashAccess.as_ref().is_some_and(|read| read())
    }

    /// Starts an Android PTY session for one exact terminal implementation and type.
    pub fn startPtySession(
        &self,
        sessionName: &str,
        terminal: &str,
        terminalType: &str,
        workingDir: &str,
        rows: u16,
        cols: u16,
    ) -> HostResult<String> {
        let normalizedSessionName = nonBlank(sessionName, "session_name")?;
        let normalizedTerminalType = requireAndroidTerminal(terminal, terminalType)?;
        if self.implementation(&normalizedTerminalType)? != terminal.trim() {
            return Err(HostError::new("Android terminal requires a matching launch profile"));
        }
        let workDir = nonBlank(workingDir, "working_directory")?;
        let fullAccess = self.manualFullAccess(terminal.trim(), &normalizedTerminalType);
        let session = createAndroidPtySession(
            self.profile.as_ref(),
            self.termuxLauncher.as_ref(),
            normalizedSessionName,
            normalizedTerminalType,
            workDir,
            rows,
            cols,
            fullAccess,
        )?;
        let sessionId = nextTerminalId();
        let mut state = self.lockState()?;
        state.ptySessions.insert(sessionId.clone(), session);
        Ok(sessionId)
    }

    /// Resolves an exact implementation without conflating two Bash launchers.
    fn implementation(&self, terminalType: &str) -> HostResult<&str> {
        if let Some(profile) = &self.profile {
            if profile.terminalType != terminalType {
                return Err(HostError::new("Interpreter does not match Android terminal profile"));
            }
            requireAndroidTerminal(&profile.terminal, terminalType)?;
            return Ok(&profile.terminal);
        }
        androidTerminalName(terminalType)
    }

    pub fn readPtySession(&self, sessionId: &str) -> HostResult<Vec<u8>> {
        let mut state = self.lockState()?;
        let session = state.ptySessions.get_mut(sessionId).ok_or_else(|| {
            HostError::new(format!("Android PTY session does not exist: {sessionId}"))
        })?;
        session.output.read()
    }

    pub fn writePtySession(&self, sessionId: &str, data: &[u8]) -> HostResult<usize> {
        let writer = {
            let state = self.lockState()?;
            state.ptySessions.get(sessionId).ok_or_else(|| {
                HostError::new(format!("Android PTY session does not exist: {sessionId}"))
            })?.writer.clone()
        };
        writeAndroidPtyBytes(&writer, data)
    }

    pub fn resizePtySession(&self, sessionId: &str, rows: u16, cols: u16) -> HostResult<()> {
        let mut state = self.lockState()?;
        let session = state.ptySessions.get_mut(sessionId).ok_or_else(|| {
            HostError::new(format!("Android PTY session does not exist: {sessionId}"))
        })?;
        resizeAndroidPtyProcess(&mut session.process, session.masterFd, rows, cols)
    }

    pub fn pollPtyExitCode(&self, sessionId: &str) -> HostResult<Option<i32>> {
        let mut state = self.lockState()?;
        let session = state.ptySessions.get_mut(sessionId).ok_or_else(|| {
            HostError::new(format!("Android PTY session does not exist: {sessionId}"))
        })?;
        if let Some(exitCode) = session.exitCode {
            return Ok(Some(exitCode));
        }
        let exitCode = pollPidExitCode(&mut session.process)?;
        if let Some(code) = exitCode {
            session.exitCode = Some(code);
            session.commandRunning = false;
        }
        Ok(exitCode)
    }

    /// Removes session mappings before tearing down its process outside the registry lock.
    pub fn closePtySession(&self, sessionId: &str) -> HostResult<()> {
        let mut removed = {
            let mut state = self.lockState()?;
            let removed = state.ptySessions.remove(sessionId).ok_or_else(|| {
                HostError::new(format!("Android PTY session does not exist: {sessionId}"))
            })?;
            removeAndroidSessionMappings(&mut state, sessionId);
            removed
        };
        // Process teardown may block and must not hold the terminal registry lock.
        removed.shutdown()
    }

    pub fn terminalDebugInfo(&self, workingDir: &str) -> HostResult<BTreeMap<String, String>> {
        androidTerminalDebugInfo(workingDir)
    }

    fn lockState(&self) -> HostResult<std::sync::MutexGuard<'_, AndroidTerminalState>> {
        self.state
            .lock()
            .map_err(|_| HostError::new("android terminal state mutex poisoned"))
    }

    fn createOrGetTypedSessionWithAccess(
        &self,
        sessionName: &str,
        terminalType: &str,
        fullAccess: bool,
    ) -> HostResult<TerminalSessionInfo> {
        let normalizedSessionName = nonBlank(sessionName, "session_name")?;
        let normalizedTerminalType = nonBlank(terminalType, "type")?;
        let terminal = self.implementation(&normalizedTerminalType)?;
        let key = sessionKey(&normalizedTerminalType, &normalizedSessionName);
        let stale = {
            let mut state = self.lockState()?;
            if let Some(sessionId) = state.sessionNameToId.get(&key).cloned() {
                if let Some(session) = state.ptySessions.get(&sessionId) {
                    if session.fullAccess == fullAccess {
                        return Ok(TerminalSessionInfo {
                            sessionId,
                            sessionName: normalizedSessionName,
                            platform: PLATFORM.to_string(),
                            terminal: terminal.to_string(),
                            terminalType: normalizedTerminalType,
                            isNewSession: false,
                        });
                    }
                }
                state.sessionNameToId.remove(&key);
                state.ptySessions.remove(&sessionId)
            } else {
                None
            }
        };
        if let Some(mut stale) = stale {
            stale.shutdown()?;
        }

        let workingDir = initialAndroidWorkingDir(terminal, &normalizedTerminalType)?;
        let session = createAndroidPtySession(
            self.profile.as_ref(),
            self.termuxLauncher.as_ref(),
            normalizedSessionName.clone(),
            normalizedTerminalType.clone(),
            workingDir,
            24,
            80,
            fullAccess,
        )?;
        let sessionId = nextTerminalId();
        let mut state = self.lockState()?;
        state.sessionNameToId.insert(key, sessionId.clone());
        state.ptySessions.insert(sessionId.clone(), session);
        Ok(TerminalSessionInfo {
            sessionId,
            sessionName: normalizedSessionName,
            platform: PLATFORM.to_string(),
            terminal: terminal.to_string(),
            terminalType: normalizedTerminalType,
            isNewSession: true,
        })
    }
}

struct PeerBridge(String);
impl Drop for PeerBridge {
    /// Releases the session socket independently of the local SAF listener.
    fn drop(&mut self) {
        let _ = crate::document_filesystem::call(serde_json::json!({"operation":"unmountPeer", "path":self.0}));
    }
}

impl TerminalHost for AndroidTerminalHost {
    /// Gives each PRoot-backed process a private socket and revocable peer capability.
    fn mountRemoteDirectory(&self, terminal: &str, directory: Arc<dyn operit_host_api::TerminalDirectory>) -> HostResult<operit_host_api::TerminalDirectoryMount> {
        if !matches!(terminal, PROOT_TERMINAL | ANDROID_SYSTEM_TERMINAL) {
            return Err(HostError::new(format!("Terminal {terminal} does not support remote workspace mounts")));
        }
        let mut mount = operit_host_native_common::TerminalDirectory::mount(directory)?;
        crate::document_filesystem::call(serde_json::json!({"operation":"mountPeer", "path":mount.path}))?;
        mount.lease = Box::new((PeerBridge(mount.path.clone()), mount.lease));
        Ok(mount)
    }

    /// Launches a fresh Android PTY with its complete command supplied as an argument.
    fn openTerminalSession(&self, request: &operit_host_api::TerminalSessionRequest) -> HostResult<TerminalSessionInfo> {
        let name = nonBlank(&request.sessionName, "session_name")?;
        let kind = requireAndroidTerminal(&request.terminal, &request.terminalType)?;
        if self.implementation(&kind)? != request.terminal {
            return Err(HostError::new("Android terminal requires a matching launch profile"));
        }
        let directory = match &request.workingDir {
            Some(directory) => nonBlank(directory, "working_directory")?,
            None => initialAndroidWorkingDir(&request.terminal, &kind)?,
        };
        let session = createAndroidPtyProcess(self.profile.as_ref(), self.termuxLauncher.as_ref(),
            name.clone(), kind.clone(), directory, 24, 80, request.command.as_deref(), false, request.fullAccess, &request.workspaceDirectories)?;
        let terminal = session.terminal.clone();
        let id = nextTerminalId();
        self.lockState()?.ptySessions.insert(id.clone(), session);
        Ok(TerminalSessionInfo { sessionId: id, sessionName: name, platform: PLATFORM.into(),
            terminal, terminalType: kind, isNewSession: true })
    }

    /// Offers ARM64 rootfs archives only on Android devices executing that architecture.
    fn terminalDistributions(&self) -> HostResult<Vec<operit_host_api::TerminalDistribution>> {
        if std::env::consts::ARCH != "aarch64" {
            return Ok(Vec::new());
        }
        Ok(operit_host_native_common::TerminalRootfs::distributions())
    }

    /// Lists private downloaded systems independently of the selected runtime storage.
    fn terminalDistributionStorage(&self) -> HostResult<Option<operit_host_api::TerminalDistributionStorage>> {
        crate::terminal_storage::storage().map(Some)
    }

    /// Removes only an explicitly selected managed private rootfs.
    fn removeTerminalDistribution(&self, instanceId: &str) -> HostResult<()> {
        crate::terminal_storage::remove(instanceId)
    }

    /// Includes aliases and alternate terminal profiles that reference the same private filesystem.
    fn terminalDistributionProfileIds(&self, instanceId: &str, profiles: &[operit_host_api::TerminalProfile]) -> HostResult<Vec<String>> {
        crate::terminal_storage::profileIds(instanceId, profiles)
    }

    /// Clears retained archives under the installer's shared download locks.
    fn clearTerminalDistributionCache(&self) -> HostResult<()> {
        operit_host_native_common::TerminalRootfs::clearCache(&androidTerminalRootfsDirectory()?)
    }

    /// Opens the exact managed instance through Android's private-data document provider.
    fn openTerminalDistributionDirectory(&self, instanceId: &str) -> HostResult<()> {
        let directory = operit_host_native_common::TerminalRootfs::instanceDirectory(&androidTerminalRootfsDirectory()?, instanceId)?;
        crate::document_filesystem::call(serde_json::json!({
            "operation": "openTerminalDirectory", "path": directory.to_string_lossy(),
        }))?;
        Ok(())
    }

    /// Installs distributions below private storage, independently of the selected data runtime.
    fn installTerminalDistribution(
        &self,
        distributionId: &str,
        instanceId: &str,
        name: &str,
        control: operit_host_api::HttpDownloadControl,
        progress: operit_host_api::TerminalInstallProgressCallback,
    ) -> HostResult<operit_host_api::TerminalProfile> {
        if std::env::consts::ARCH != "aarch64" {
            return Err(HostError::new(
                "Downloadable rootfs images require an ARM64 Android host",
            ));
        }
        operit_host_native_common::TerminalRootfs::install(
            &androidTerminalRootfsDirectory()?,
            distributionId,
            instanceId,
            name,
            PROOT_TERMINAL,
            "bash",
            control,
            progress,
        )
    }

    /// Removes only a fresh host-owned instance when durable profile registration fails.
    fn discardTerminalDistribution(&self, instanceId: &str) -> HostResult<()> {
        operit_host_native_common::TerminalRootfs::discard(&androidTerminalRootfsDirectory()?, instanceId)
    }

    /// Registers user-supplied Linux root filesystems without modifying the bundled runtime.
    fn terminalProfileSupport(&self) -> HostResult<Vec<operit_host_api::TerminalProfileSupport>> {
        let mut support: Vec<_> = [PROOT_TERMINAL, CHROOT_TERMINAL, ANDROID_SYSTEM_TERMINAL]
            .into_iter().map(|terminal| operit_host_api::TerminalProfileSupport {
                fields: if terminal == ANDROID_SYSTEM_TERMINAL {
                    Vec::new()
                } else {
                    vec!["rootfs".into(), "mounts".into()]
                },
                terminal: terminal.into(),
                terminalType: if terminal == ANDROID_SYSTEM_TERMINAL { "shell" } else { "bash" }.into(),
                fieldChoices: None,
            })
            .collect();
        if NativeBash::supported() {
            let mut choices = vec!["off".into()];
            if crate::terminal_privilege::call(serde_json::json!({"operation":"mtTerminalAvailable"}))
                .is_ok_and(|result| result["available"] == true)
            {
                choices.push("on".into());
            }
            support.push(operit_host_api::TerminalProfileSupport {
                terminal: ANDROID_SYSTEM_TERMINAL.into(),
                terminalType: "bash".into(),
                fields: vec![MT_EXTENSION.into()],
                fieldChoices: Some(BTreeMap::from([(MT_EXTENSION.into(), choices)])),
            });
        }
        if self.termuxLauncher.is_some() {
            support.push(operit_host_api::TerminalProfileSupport {
                terminal: TERMUX_TERMINAL.into(),
                terminalType: "bash".into(),
                fields: vec!["directoryMode".into()],
                fieldChoices: Some(BTreeMap::from([
                    ("directoryMode".into(), vec!["home".into(), "workspace".into()]),
                ])),
            });
        }
        Ok(support)
    }

    /// Creates a separate PTY registry for one Linux rootfs and mount configuration.
    fn configuredTerminal(
        &self,
        profile: &operit_host_api::TerminalProfile,
    ) -> HostResult<Arc<dyn TerminalHost>> {
        requireAndroidTerminal(&profile.terminal, &profile.terminalType)?;
        if profile.terminal == CHROOT_TERMINAL {
            #[cfg(target_os = "android")]
            crate::terminal_privilege::requireRootArguments()?;
        }
        if profile.terminal == ANDROID_SYSTEM_TERMINAL && profile.terminalType == "bash" {
            nativeBashUsesMt(profile)?;
        } else if profile.terminal == TERMUX_TERMINAL {
            if self.termuxLauncher.is_none() {
                return Err(HostError::new("Termux requires an Android app owner"));
            }
            match profile.options.get("directoryMode").map(String::as_str) {
                Some("home" | "workspace") if profile.options.len() == 1 => {}
                _ => return Err(HostError::new("Termux directory mode must be home or workspace")),
            }
        } else {
            if profile.terminal != ANDROID_SYSTEM_TERMINAL { androidProfileRootfs(profile)?; }
            androidProfileMounts(profile)?;
        }
        Ok(Arc::new(Self {
            state: Arc::default(),
            profile: Some(profile.clone()),
            termuxLauncher: self.termuxLauncher.clone(),
            manualBashAccess: self.manualBashAccess.clone(),
        }))
    }

    /// Installs document capabilities in the terminal filesystem at the caller's VFS address.
    fn mountWorkingDirectory(&self, vfsPath: &str, path: &str) -> HostResult<String> {
        mountAndroidWorkingDirectory(vfsPath, path, &crate::document_filesystem::call)
    }

    /// Secondary folders must be reachable without enabling a startup-only document bridge.
    fn resolveWorkspaceDirectory(
        &self, terminal: &str, terminalType: &str, directory: &str, primary: bool,
        resolve: &dyn Fn(&str) -> HostResult<String>,
    ) -> HostResult<String> {
        let shared = |path: &str| {
            let locator = resolve(path)?;
            if terminal == CHROOT_TERMINAL {
                return mountAndroidWorkingDirectory(path, &locator, &|mut request| {
                    request["operation"] = "mountChrootDirectory".into();
                    crate::document_filesystem::call(request)
                });
            }
            if primary && matches!(terminal, PROOT_TERMINAL | ANDROID_SYSTEM_TERMINAL) {
                return self.mountWorkingDirectory(path, &locator);
            }
            if operit_host_api::FileSystemResource::FileSystemResource::parse(&locator)?.is_none() {
                return Ok(locator);
            }
            let value = crate::document_filesystem::call(serde_json::json!({
                "operation": "resolveTerminalDirectory", "path": locator,
            }))?;
            serde_json::from_value::<String>(value).map_err(|error| HostError::new(error.to_string()))
        };
        self.resolveWorkingDirectory(terminal, terminalType, directory, &shared)
    }

    /// Resolves proot guest paths separately from Android system-shell host paths.
    fn resolveWorkingDirectory(
        &self,
        terminal: &str,
        terminalType: &str,
        workingDir: &str,
        resolveHostDirectory: &dyn Fn(&str) -> HostResult<String>,
    ) -> HostResult<String> {
        let terminalType = requireAndroidTerminal(terminal, terminalType)?;
        if terminal == ANDROID_SYSTEM_TERMINAL {
            return resolveHostDirectory(workingDir);
        }
        if terminal == TERMUX_TERMINAL {
            return match self.profile.as_ref().and_then(|profile| profile.options.get("directoryMode")).map(String::as_str) {
                Some("home") => Ok(terminal_termux::HOME.into()),
                Some("workspace") => {
                    let path = resolveHostDirectory(workingDir)?;
                    if Path::new(&path).starts_with(requiredAndroidRuntimePath("OPERIT_ANDROID_INTERNAL_ROOT")?) {
                        return Err(HostError::new("Termux cannot access app-private directories"));
                    }
                    Ok(path)
                }
                _ => Err(HostError::new("Termux requires a configured directory mode")),
            };
        }
        match terminalType.as_str() {
            "bash" => operit_host_api::TerminalWorkingDirectory::resolveLinuxGuestDirectory(
                workingDir,
                &|path| {
                    let directory = resolveHostDirectory(path)?;
                    let mounts = match &self.profile {
                        Some(profile) => profileMounts(profile)?,
                        None => Vec::new(),
                    };
                    Ok(androidMountedWorkingDirectory(&directory, &mounts))
                },
            ),
            value => Err(HostError::new(format!(
                "Unsupported Android terminal type: {value}"
            ))),
        }
    }

    fn terminalInfo(&self) -> HostResult<TerminalInfo> {
        if let Some(profile) = &self.profile {
            return Ok(TerminalInfo {
                platform: PLATFORM.into(),
                terminal: profile.terminal.clone(),
                terminalType: profile.terminalType.clone(),
                types: vec![TerminalTypeInfo {
                    terminal: profile.terminal.clone(),
                    terminalType: profile.terminalType.clone(),
                    available: true,
                    description: profile.name.clone(),
                    nameKey: profile.nameKey.clone(),
                }],
            });
        }
        Ok(TerminalInfo {
            platform: PLATFORM.to_string(),
            terminal: PROOT_TERMINAL.to_string(),
            terminalType: PRIMARY_TERMINAL_TYPE.to_string(),
            types: vec![
                TerminalTypeInfo {
                    terminal: PROOT_TERMINAL.to_string(),
                    terminalType: PRIMARY_TERMINAL_TYPE.to_string(),
                    available: true,
                    description: "Android proot Linux bash terminal".to_string(),
                    nameKey: Some("terminalBuiltinAndroidLinux".into()),
                },
                TerminalTypeInfo {
                    terminal: ANDROID_SYSTEM_TERMINAL.to_string(),
                    terminalType: "shell".to_string(),
                    available: true,
                    description: "Android system shell terminal".to_string(),
                    nameKey: Some("terminalBuiltinAndroidSystem".into()),
                },
            ],
        })
    }

    fn startPtySession(
        &self,
        sessionName: &str,
        terminal: &str,
        terminalType: &str,
        workingDir: &str,
        rows: u16,
        cols: u16,
    ) -> HostResult<String> {
        AndroidTerminalHost::startPtySession(
            self,
            sessionName,
            terminal,
            terminalType,
            workingDir,
            rows,
            cols,
        )
    }

    fn readPtySession(&self, sessionId: &str) -> HostResult<Vec<u8>> {
        AndroidTerminalHost::readPtySession(self, sessionId)
    }

    /// Waits on the Android descriptor producer without a timer or a blocking worker.
    fn nextPtySessionOutput<'a>(&'a self, sessionId: &'a str) -> operit_host_api::TerminalPtyOutputFuture<'a> {
        Box::pin(async move {
            let output = {
                let state = self.lockState()?;
                state.ptySessions.get(sessionId)
                    .ok_or_else(|| HostError::new(format!("PTY session does not exist: {sessionId}")))?.output.clone()
            };
            output.next().await
        })
    }

    fn writePtySession(&self, sessionId: &str, data: &[u8]) -> HostResult<usize> {
        AndroidTerminalHost::writePtySession(self, sessionId, data)
    }

    fn resizePtySession(&self, sessionId: &str, rows: u16, cols: u16) -> HostResult<()> {
        AndroidTerminalHost::resizePtySession(self, sessionId, rows, cols)
    }

    fn pollPtyExitCode(&self, sessionId: &str) -> HostResult<Option<i32>> {
        AndroidTerminalHost::pollPtyExitCode(self, sessionId)
    }

    fn closePtySession(&self, sessionId: &str) -> HostResult<()> {
        AndroidTerminalHost::closePtySession(self, sessionId)
    }

    fn listSessions(&self) -> HostResult<Vec<TerminalSessionListEntry>> {
        let mut state = self.lockState()?;
        let mut entries = Vec::new();
        for (sessionId, session) in state.ptySessions.iter_mut() {
            if session.exitCode.is_none() {
                if let Some(exitCode) = pollPidExitCode(&mut session.process)? {
                    session.exitCode = Some(exitCode);
                }
            }
            if session.exitCode.is_some() { session.commandRunning = false; }
            if session.exitCode.is_some() && !session.processOwned {
                continue;
            }
            entries.push(TerminalSessionListEntry {
                sessionId: sessionId.clone(),
                sessionName: session.sessionName.clone(),
                platform: PLATFORM.to_string(),
                terminal: session.terminal.clone(),
                terminalType: session.terminalType.clone(),
                sessionKind: "pty".to_string(),
                workingDir: session.workingDir.clone(),
                commandRunning: session.commandRunning,
            });
        }
        Ok(entries)
    }

    /// Creates or reuses a named session in the configured default terminal.
    fn createOrGetSession(&self, sessionName: &str) -> HostResult<TerminalSessionInfo> {
        self.createOrGetTypedSession(sessionName, PRIMARY_TERMINAL_TYPE)
    }

    /// Creates or reuses a named session of exactly the requested interpreter type.
    fn createOrGetTypedSession(
        &self,
        sessionName: &str,
        terminalType: &str,
    ) -> HostResult<TerminalSessionInfo> {
        self.createOrGetTypedSessionWithAccess(sessionName, terminalType, false)
    }

    fn createOrGetTerminalSessionWithAccess(
        &self,
        sessionName: &str,
        terminal: &str,
        terminalType: &str,
        fullAccess: bool,
    ) -> HostResult<TerminalSessionInfo> {
        let normalizedType = requireAndroidTerminal(terminal, terminalType)?;
        if self.implementation(&normalizedType)? != terminal {
            return Err(HostError::new("Android terminal requires a matching launch profile"));
        }
        self.createOrGetTypedSessionWithAccess(sessionName, &normalizedType, fullAccess)
    }

    fn executeInSession(
        &self,
        sessionId: &str,
        command: &str,
        timeoutMs: u64,
    ) -> HostResult<TerminalCommandOutput> {
        self.executeInSessionStreaming(sessionId, command, timeoutMs, &mut |_| Ok(()))
    }

    /// Runs explicit synchronous callers through the same event-driven command state.
    fn executeInSessionStreaming(
        &self, sessionId: &str, command: &str, timeoutMs: u64,
        onOutput: &mut dyn FnMut(&[u8]) -> HostResult<()>,
    ) -> HostResult<TerminalCommandOutput> {
        operit_host_native_common::runTerminalCommandSynchronously(
            Box::new(self.beginCommand(sessionId, command, timeoutMs)?), onOutput,
        )
    }

    /// Returns command state whose output waits never occupy a host worker.
    fn beginInSessionStreaming(self: Arc<Self>, sessionId: String, command: String, timeoutMs: u64)
        -> HostResult<Box<dyn operit_host_api::TerminalCommand::TerminalCommandExecution>> {
        Ok(Box::new(self.beginCommand(&sessionId, &command, timeoutMs)?))
    }



    fn executeHiddenCommand(
        &self,
        command: &str,
        executorKey: &str,
        timeoutMs: u64,
    ) -> HostResult<HiddenTerminalCommandOutput> {
        self.executeHiddenCommandWithAccess(command, executorKey, timeoutMs, false)
    }

    fn executeHiddenCommandWithAccess(
        &self,
        command: &str,
        executorKey: &str,
        timeoutMs: u64,
        fullAccess: bool,
    ) -> HostResult<HiddenTerminalCommandOutput> {
        let normalizedCommand = nonBlank(command, "command")?;
        let normalizedTerminalType = PRIMARY_TERMINAL_TYPE.to_string();
        let normalizedExecutorKey = match executorKey.trim() {
            "" => "default".to_string(),
            value => value.to_string(),
        };
        let oneShotKey = format!("{normalizedExecutorKey}:once:{}", nextTerminalId());
        let key = sessionKey(&normalizedTerminalType, &oneShotKey);
        let sessionId = hiddenAndroidPtySessionId(
            self,
            &key,
            &oneShotKey,
            &normalizedTerminalType,
            fullAccess,
        )?;
        let output = self.executeInSession(&sessionId, &normalizedCommand, timeoutMs);
        let cleanup = self.closePtySession(&sessionId);
        let output = match (output, cleanup) {
            (Ok(output), Ok(())) => output,
            (Err(error), Ok(())) => return Err(error),
            (Ok(_), Err(cleanup)) => {
                return Err(HostError::new(format!(
                    "Terminal command completed but its shell could not be closed: {}",
                    cleanup.message
                )))
            }
            (Err(error), Err(cleanup)) => {
                return Err(HostError::new(format!(
                    "{}; terminal shell cleanup failed: {}",
                    error.message, cleanup.message
                )))
            }
        };
        Ok(HiddenTerminalCommandOutput {
            command: normalizedCommand,
            output: output.output,
            exitCode: output.exitCode,
            executorKey: normalizedExecutorKey,
            platform: PLATFORM.to_string(),
            terminal: output.terminal,
            terminalType: normalizedTerminalType,
            timedOut: output.timedOut,
        })
    }

    fn inputInSession(
        &self,
        sessionId: &str,
        input: Option<&str>,
        control: Option<&str>,
    ) -> HostResult<TerminalInputOutput> {
        let normalizedSessionId = nonBlank(sessionId, "session_id")?;
        let data = operit_host_api::TerminalControl::terminalInput(input, control)?;
        self.writePtySession(&normalizedSessionId, data.as_bytes())?;
        let acceptedChars = data.chars().count();
        Ok(TerminalInputOutput {
            sessionId: normalizedSessionId,
            acceptedChars,
        })
    }

    fn closeSession(&self, sessionId: &str) -> HostResult<TerminalCloseOutput> {
        let normalizedSessionId = nonBlank(sessionId, "session_id")?;
        self.closePtySession(&normalizedSessionId)?;
        Ok(TerminalCloseOutput {
            sessionId: normalizedSessionId.clone(),
            success: true,
            message: format!("Terminal session closed: {normalizedSessionId}"),
        })
    }

    fn closeSessionIfIdle(&self, sessionId: &str, sessionName: &str) -> HostResult<TerminalCloseOutput> {
        let id = nonBlank(sessionId, "session_id")?;
        let name = nonBlank(sessionName, "session_name")?;
        let mut state = self.lockState()?;
        let session = state.ptySessions.get(&id)
            .ok_or_else(|| HostError::new(format!("Terminal session does not exist: {id}")))?;
        if !operit_host_api::terminalSessionNameMatches(&session.sessionName, &name) {
            return Err(HostError::new("Terminal session name does not match"));
        }
        if session.commandRunning {
            return Err(HostError::new("Terminal session has a command in progress"));
        }
        let mut removed = state.ptySessions.remove(&id).expect("session was checked under the same lock");
        state.sessionNameToId.retain(|_, value| value != &id);
        state.hiddenExecutorKeyToSessionId.retain(|_, value| value != &id);
        drop(state);
        removed.shutdown()?;
        Ok(TerminalCloseOutput { sessionId: id.clone(), success: true, message: format!("Idle terminal session closed: {id}") })
    }

    fn getSessionScreen(&self, sessionId: &str) -> HostResult<TerminalScreenOutput> {
        let normalizedSessionId = nonBlank(sessionId, "session_id")?;
        let mut state = self.lockState()?;
        let session = state
            .ptySessions
            .get_mut(&normalizedSessionId)
            .ok_or_else(|| {
                HostError::new(format!("Terminal session does not exist: {sessionId}"))
            })?;
        if session.processOwned && session.exitCode.is_none() {
            session.exitCode = pollPidExitCode(&mut session.process)?;
            if session.exitCode.is_some() { session.commandRunning = false; }
        }
        let terminalType = session.terminalType.clone();
        let commandRunning = session.commandRunning;
        let screenOutput = session.screenOutput.clone();
        let terminal = session.terminal.clone();
        drop(state);
        let content = androidPtyScreenContent(&screenOutput)?;
        let rows = content.lines().count();
        let cols = content
            .lines()
            .map(|line| line.chars().count())
            .max()
            .unwrap_or(0);
        Ok(TerminalScreenOutput {
            sessionId: normalizedSessionId,
            platform: PLATFORM.to_string(),
            terminal,
            terminalType,
            rows,
            cols,
            content,
            commandRunning,
        })
    }
}


/// Owns command parsing independently of the executor thread awaiting terminal events.
struct CooperativeCommand {
    host: AndroidTerminalHost,
    sessionId: String,
    command: String,
    terminal: String,
    terminalType: String,
    commandEcho: String,
    commandOutput: AndroidPtyCommandOutput,
    timeoutMs: u64,
    collected: Vec<u8>,
    workingDir: Option<String>,
    writer: Arc<Mutex<RawFd>>,
}

impl AndroidTerminalHost {
    /// Submits one command and reserves its session before asynchronous observation begins.
    fn beginCommand(
        &self,
        sessionId: &str,
        command: &str,
        timeoutMs: u64,
    ) -> HostResult<CooperativeCommand> {
        let normalizedSessionId = nonBlank(sessionId, "session_id")?;
        let normalizedCommand = nonBlank(command, "command")?;
        let commandLine = crate::terminal_command::posixCommandLine(&normalizedCommand);
        let (terminal, terminalType, commandOutput, writer) = {
            let mut state = self.lockState()?;
            let session = state
                .ptySessions
                .get_mut(&normalizedSessionId)
                .ok_or_else(|| {
                    HostError::new(format!("Terminal session does not exist: {sessionId}"))
                })?;
            if session.commandRunning {
                return Err(HostError::new(
                    "Terminal session already has a command in progress",
                ));
            }
            clearAndroidPtyCommandOutput(&session.commandOutput)?;
            let commandInput = format!("{commandLine}\r");
            writeAndroidPtyBytes(&session.writer, commandInput.as_bytes())?;
            session.commandRunning = true;
            (
                session.terminal.clone(),
                session.terminalType.clone(),
                session.commandOutput.clone(),
                session.writer.clone(),
            )
        };
        Ok(CooperativeCommand {
            host: self.clone(),
            commandEcho: commandLine,
            sessionId: normalizedSessionId,
            command: normalizedCommand,
            terminal,
            terminalType,
            commandOutput,
            timeoutMs,
            collected: Vec::new(),
            workingDir: None,
            writer,
        })
    }
}

impl operit_host_api::TerminalCommand::TerminalCommandExecution for CooperativeCommand {
    /// Registers a wakeup and parses available protocol records without waiting.
    fn pollOutput(
        &mut self,
        context: &mut std::task::Context<'_>,
        expired: bool,
        onOutput: &mut dyn FnMut(&[u8]) -> HostResult<()>,
    ) -> std::task::Poll<HostResult<TerminalCommandOutput>> {
        let previousLength = self.collected.len();
        let readerError = self.commandOutput.pollDrain(context, &mut self.collected)?;
        if self.collected.len() > previousLength {
            onOutput(&self.collected[previousLength..])?;
        }
        if self.timeoutMs == 0 && self.collected.len() > PTY_OUTPUT_LIMIT {
            self.collected
                .drain(..self.collected.len() - PTY_OUTPUT_LIMIT);
        }
        let (output, exitCode, timedOut) =
            if let Some(marker) = findLastAndroidPtyPromptMarker(&self.collected)? {
                let output = androidPtyCompletedCommandOutputText(
                    &self.collected,
                    &self.commandEcho,
                    marker.start,
                );
                self.workingDir = Some(marker.workingDir);
                (output, marker.exitCode, false)
            } else {
                if let Some(error) = readerError {
                    return std::task::Poll::Ready(Err(error));
                }
                if !expired {
                    return std::task::Poll::Pending;
                }
                (
                    androidPtyTimedOutCommandOutputText(&self.collected, &self.commandEcho),
                    -1,
                    true,
                )
            };
        std::task::Poll::Ready(Ok(TerminalCommandOutput {
            command: self.command.clone(),
            output,
            exitCode,
            sessionId: self.sessionId.clone(),
            platform: PLATFORM.to_string(),
            terminal: self.terminal.clone(),
            terminalType: self.terminalType.clone(),
            timedOut,
        }))
    }

    /// Keeps execution lifetime independent from the foreground observation deadline.
    fn timeoutMs(&self) -> u64 {
        self.timeoutMs
    }

    /// Sends Ctrl+C on the finite OS boundary without retaining the session registry lock.
    fn beginInterrupt(&mut self) -> HostResult<()> {
        self.commandOutput.clear()?;
        self.collected.clear();
        writeAndroidPtyBytes(&self.writer, b"\x03")?;
        Ok(())
    }

    /// Awaits the shell readiness marker through output notifications, including silent close.
    fn pollInterrupt(
        &mut self,
        context: &mut std::task::Context<'_>,
        expired: bool,
    ) -> std::task::Poll<HostResult<()>> {
        let readerError = self.commandOutput.pollDrain(context, &mut self.collected)?;
        if let Some(marker) = findLastAndroidPtyPromptMarker(&self.collected)? {
            self.workingDir = Some(marker.workingDir);
            return std::task::Poll::Ready(Ok(()));
        }
        if let Some(error) = readerError {
            return std::task::Poll::Ready(Err(error));
        }
        if expired {
            return std::task::Poll::Ready(Err(HostError::new(
                "Timed out waiting for the interrupted terminal to become ready",
            )));
        }
        std::task::Poll::Pending
    }

    /// Releases the busy flag only after completion, or closes an unresponsive session.
    fn finish(
        self: Box<Self>,
        result: HostResult<TerminalCommandOutput>,
        settled: HostResult<()>,
    ) -> HostResult<TerminalCommandOutput> {
        let mut state = self.host.lockState()?;
        if result.is_err() || settled.is_err() {
            removeAndroidSessionMappings(&mut state, &self.sessionId);
            let removed = state.ptySessions.remove(&self.sessionId);
            drop(state);
            drop(removed);
        } else if let Some(session) = state.ptySessions.get_mut(&self.sessionId) {
            session.commandRunning = false;
            if let Some(workingDir) = &self.workingDir {
                session.workingDir = workingDir.clone();
            }
        }
        result
    }
}


fn hiddenAndroidPtySessionId(
    host: &AndroidTerminalHost,
    executorKey: &str,
    executorLabel: &str,
    terminalType: &str,
    fullAccess: bool,
) -> HostResult<String> {
    {
        let mut state = host.lockState()?;
        if let Some(sessionId) = state.hiddenExecutorKeyToSessionId.get(executorKey).cloned() {
            if state.ptySessions.contains_key(&sessionId) {
                return Ok(sessionId);
            }
            state.hiddenExecutorKeyToSessionId.remove(executorKey);
            removeAndroidSessionMappings(&mut state, &sessionId);
        }
    }

    let session = createAndroidPtySession(
        host.profile.as_ref(),
        host.termuxLauncher.as_ref(),
        format!("hidden:{executorLabel}"),
        terminalType.to_string(),
        initialAndroidWorkingDir(host.implementation(terminalType)?, terminalType)?,
        24,
        80,
        fullAccess,
    )?;
    let sessionId = nextTerminalId();
    let mut state = host.lockState()?;
    state
        .hiddenExecutorKeyToSessionId
        .insert(executorKey.to_string(), sessionId.clone());
    state.ptySessions.insert(sessionId.clone(), session);
    Ok(sessionId)
}

fn createAndroidPtySession(
    profile: Option<&operit_host_api::TerminalProfile>,
    termuxLauncher: Option<&TermuxLauncher>,
    sessionName: String,
    terminalType: String,
    workingDir: String,
    rows: u16,
    cols: u16,
    fullAccess: bool,
) -> HostResult<AndroidPtySession> {
    createAndroidPtyProcess(profile, termuxLauncher, sessionName, terminalType, workingDir, rows, cols, None, true, fullAccess, &[])
}

/// Starts a PTY process without routing commands through an interactive line editor.
fn createAndroidPtyProcess(
    profile: Option<&operit_host_api::TerminalProfile>, termuxLauncher: Option<&TermuxLauncher>,
    sessionName: String, terminalType: String, workingDir: String, rows: u16, cols: u16,
    script: Option<&str>, managedPrompt: bool, fullAccess: bool, workspaceDirectories: &[String],
) -> HostResult<AndroidPtySession> {
    let terminal = match profile {
        Some(profile) => profile.terminal.as_str(),
        None => androidTerminalName(&terminalType)?,
    };
    let (process, readerFd, masterFd, workingDir, startupInput) = if terminal == TERMUX_TERMINAL {
        let launcher = termuxLauncher.ok_or_else(|| HostError::new("Termux launcher is unavailable"))?;
        let (control, reader, writer) = terminal_termux::start(
            launcher, if managedPrompt { androidPtyPromptCommand() } else { String::new() }.as_str(), &workingDir, rows, cols, script,
        )?;
        (AndroidPtyProcess::Termux(control), reader, writer, workingDir, None)
    } else {
        let command = if managedPrompt {
            match profile {
                Some(profile) => buildAndroidProfileCommand(profile, &workingDir, fullAccess, workspaceDirectories)?,
                None => buildAndroidPtyCommand(&terminalType, &workingDir)?,
            }
        } else {
            buildAndroidProcessCommand(profile, &terminalType, &workingDir, script, fullAccess, workspaceDirectories)?
        };
        let (process, reader, writer) = startAndroidPtyProcess(&command, rows, cols)?;
        (process, reader, writer, command.workingDir.unwrap_or(workingDir), command.startupInput)
    };
    let writer = Arc::new(Mutex::new(masterFd));
    let output = Arc::new(TerminalPtyOutputBuffer::new(PTY_OUTPUT_LIMIT));
    let commandOutput: AndroidPtyCommandOutput =
        Arc::new(operit_host_api::TerminalCommand::TerminalCommandBuffer::new(PTY_OUTPUT_LIMIT));
    let screenOutput = Arc::new(Mutex::new(VecDeque::new()));
    let cursorState: AndroidPtyCursorState =
        Arc::new(Mutex::new(AndroidPtyCursor { row: 1, col: 1 }));
    let mut session = AndroidPtySession {
        sessionName,
        terminal: terminal.into(),
        terminalType,
        workingDir,
        process,
        masterFd,
        writer: writer.clone(),
        reader: None,
        output: output.clone(),
        commandOutput: commandOutput.clone(),
        screenOutput: screenOutput.clone(),
        commandRunning: !managedPrompt,
        processOwned: !managedPrompt,
        fullAccess,
        exitCode: None,
    };
    session.reader = Some(scheduleAndroidPtyReader(
        readerFd,
        writer.clone(),
        output.clone(),
        commandOutput.clone(),
        screenOutput.clone(),
        cursorState, managedPrompt,
    )?);
    if managedPrompt {
    if let Some(input) = startupInput {
        writeAndroidPtyBytes(&writer, input.as_bytes())?;
    }
    if let Err(error) =
        operit_host_native_common::waitForTerminalPrompt(
        &commandOutput,
        10000,
        |bytes| findLastAndroidPtyPromptMarker(bytes).map(|marker| marker.is_some()),
        androidPtyStartupError,
    )
    {
        androidLogError(&format!(
            "createAndroidPtySession initial prompt failed masterFd={masterFd} name={}: {error}", session.sessionName
        ));
        return Err(error);
    }
    clearAndroidPtyCommandOutput(&commandOutput)?;
    }
    androidLogInfo(&format!(
        "createAndroidPtySession ready masterFd={masterFd} name={}",
        session.sessionName
    ));
    Ok(session)
}

/// Registers terminal read readiness without holding a service worker or polling a timer.
fn scheduleAndroidPtyReader(
    readerFd: RawFd, writer: Arc<Mutex<RawFd>>, output: Arc<TerminalPtyOutputBuffer>,
    commandOutput: AndroidPtyCommandOutput, screenOutput: Arc<Mutex<VecDeque<u8>>>,
    cursorState: AndroidPtyCursorState, managedPrompt: bool,
) -> HostResult<Box<dyn FnOnce() + Send>> {
    #[cfg(target_os = "android")]
    {
        use std::os::fd::{FromRawFd, OwnedFd};
        let descriptor = unsafe { OwnedFd::from_raw_fd(readerFd) };
        {
            // Shizuku transports use separate read/write pipes, so configure the writer explicitly.
            let fd = writer.lock().map_err(|_| HostError::new("Android PTY writer state poisoned"))?;
            let flags = unsafe { libc::fcntl(*fd, libc::F_GETFL) };
            if flags < 0 || unsafe { libc::fcntl(*fd, libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0 {
                return Err(std::io::Error::last_os_error().into());
            }
        }
        let closed = commandOutput.clone();
        let outputClosed = output.clone();
        let failedScreenOutput = screenOutput.clone();
        let reader = operit_host_native_common::scheduleNativeFdReader("android-pty-reader", descriptor,
            move |data| {
                processAndroidPtyTerminalQueries(&writer, &cursorState, data)?;
                let commandChunk = stripPtyDeviceStatusReports(data);
                let visibleChunk = stripPtyPromptMarkers(&commandChunk);
                output.append(&visibleChunk);
                appendAndroidPtyOutput(&screenOutput, &visibleChunk, PTY_OUTPUT_LIMIT);
                if managedPrompt { appendAndroidPtyCommandOutput(&commandOutput, &commandChunk); }
                Ok(())
            },
            move |error| {
                outputClosed.close();
                let output = failedScreenOutput.lock().unwrap_or_else(|error| error.into_inner());
                closed.fail(androidPtyReaderError(HostError::new(error.message), &output));
            },
        )?;
        Ok(Box::new(move || {
            if let Err(error) = reader.close() { androidLogError(&error.message); }
        }))
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (readerFd, writer, output, commandOutput, screenOutput, cursorState, managedPrompt);
        Err(HostError::new("Android PTY is only available on Android target"))
    }
}

/// Uses the session-owned event buffer for command output.
fn appendAndroidPtyCommandOutput(output: &AndroidPtyCommandOutput, data: &[u8]) { output.append(data); }

/// Answers terminal cursor queries on the finite OS boundary without blocking output observation.
fn processAndroidPtyTerminalQueries(
    writer: &Arc<Mutex<RawFd>>,
    cursorState: &AndroidPtyCursorState,
    data: &[u8],
) -> HostResult<()> {
    scanPtyOutput(data, || {
        let response = {
            let cursor = cursorState.lock().map_err(|_| HostError::new("PTY cursor state poisoned"))?;
            format!("\x1b[{};{}R", cursor.row, cursor.col)
        };
        let writer = writer.clone();
        operit_host_native_common::scheduleNativeBlockingTask("terminal-cursor-response", move || {
            writeAndroidPtyBytes(&writer, response.as_bytes()).map(|_| ())
        })?;
        Ok(())
    }, |value| updateAndroidPtyCursor(cursorState, value))
}

/// Uses the session-owned event buffer for command output.
fn clearAndroidPtyCommandOutput(output: &AndroidPtyCommandOutput) -> HostResult<()> { output.clear() }

/// Preserves the PTY's final diagnostic text when the child exits before its shell starts.
fn androidPtyReaderError(error: HostError, output: &VecDeque<u8>) -> HostError {
    let start = output.len().saturating_sub(8192);
    let recentOutput = renderTerminalText(&String::from_utf8_lossy(
        &output.iter().skip(start).copied().collect::<Vec<_>>(),
    ));
    let detail = recentOutput.trim();
    let message = if detail.is_empty() {
        format!("Android PTY reached EOF or stopped: {}", error.message)
    } else {
        format!("Android PTY reached EOF or stopped: {}\nTerminal output:\n{detail}", error.message)
    };
    HostError::new(message)
}


/// Preserves startup diagnostics in the error returned to terminal callers and tools.
fn androidPtyStartupError(data: &[u8]) -> HostError {
    let visibleBytes = stripPtyPromptMarkers(data);
    let visibleOutput = renderTerminalText(&String::from_utf8_lossy(&visibleBytes));
    HostError::new(format!(
        "Timed out waiting for Android terminal prompt\nStartup output:\n{}",
        visibleOutput.trim(),
    ))
}


#[derive(Clone, Debug)]
struct AndroidPtyPromptMarker {
    start: usize,
    workingDir: String,
    exitCode: i32,
}

fn findLastAndroidPtyPromptMarker(data: &[u8]) -> HostResult<Option<AndroidPtyPromptMarker>> {
    let Some(start) = rfindBytes(data, PTY_PROMPT_MARKER_PREFIX) else {
        return Ok(None);
    };
    let payloadStart = start + PTY_PROMPT_MARKER_PREFIX.len();
    let Some(relativeEnd) = data[payloadStart..]
        .iter()
        .position(|value| *value == PTY_PROMPT_MARKER_END)
    else {
        return Ok(None);
    };
    let payloadEnd = payloadStart + relativeEnd;
    let payload = std::str::from_utf8(&data[payloadStart..payloadEnd]).map_err(|error| {
        HostError::new(format!("Invalid Android PTY prompt marker UTF-8: {error}"))
    })?;
    let (workingDirText, exitCodeText) = payload
        .split_once(':')
        .ok_or_else(|| HostError::new(format!("Invalid Android PTY prompt marker '{payload}'")))?;
    let workingDirBytes = BASE64_STANDARD
        .decode(workingDirText.as_bytes())
        .map_err(|error| {
            HostError::new(format!("Invalid Android PTY prompt cwd marker: {error}"))
        })?;
    let workingDir = String::from_utf8(workingDirBytes).map_err(|error| {
        HostError::new(format!("Invalid Android PTY prompt cwd UTF-8: {error}"))
    })?;
    let exitCode = parseAndroidExitCode(exitCodeText)?;
    Ok(Some(AndroidPtyPromptMarker {
        start,
        workingDir,
        exitCode,
    }))
}

fn androidPtyCompletedCommandOutputText(raw: &[u8], command: &str, promptStart: usize) -> String {
    let visibleBytes = stripPtyPromptMarkers(&raw[..promptStart]);
    let text = String::from_utf8_lossy(&visibleBytes);
    let clean = renderTerminalText(&text);
    dropCommandEcho(clean, command)
}

fn androidPtyTimedOutCommandOutputText(raw: &[u8], command: &str) -> String {
    let visibleBytes = stripPtyPromptMarkers(raw);
    let text = String::from_utf8_lossy(&visibleBytes);
    let clean = renderTerminalText(&text);
    dropCommandEcho(clean, command)
}

/// Renders a copied screen without retaining the terminal output lock.
fn androidPtyScreenContent(output: &Arc<Mutex<VecDeque<u8>>>) -> HostResult<String> {
    let buffer = output.lock()
        .map_err(|_| HostError::new("android pty screen output mutex poisoned"))?;
    let bytes = buffer.iter().copied().collect::<Vec<_>>();
    drop(buffer);
    let visibleBytes = stripPtyPromptMarkers(&bytes);
    let text = String::from_utf8_lossy(&visibleBytes);
    Ok(renderTerminalText(&text))
}

fn parseAndroidExitCode(exitCodeText: &str) -> HostResult<i32> {
    exitCodeText.trim().parse::<i32>().map_err(|error| {
        HostError::new(format!(
            "Invalid terminal exit code marker '{exitCodeText}': {error}"
        ))
    })
}

fn writeAndroidPtyBytes(writer: &Arc<Mutex<RawFd>>, data: &[u8]) -> HostResult<usize> {
    let fd = writer
        .lock()
        .map_err(|_| HostError::new("android pty writer mutex poisoned"))?;
    writePtyFd(*fd, data)
}



/// Normalizes Android terminal type names accepted by the host.
fn normalizeAndroidTerminalType(terminalType: &str) -> HostResult<String> {
    match terminalType.trim() {
        "bash" => Ok("bash".to_string()),
        "shell" => Ok("shell".to_string()),
        value => Err(HostError::new(format!(
            "Unsupported terminal type for android host: {value}"
        ))),
    }
}

/// Validates one Android terminal implementation and shell-type pair.
fn requireAndroidTerminal(terminal: &str, terminalType: &str) -> HostResult<String> {
    let normalizedTerminalType = normalizeAndroidTerminalType(terminalType)?;
    match (terminal.trim(), normalizedTerminalType.as_str()) {
        (PROOT_TERMINAL | CHROOT_TERMINAL | TERMUX_TERMINAL, "bash") | (ANDROID_SYSTEM_TERMINAL, "shell" | "bash") => Ok(normalizedTerminalType),
        (implementation, terminalType) => Err(HostError::new(format!(
            "Unsupported Android terminal implementation and type: {implementation}/{terminalType}"
        ))),
    }
}

/// Returns the Android terminal implementation registered for one shell semantic type.
fn androidTerminalName(terminalType: &str) -> HostResult<&'static str> {
    match terminalType {
        "bash" => Ok(PROOT_TERMINAL),
        "shell" => Ok(ANDROID_SYSTEM_TERMINAL),
        value => Err(HostError::new(format!(
            "Unsupported Android terminal type: {value}"
        ))),
    }
}

/// Returns the initial working directory for an Android terminal type.
fn initialAndroidWorkingDir(terminal: &str, terminalType: &str) -> HostResult<String> {
    if terminal == ANDROID_SYSTEM_TERMINAL && terminalType == "bash" {
        return Ok(nativeBashHome()?.to_string_lossy().into_owned());
    }
    if terminal == TERMUX_TERMINAL {
        return Ok(terminal_termux::HOME.into());
    }
    if terminal == CHROOT_TERMINAL {
        return androidChrootHome().map(|path| path.to_string_lossy().into_owned());
    }
    match terminalType {
        "bash" => Ok("/root".to_string()),
        "shell" => match crate::terminal_privilege::privileges()?.select()? {
            crate::terminal_privilege::ShellTransport::Shizuku => Ok("/sdcard".into()),
            _ => requiredAndroidRuntimePath("OPERIT_ANDROID_INTERNAL_ROOT")
                .map(|path| path.to_string_lossy().to_string()),
        },
        value => Err(HostError::new(format!(
            "Unsupported terminal type for android host: {value}"
        ))),
    }
}

#[cfg(target_os = "android")]
fn androidLogInfo(message: &str) {
    androidLogWrite(4, message);
}

#[cfg(not(target_os = "android"))]
fn androidLogInfo(_message: &str) {}

#[cfg(target_os = "android")]
fn androidLogError(message: &str) {
    androidLogWrite(6, message);
}

#[cfg(not(target_os = "android"))]
fn androidLogError(_message: &str) {}

#[cfg(target_os = "android")]
fn androidLogWrite(priority: libc::c_int, message: &str) {
    if let (Ok(tag), Ok(text)) = (CString::new("OperitTerminal"), CString::new(message)) {
        unsafe {
            let _ = __android_log_write(priority, tag.as_ptr(), text.as_ptr());
        }
    }
}

fn removeAndroidSessionMappings(state: &mut AndroidTerminalState, sessionId: &str) {
    state.sessionNameToId.retain(|_, value| value != sessionId);
    state
        .hiddenExecutorKeyToSessionId
        .retain(|_, value| value != sessionId);
}

fn nextTerminalId() -> String {
    Uuid::new_v4().to_string()
}

struct AndroidPtyCommand {
    executable: CString,
    argv: Vec<CString>,
    envp: Vec<CString>,
    cwd: CString,
    shizuku: bool,
    workspace: Option<String>,
    rootArguments: Vec<String>,
    dropRootToShell: bool,
    workingDir: Option<String>,
    startupInput: Option<String>,
}

/// Defers chroot filesystem checks to Root because another app may own the rootfs.
fn androidProfileRootfs(profile: &operit_host_api::TerminalProfile) -> HostResult<std::path::PathBuf> {
    let rootfs = match (profile.terminal.as_str(), profile.options.get("rootfs")) {
        (CHROOT_TERMINAL, Some(path)) if Path::new(path).is_absolute() && Path::new(path).parent().is_some() => {
            return Ok(path.into());
        }
        (PROOT_TERMINAL, Some(path)) if Path::new(path).is_absolute() => Path::new(path).canonicalize()?,
        (PROOT_TERMINAL, None) => requiredAndroidRuntimePath("OPERIT_ANDROID_ROOTFS_DIR")?.canonicalize()?,
        _ => return Err(HostError::new("Android chroot requires an absolute rootfs directory")),
    };
    if rootfs.parent().is_none() || !rootfs.join("bin/bash").is_file() {
        return Err(HostError::new("Android Linux rootfs must contain /bin/bash"));
    }
    Ok(rootfs)
}

/// Reports whether the configured chroot can be launched through the approved Root transport.
pub(crate) fn androidChrootProfileAvailable(profile: &operit_host_api::TerminalProfile) -> bool {
    profile.terminal == CHROOT_TERMINAL
        && profile.terminalType == "bash"
        && androidProfileRootfs(profile).is_ok()
        && androidProfileMounts(profile).is_ok()
        && crate::terminal_privilege::requireRootArguments().is_ok()
}

/// Validates an absolute managed executable against the selected chroot rootfs.
pub(crate) fn validateAndroidChrootExecutable(
    profile: &operit_host_api::TerminalProfile,
    executable: &str,
) -> HostResult<()> {
    if !executable.starts_with('/') {
        return Ok(());
    }
    let rootfs = androidProfileRootfs(profile)?;
    if !rootfs.is_dir() {
        return Ok(());
    }
    if rootfs.join(executable.trim_start_matches('/')).is_file() {
        Ok(())
    } else {
        Err(HostError::new(format!(
            "Android managed runtime executable does not exist in chroot: {executable}"
        )))
    }
}

/// Supplies the host-owned workspaces to both Android Linux launchers.
fn androidWorkspaceRoots() -> HostResult<Vec<std::path::PathBuf>> {
    ["OPERIT_ANDROID_INTERNAL_ROOT", "OPERIT_ANDROID_RUNTIME_ROOT", "OPERIT_ANDROID_WORKSPACE_ROOT"]
        .into_iter().map(requiredAndroidRuntimePath).collect()
}

/// Maps host workspaces through the most specific configured directory binding.
fn androidMountedWorkingDirectory(directory: &str, mounts: &[TerminalMount]) -> String {
    let directoryPath = Path::new(directory);
    let selected = mounts
        .iter()
        .filter_map(|mount| {
            directoryPath.strip_prefix(&mount.source).ok()
                .map(|relative| (mount, relative))
        })
        .max_by_key(|(mount, _)| Path::new(&mount.source).components().count());
    match selected {
        Some((mount, relative)) if relative.as_os_str().is_empty() => mount.target.clone(),
        Some((mount, relative)) => format!(
            "{}/{}", mount.target, relative.to_string_lossy().replace('\\', "/"),
        ),
        None => directory.to_string(),
    }
}

/// Validates directory-only Android binds and reserves runtime paths from custom mounts.
fn androidProfileMounts(profile: &operit_host_api::TerminalProfile) -> HostResult<Vec<TerminalMount>> {
    let mounts = profileMounts(profile)?;
    if mounts.is_empty() {
        return Ok(mounts);
    }
    let mut reserved = androidWorkspaceRoots()?;
    reserved.extend(["/dev", "/proc", "/sys", "/storage", "/sdcard", "/data/local/tmp"].map(std::path::PathBuf::from));
    if profile.terminal == CHROOT_TERMINAL {
        reserved.push(androidChrootHome()?);
        reserved.extend(["/system", "/apex", "/linkerconfig", "/data/adb", "/run/operit", "/android-host"].map(std::path::PathBuf::from));
    }
    for mount in &mounts {
        let source = Path::new(&mount.source);
        let target = Path::new(&mount.target);
        if !source.is_absolute() || (profile.terminal == PROOT_TERMINAL
            && (mount.source.contains(':') || mount.target.contains([':', '!']))) {
            return Err(HostError::new("Invalid path syntax for Android terminal mount"));
        }
        if reserved.iter().any(|path| target.starts_with(path) || path.starts_with(target)) ||
            mounts.iter().any(|other| other.target != mount.target && target.starts_with(&other.target)) {
            return Err(HostError::new(format!("Overlapping terminal mount target: {}", mount.target)));
        }
        if profile.terminal == PROOT_TERMINAL && !source.is_dir() {
            return Err(HostError::new(format!("PRoot mount source is not an accessible directory: {}", mount.source)));
        }
    }
    Ok(mounts)
}

/// Enters a session-owned mount namespace before invoking chroot with literal arguments.
fn buildAndroidChrootCommand(
    rootfs: &Path,
    workingDir: &str,
    mounts: &[TerminalMount],
    fullAccess: bool,
    workspaceDirectories: &[String],
) -> HostResult<AndroidPtyCommand> {
    buildAndroidChrootProcess(rootfs, workingDir, mounts, None, true, fullAccess, workspaceDirectories, &[])
}

/// Keeps the unprivileged guest home in app-owned storage mounted at the same path.
fn androidChrootHome() -> HostResult<std::path::PathBuf> {
    let home = requiredAndroidRuntimePath("OPERIT_ANDROID_INTERNAL_ROOT")?.join("android-runtime/chroot-home");
    std::fs::create_dir_all(&home)?;
    Ok(home)
}

/// Stages the explicitly authorized Android su command ahead of guest distribution utilities.
fn androidChrootSuDirectory(rootArguments: &[String], systemPath: &str) -> HostResult<std::path::PathBuf> {
    let program = rootArguments.first().ok_or_else(|| HostError::new("Chroot su requires an authorized Android su executable"))?;
    let program = if Path::new(program).is_absolute() {
        std::path::PathBuf::from(program)
    } else {
        env::split_paths(systemPath).map(|directory| directory.join(program)).find(|path| path.is_file())
            .ok_or_else(|| HostError::new("Authorized Android su executable is not on the host PATH"))?
    };
    let directory = androidChrootHome()?.join(".operit-su");
    std::fs::create_dir_all(&directory)?;
    let mut arguments = vec![program.to_string_lossy().into_owned()];
    arguments.extend_from_slice(&rootArguments[1..]);
    let command = arguments.iter().map(|argument| quoteAndroidShellArgument(argument)).collect::<Vec<_>>().join(" ");
    let temporary = directory.join(format!("su-{}", Uuid::new_v4()));
    std::fs::write(&temporary, format!("#!/bin/bash\nexec {command} -s /bin/bash \"$@\"\n"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&temporary, std::fs::Permissions::from_mode(0o700))?;
    }
    std::fs::rename(&temporary, directory.join("su"))?;
    Ok(directory)
}

/// Recognizes standard Linux guest roots so they are never mistaken for Android host directories.
fn androidChrootIsGuestDirectory(directory: &str) -> bool {
    let path = Path::new(directory);
    directory == "/" || ["/root", "/home", "/usr", "/bin", "/etc", "/var", "/tmp", "/run", "/opt", "/mnt", "/proc", "/dev", "/sys"]
        .iter().any(|root| path == Path::new(root) || path.starts_with(root))
}

/// Keeps guest rootfs paths distinct from full-access Android host paths.
fn androidChrootGuestDirectory(directory: &str, home: &str, workspaces: &[String], mounts: &[TerminalMount], fullAccess: bool) -> String {
    if directory == "/android-host" || directory.starts_with("/android-host/") {
        return directory.to_string();
    }
    let path = Path::new(directory);
    if directory == home {
        return directory.to_string();
    }
    if workspaces.iter().any(|root| path.starts_with(root)) {
        return androidMountedWorkingDirectory(directory, mounts);
    }
    if !fullAccess || mounts.iter().any(|mount| path.starts_with(Path::new(&mount.target))) ||
        androidChrootIsGuestDirectory(directory) {
        return directory.to_string();
    }
    format!("/android-host{directory}")
}

/// Passes launch mode and script literally across the root and mount namespace boundary.
fn buildAndroidChrootProcess(
    rootfs: &Path,
    workingDir: &str,
    mounts: &[TerminalMount],
    script: Option<&str>,
    managedPrompt: bool,
    fullAccess: bool,
    workspaceDirectories: &[String],
    guestEnvironment: &[(String, String)],
) -> HostResult<AndroidPtyCommand> {
    let mut launch = crate::terminal_chroot::launch(
        androidChrootHome()?.to_string_lossy().into_owned(), workingDir.into(),
        if managedPrompt { androidPtyPromptCommand() } else { String::new() }, script.map(str::to_owned),
        guestEnvironment.to_vec(),
    )?;
    launch.retainRoot = fullAccess;
    if fullAccess {
        launch.directory = androidChrootGuestDirectory(
            &launch.directory,
            &launch.home,
            workspaceDirectories,
            mounts,
            true,
        );
    }
    let mut request = serde_json::to_value(&launch).map_err(|error| HostError::new(error.to_string()))?;
    if !fullAccess {
        request["fuse"] = crate::document_filesystem::call(serde_json::json!({
            "operation": "chrootMounts", "directory": workingDir, "home": launch.home,
            "workspaces": workspaceDirectories, "mounts": mounts,
        }))?;
    }
    let bootstrap = crate::terminal_privilege::call(serde_json::json!({"operation": "chrootBootstrap"}))?;
    let classpath = bootstrap.get("classpath").and_then(serde_json::Value::as_str)
        .ok_or_else(|| HostError::new("Android chroot bootstrap classpath is missing"))?;
    let nativeLibraryDir = bootstrap.get("nativeLibraryDir").and_then(serde_json::Value::as_str)
        .ok_or_else(|| HostError::new("Android chroot native library directory is missing"))?;
    let rootArguments = crate::terminal_privilege::requireRootArguments()?;
    let systemPath = env::var("PATH")
        .map_err(|error| HostError::new(format!("Android terminal PATH is required: {error}")))?;
    let suDirectory = androidChrootSuDirectory(&rootArguments, &systemPath)?;
    let shell = "/system/bin/sh";
    let mut arguments = vec![
        "/system/bin/unshare".to_string(), "-m".into(), shell.into(), "-c".into(),
        include_str!("terminal_chroot.sh").into(), "operit-chroot".into(),
        rootfs.to_string_lossy().into_owned(),
        request.to_string(),
        classpath.into(), nativeLibraryDir.into(),
    ];
    for path in ["/proc", "/dev", "/sys", "/storage", "/data/local/tmp"] {
        arguments.extend([path.into(), path.into(), "rbind".into()]);
    }
    for path in ["/system", "/apex", "/linkerconfig"] {
        arguments.extend([path.into(), path.into(), "rbind".into()]);
    }
    let primaryStorage = bootstrap.get("primaryStorage").and_then(serde_json::Value::as_str)
        .ok_or_else(|| HostError::new("Android chroot primary storage is missing"))?;
    arguments.extend([primaryStorage.into(), "/sdcard".into(), "bind".into()]);
    arguments.extend([suDirectory.to_string_lossy().into_owned(), "/run/operit/bin".into(), "bind".into()]);
    arguments.extend([launch.home.clone(), launch.home, "bind".into()]);
    if fullAccess {
        for mount in mounts {
            arguments.extend([mount.source.clone(), mount.target.clone(), "bind".into()]);
        }
        for source in workspaceDirectories {
            if source != "/" && Path::new(source).is_absolute() && Path::new(source).is_dir()
                && !mounts.iter().any(|mount| Path::new(source).starts_with(Path::new(&mount.source)))
            {
                let target = androidMountedWorkingDirectory(source, mounts);
                arguments.extend([source.clone(), target, "bind".into()]);
            }
        }
        // Native Android scripts need their linker, property service and framework paths.
        for path in ["/vendor", "/product", "/system_ext", "/odm", "/storage", "/sdcard", "/data/adb"] {
            if Path::new(path).is_dir() {
                arguments.extend([path.into(), path.into(), "rbind".into()]);
            }
        }
        // Keep the Linux rootfs intact while exposing Android at a separate path.
        // Mask its host-side location to prevent a recursive view of the chroot.
        let rootfsPath = rootfs.to_string_lossy();
        arguments.extend(["/".into(), "/android-host".into(), "rbind".into()]);
        arguments.extend(["/".into(), format!("/android-host{rootfsPath}"), "mask".into()]);
    }
    let argv = if rootArguments.is_empty() {
        arguments.iter().map(|argument| cstring(argument)).collect::<HostResult<Vec<_>>>()?
    } else {
        let script = arguments.iter().map(|argument| quoteAndroidShellArgument(argument)).collect::<Vec<_>>().join(" ");
        [vec![shell.into(), "-c".into(), "exec \"$@\"".into(), "operit-root-chroot".into()],
            rootArguments.clone(), vec!["-c".into(), format!("exec {script}")]]
            .concat().iter().map(|argument| cstring(argument)).collect::<HostResult<Vec<_>>>()?
    };
    // app_process needs ART's environment before the bootstrap switches to the guest environment.
    let mut envp = vec![cstring(&format!("PATH={systemPath}"))?, cstring("TERM=xterm-256color")?];
    for name in ["ANDROID_ROOT", "ANDROID_DATA", "ANDROID_ART_ROOT", "ANDROID_I18N_ROOT",
        "ANDROID_TZDATA_ROOT", "BOOTCLASSPATH", "DEX2OATBOOTCLASSPATH"] {
        if let Ok(value) = env::var(name) {
            envp.push(cstring(&format!("{name}={value}"))?);
        }
    }
    Ok(AndroidPtyCommand {
        executable: argv[0].clone(),
        argv,
        envp,
        cwd: cstring("/")?,
        shizuku: false,
        workspace: None,
        rootArguments,
        dropRootToShell: false,
        workingDir: None,
        startupInput: None,
    })
}

/// Builds a piped process command for Android managed runtimes using a configured chroot profile.
pub(crate) fn buildAndroidChrootRuntimeCommand(
    profile: &operit_host_api::TerminalProfile,
    executable: &str,
    arguments: &[String],
    workingDirectory: Option<&str>,
    environment: &std::collections::BTreeMap<String, String>,
) -> HostResult<std::process::Command> {
    if profile.terminal != CHROOT_TERMINAL || profile.terminalType != "bash" {
        return Err(HostError::new("Managed runtime requires a chroot Bash profile"));
    }
    let rootfs = androidProfileRootfs(profile)?;
    let mounts = androidProfileMounts(profile)?;
    let workingDirectory = workingDirectory.unwrap_or("/root");
    let mut workspaces = Vec::new();
    let mut addWorkspace = |path: &str| -> HostResult<()> {
        if androidChrootIsGuestDirectory(path) {
            return Ok(());
        }
        if operit_host_api::FileSystemResource::FileSystemResource::parse(path)?.is_some()
            || Path::new(path).is_dir()
        {
            workspaces.push(path.to_string());
        }
        Ok(())
    };
    addWorkspace(workingDirectory)?;
    for path in std::iter::once(executable).chain(arguments.iter().map(String::as_str)) {
        if Path::new(path).is_absolute() && !androidChrootIsGuestDirectory(path) {
            let rootfsPath = rootfs.join(path.trim_start_matches('/'));
            if rootfsPath.exists() {
                continue;
            }
            let parent = Path::new(path).parent().and_then(Path::to_str).unwrap_or(path);
            addWorkspace(parent)?;
        }
    }
    let mut commandText = String::from("exec ");
    commandText.push_str(&quoteAndroidShellArgument(executable));
    for argument in arguments {
        commandText.push(' ');
        commandText.push_str(&quoteAndroidShellArgument(argument));
    }
    let command = buildAndroidChrootProcess(
        &rootfs,
        workingDirectory,
        &mounts,
        Some(&commandText),
        false,
        false,
        &workspaces,
        &environment.iter().map(|(name, value)| (name.clone(), value.clone())).collect::<Vec<_>>(),
    )?;
    androidPtyCommandToProcess(command)
}

/// Converts a prepared Android launcher into a Child process while retaining its exact argv.
fn androidPtyCommandToProcess(command: AndroidPtyCommand) -> HostResult<std::process::Command> {
    let executable = command.executable.to_string_lossy().into_owned();
    let mut process = std::process::Command::new(executable);
    process.args(command.argv.iter().skip(1).map(|argument| argument.to_string_lossy().into_owned()));
    process.env_clear();
    for entry in command.envp {
        let entry = entry.to_string_lossy();
        let (name, value) = entry
            .split_once('=')
            .ok_or_else(|| HostError::new("Android chroot environment entry is invalid"))?;
        process.env(name, value);
    }
    process.current_dir(command.cwd.to_string_lossy().into_owned());
    process.stdin(std::process::Stdio::piped());
    process.stdout(std::process::Stdio::piped());
    process.stderr(std::process::Stdio::piped());
    Ok(process)
}

/// Starts Bash using the profile's exact Linux launcher and custom mounts.
fn buildAndroidProfileCommand(
    profile: &operit_host_api::TerminalProfile,
    workingDir: &str,
    fullAccess: bool,
    workspaceDirectories: &[String],
) -> HostResult<AndroidPtyCommand> {
    if profile.terminal == ANDROID_SYSTEM_TERMINAL {
        return buildAndroidShellProcess(workingDir, None, true, Some(profile), fullAccess);
    }
    let rootfs = androidProfileRootfs(profile)?;
    let mounts = androidProfileMounts(profile)?;
    if profile.terminal == CHROOT_TERMINAL {
        return buildAndroidChrootCommand(&rootfs, workingDir, &mounts, fullAccess, workspaceDirectories);
    }
    buildAndroidProotPtyCommand(&rootfs, workingDir, &mounts, &["--noprofile", "--norc", "-i"])
}

/// Builds both built-in and configured Linux PTYs with literal directory and mount arguments.
fn buildAndroidProotPtyCommand(
    rootfs: &Path,
    workingDir: &str,
    mounts: &[TerminalMount],
    shellArguments: &[&str],
) -> HostResult<AndroidPtyCommand> {
    let mut command = crate::runtime_common::buildAndroidProotCommandWithRootfs(
        "/bin/bash",
        Some(workingDir),
        rootfs,
        mounts,
    )?;
    command.env("TERM", "xterm-256color");
    command.env("PS1", "$PWD $ ");
    command.env("PROMPT_COMMAND", androidPtyPromptCommand());
    command.args(shellArguments);
    let executable = cstring(&command.get_program().to_string_lossy())?;
    let mut argv = vec![executable.clone()];
    for argument in command.get_args() {
        argv.push(cstring(&argument.to_string_lossy())?);
    }
    let mut environment: BTreeMap<std::ffi::OsString, std::ffi::OsString> =
        env::vars_os().collect();
    for (key, value) in command.get_envs() {
        match value {
            Some(value) => {
                environment.insert(key.into(), value.into());
            }
            None => {
                environment.remove(key);
            }
        }
    }
    let envp = environment
        .into_iter()
        .map(|(key, value)| {
            cstring(&format!(
                "{}={}",
                key.to_string_lossy(),
                value.to_string_lossy()
            ))
        })
        .collect::<HostResult<Vec<_>>>()?;
    Ok(AndroidPtyCommand {
        executable,
        argv,
        envp,
        cwd: cstringPath(
            command
                .get_current_dir()
                .ok_or_else(|| HostError::new("Proot process directory is required"))?,
        )?,
        shizuku: false,
        workspace: None,
        rootArguments: Vec::new(),
        dropRootToShell: false,
        workingDir: None,
        startupInput: None,
    })
}

/// Builds raw process arguments for every Android launcher without prompt instrumentation.
fn buildAndroidProcessCommand(profile: Option<&operit_host_api::TerminalProfile>, kind: &str, directory: &str, script: Option<&str>, fullAccess: bool, workspaceDirectories: &[String]) -> HostResult<AndroidPtyCommand> {
    if kind == "shell" || profile.is_some_and(|p| p.terminal == ANDROID_SYSTEM_TERMINAL) {
        return buildAndroidShellProcess(directory, script, false, profile, fullAccess);
    }
    let rootfs = match profile {
        Some(profile) => androidProfileRootfs(profile)?,
        None => requiredAndroidRuntimePath("OPERIT_ANDROID_ROOTFS_DIR")?,
    };
    let mounts = match profile { Some(profile) => androidProfileMounts(profile)?, None => Vec::new() };
    if profile.is_some_and(|profile| profile.terminal == CHROOT_TERMINAL) {
        return buildAndroidChrootProcess(&rootfs, directory, &mounts, script, false, fullAccess, workspaceDirectories, &[]);
    }
    let args = match script { Some(script) => vec!["--noprofile", "--norc", "-c", script], None => vec!["--noprofile", "--norc", "-i"] };
    let mut command = buildAndroidProotPtyCommand(&rootfs, directory, &mounts, &args)?;
    if script.is_some() {
        command.envp.retain(|entry| !entry.as_bytes().starts_with(b"GIT_PAGER="));
        command.envp.push(cstring("GIT_PAGER=cat")?);
    }
    command.envp.retain(|entry| !entry.as_bytes().starts_with(b"PROMPT_COMMAND=") && !entry.as_bytes().starts_with(b"PS1="));
    Ok(command)
}

/// Builds the PTY startup command for an Android terminal type.
fn buildAndroidPtyCommand(terminalType: &str, workingDir: &str) -> HostResult<AndroidPtyCommand> {
    match terminalType {
        "bash" => buildAndroidBashPtyCommand(workingDir),
        "shell" => buildAndroidShellPtyCommand(workingDir),
        value => Err(HostError::new(format!(
            "Unsupported terminal type for android host: {value}"
        ))),
    }
}

/// Builds the PTY startup command for Android proot Linux bash.
fn buildAndroidBashPtyCommand(workingDir: &str) -> HostResult<AndroidPtyCommand> {
    let rootfs = requiredAndroidRuntimePath("OPERIT_ANDROID_ROOTFS_DIR")?;
    buildAndroidProotPtyCommand(&rootfs, workingDir, &[], &["--login", "-i"])
}

/// Builds the PTY startup command for Android system shell.
fn buildAndroidShellPtyCommand(workingDir: &str) -> HostResult<AndroidPtyCommand> {
    buildAndroidShellProcess(workingDir, None, true, None, false)
}

struct NativeBash {
    executable: std::path::PathBuf,
    home: std::path::PathBuf,
    mtPrefix: Option<std::path::PathBuf>,
}

fn nativeBashHome() -> HostResult<std::path::PathBuf> {
    let home = requiredAndroidRuntimePath("OPERIT_ANDROID_INTERNAL_ROOT")?.join("android-bash/home");
    std::fs::create_dir_all(&home)?;
    Ok(home)
}

fn nativeBashUsesMt(profile: &operit_host_api::TerminalProfile) -> HostResult<bool> {
    match profile.options.get(MT_EXTENSION).map(String::as_str) {
        Some(value @ ("off" | "on")) if profile.options.len() == 1 => Ok(value == "on"),
        _ => Err(HostError::new("Android Bash requires mtExtension set to off or on")),
    }
}

impl NativeBash {
    /// Only the app process owns the private home and package manager bridge.
    fn supported() -> bool {
        #[cfg(target_os = "android")]
        { (unsafe { libc::geteuid() } % 100_000) >= 10_000 }
        #[cfg(not(target_os = "android"))]
        { true }
    }

    fn prepare(profile: &operit_host_api::TerminalProfile, shizuku: bool) -> HostResult<Self> {
        if !Self::supported() {
            return Err(HostError::new("Native Bash requires an Android application UID"));
        }
        let mt = nativeBashUsesMt(profile)?;
        if shizuku {
            let result = crate::terminal_privilege::call(serde_json::json!({
                "operation":"shizukuBashPrepare", "mt":mt,
            }))?;
            let path = |key: &str| -> HostResult<std::path::PathBuf> {
                result[key].as_str().filter(|p| p.starts_with("/data/local/tmp/") && !p.contains(':'))
                    .map(Into::into).ok_or_else(|| HostError::new("Invalid Shizuku Bash path"))
            };
            let root = path("root")?;
            return Ok(Self {
                executable: root.join("bin/bash"), home: root.join("home"),
                mtPrefix: if mt { Some(path("prefix")?) } else { None },
            });
        }
        let mtPrefix = if mt {
            let result = crate::terminal_privilege::call(serde_json::json!({"operation":"mtTerminalPrepare"}))?;
            Some(result["prefix"].as_str().filter(|s| s.starts_with('/') && !s.contains(':'))
                .ok_or_else(|| HostError::new("Invalid MT terminal extension directory"))?.into())
        } else { None };
        Ok(Self { executable: requiredAndroidRuntimePath("OPERIT_ANDROID_BASH")?, home: nativeBashHome()?, mtPrefix })
    }
}

fn androidShellTransport(nativeBash: bool, fullAccess: bool,
    read: impl FnOnce() -> HostResult<crate::terminal_privilege::ShellPrivileges>,
) -> HostResult<crate::terminal_privilege::ShellTransport> {
    if nativeBash && !fullAccess { return Ok(crate::terminal_privilege::ShellTransport::App); }
    read()?.select()
}

/// Select Android's authorized transport before resolving any identity-specific paths.
fn buildAndroidShellProcess(workingDir: &str, script: Option<&str>, managedPrompt: bool,
    profile: Option<&operit_host_api::TerminalProfile>, fullAccess: bool) -> HostResult<AndroidPtyCommand> {
    let native = profile.filter(|p| p.terminalType == "bash");
    let transport = androidShellTransport(native.is_some(), fullAccess, crate::terminal_privilege::privileges)?;
    let shizuku = transport == crate::terminal_privilege::ShellTransport::Shizuku;
    let bash = native.map(|p| NativeBash::prepare(p, shizuku)).transpose()?;
    let runtimeDir = requiredAndroidRuntimePath("OPERIT_ANDROID_RUNTIME_DIR")?;
    let internalRoot = requiredAndroidRuntimePath("OPERIT_ANDROID_INTERNAL_ROOT")?;
    let tmpDir = requiredAndroidRuntimePath("OPERIT_ANDROID_RUNTIME_TMP")?;
    let nativeLibraryDir = requiredAndroidRuntimePath("OPERIT_ANDROID_NATIVE_LIBRARY_DIR")?;

    std::fs::create_dir_all(&tmpDir)?;

    let systemPath = env::var("PATH")
        .map_err(|error| HostError::new(format!("Android terminal PATH is required: {error}")))?;
    buildAndroidSystemShellProcess(
        script, managedPrompt, transport, bash.as_ref(),
        workingDir,
        &runtimeDir,
        &internalRoot,
        &tmpDir,
        &nativeLibraryDir,
        &systemPath,
    )
}

/// Matches the primary user's two data mount names without rewriting the guest path.
fn isAndroidPrivateDirectory(directory: &Path, internalRoot: &Path) -> bool {
    // Bind mounts can keep distinct absolute paths even after canonicalization.
    const PRIMARY_USER_ROOTS: [&str; 2] = ["/data/data", "/data/user/0"];
    let Some(files) = PRIMARY_USER_ROOTS
        .iter()
        .find_map(|base| internalRoot.strip_prefix(base).ok())
    else {
        return directory.starts_with(internalRoot);
    };
    PRIMARY_USER_ROOTS.iter().any(|base| {
        directory
            .strip_prefix(base)
            .is_ok_and(|relative| relative.starts_with(files))
    })
}

/// Supplies the full script to sh before startup; no startup text is typed into the terminal.
fn buildAndroidSystemShellProcess(
    command: Option<&str>, managedPrompt: bool, transport: crate::terminal_privilege::ShellTransport,
    bash: Option<&NativeBash>,
    workingDir: &str, runtimeDir: &Path, internalRoot: &Path, tmpDir: &Path,
    nativeLibraryDir: &Path, systemPath: &str,
) -> HostResult<AndroidPtyCommand> {
    use crate::terminal_privilege::ShellTransport;

    let mut workDir = nonBlank(workingDir, "working_directory")?;
    let shizuku = transport == ShellTransport::Shizuku;
    // The implicit app home cannot be opened by uid 2000. Real private workspaces
    // still use the existing scoped Binder mount below.
    if let Some(bash) = bash.filter(|_| shizuku) {
        if Path::new(&workDir) == internalRoot.join("android-bash/home") {
            workDir = bash.home.to_string_lossy().into_owned();
        }
    }
    let workspace = if transport == ShellTransport::Shizuku && isAndroidPrivateDirectory(Path::new(&workDir), internalRoot) {
        Some(format!("operit-workspace-{}", uuid::Uuid::new_v4().simple()))
    } else {
        None
    };
    let ldLibraryPath = format!(
        "{}:{}",
        nativeLibraryDir.to_string_lossy(),
        runtimeDir.to_string_lossy()
    );
    let shell = Path::new("/system/bin/sh");
    let interpreter = bash.map_or(shell, |b| b.executable.as_path()).to_string_lossy();
    let mut arguments = Vec::<String>::new();
    if bash.is_some() { arguments.push("--noprofile".into()); }
    match command {
        Some(script) => arguments.extend(["-c".into(), script.into()]),
        None => arguments.push("-i".into()),
    }
    let commandText;
    let mut environment = if shizuku && bash.is_none() {
        vec![
            "PATH=/system/bin:/system/xbin".to_string(),
            "HOME=/sdcard".to_string(),
            "TMPDIR=/data/local/tmp".to_string(),
            "TERM=xterm-256color".to_string(),
            "LANG=en_US.UTF-8".to_string(),
        ]
    } else if let Some(bash) = bash {
        let home = bash.home.display();
        let runtimeDir = if shizuku {
            bash.executable.parent().ok_or_else(|| HostError::new("Missing Shizuku Bash directory"))?
        } else { runtimeDir };
        let tmpDir = if shizuku { Path::new("/data/local/tmp") } else { tmpDir };
        let ldLibraryPath = if shizuku { nativeLibraryDir.to_string_lossy().into_owned() } else { ldLibraryPath };
        let mut path = format!("{}:{home}/bin:{systemPath}", runtimeDir.display());
        let mut libs = ldLibraryPath;
        let mut vars = vec![
            format!("HOME={home}"), format!("SHELL={interpreter}"), format!("TMPDIR={}", tmpDir.display()),
            "TERM=xterm-256color".into(), "LANG=en_US.UTF-8".into(), "HISTCONTROL=ignoreboth".into(),
            r"PS1=\w \$ ".into(),
        ];
        if let Some(prefix) = &bash.mtPrefix {
            let prefix = prefix.display();
            path = format!("{prefix}/bin:{path}");
            libs = format!("{prefix}/lib:{libs}");
            vars.extend([format!("PREFIX={prefix}"), format!("SSL_CERT_FILE={prefix}/etc/ssl/cert.pem"),
                format!("CURL_CA_BUNDLE={prefix}/etc/ssl/cert.pem"), format!("OPENSSL_CONF={prefix}/etc/ssl/openssl.cnf"),
                format!("WGETRC={prefix}/etc/wgetrc")]);
        }
        vars.extend([format!("PATH={path}"), format!("LD_LIBRARY_PATH={libs}")]);
        if managedPrompt { vars.push(format!("PROMPT_COMMAND={}", androidPtyPromptCommand())); }
        vars
    } else {
        vec![
            format!("PATH={}:{}", runtimeDir.to_string_lossy(), systemPath),
            format!("HOME={}", internalRoot.to_string_lossy()),
            format!("LD_LIBRARY_PATH={ldLibraryPath}"),
            format!("TMPDIR={}", tmpDir.to_string_lossy()),
            "TERM=xterm-256color".to_string(),
            "LANG=en_US.UTF-8".to_string(),
        ]
    };
    if command.is_some() { environment.push("GIT_PAGER=cat".into()); }
    let mut startDirectory = workDir.clone();
    let endpoint = match &workspace {
        Some(endpoint) => Some(endpoint.clone()),
        None => crate::runtime_common::documentEndpoint(Some(&workDir))?,
    };
    if let Some(endpoint) = endpoint {
        // Shell can execute APK libraries directly, but cannot traverse private runtime symlinks.
        let (proot, loader) = if transport == ShellTransport::Shizuku {
            (nativeLibraryDir.join("liboperit_proot.so"), nativeLibraryDir.join("liboperit_loader.so"))
        } else {
            (requiredAndroidRuntimePath("OPERIT_ANDROID_PROOT")?, requiredAndroidRuntimePath("OPERIT_ANDROID_LOADER")?)
        };
        environment.extend([format!("PROOT_LOADER={}", loader.to_string_lossy()),
            format!("PROOT_TMP_DIR={}", if transport == ShellTransport::Shizuku { "/data/local/tmp".into() } else { tmpDir.to_string_lossy() })]);
        // Enter the private cwd through the live document syscalls. PRoot's initial
        // native chdir can silently fall back to /, where no user command may run.
        let mut args = vec![proot.to_string_lossy().into_owned(), format!("--operit-document-fs={endpoint}"),
            "-r".into(), "/".into(), "-w".into()];
        if workspace.is_some() {
            args.extend(["/".into(), "/system/bin/sh".into(), "-c".into(),
                r#"cd "$1" || exit 1; shift; exec "$@""#.into(), "operit-workspace".into(), workDir.clone()]);
        } else {
            args.push(workDir.clone());
        }
        args.push(interpreter.into_owned());
        args.extend(arguments);
        commandText = format!("exec {}", args.iter().map(|arg| quoteAndroidShellArgument(arg)).collect::<Vec<_>>().join(" "));
        startDirectory = if transport == ShellTransport::Shizuku { "/".into() } else { internalRoot.to_string_lossy().into_owned() };
    } else if bash.is_some() {
        commandText = format!("exec {} {}", quoteAndroidShellArgument(&interpreter),
            arguments.iter().map(|arg| quoteAndroidShellArgument(arg)).collect::<Vec<_>>().join(" "));
    } else {
        commandText = match command {
            Some(command) => format!("exec /system/bin/sh -c {}", quoteAndroidShellArgument(command)),
            None => "exec /system/bin/sh -i".into(),
        };
    }
    let exports = environment
        .iter()
        .map(|value| format!("export {}", quoteAndroidShellArgument(value)))
        .collect::<Vec<_>>()
        .join("; ");
    let guard = if matches!(transport, ShellTransport::Root(_)) {
        "[ \"$(/system/bin/id -u)\" = 0 ] || exit 126; "
    } else {
        ""
    };
    let script = format!(
        "{guard}{exports}; cd {} || exit; {commandText}",
        quoteAndroidShellArgument(&startDirectory)
    );
    let argv = match &transport {
        ShellTransport::Root(arguments) => {
            let mut argv = vec![
                cstringPath(shell)?,
                cstring("-c")?,
                cstring("exec \"$@\"")?,
                cstring("operit-root-shell")?,
            ];
            for argument in arguments {
                argv.push(cstring(argument)?);
            }
            argv.extend([cstring("-c")?, cstring(&script)?]);
            argv
        }
        _ => vec![cstringPath(shell)?, cstring("-c")?, cstring(&script)?],
    };
    let envp = environment
        .iter()
        .map(|value| cstring(value))
        .collect::<HostResult<Vec<_>>>()?;
    androidLogInfo(&format!(
        "buildAndroidPtyCommand type=shell transport={transport:?} workingDir={workDir} runtimeDir={} internalRoot={} tmpDir={} nativeLibraryDir={}",
        runtimeDir.to_string_lossy(),
        internalRoot.to_string_lossy(),
        tmpDir.to_string_lossy(),
        nativeLibraryDir.to_string_lossy()
    ));
    Ok(AndroidPtyCommand {
        executable: cstringPath(shell)?,
        argv,
        envp,
        cwd: if transport == ShellTransport::Shizuku {
            cstring("/")?
        } else {
            cstringPath(&internalRoot)?
        },
        shizuku: transport == ShellTransport::Shizuku,
        workspace,
        rootArguments: match transport {
            ShellTransport::Root(arguments) => arguments,
            _ => Vec::new(),
        },
        dropRootToShell: false,
        workingDir: Some(workDir),
        startupInput: (managedPrompt && bash.is_none()).then(|| include_str!("system_shell_init.sh").to_string()),
    })
}

/// Quotes literal environment values and paths without interpreting shell expressions.
fn quoteAndroidShellArgument(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}

fn androidPtyPromptCommand() -> String {
    r#"__operit_status=$?; printf '\033]133;OperitPrompt=%s:%s\007' "$(printf '%s' "$PWD" | base64 | tr -d '\n')" "$__operit_status""#.to_string()
}

fn androidTerminalDebugInfo(workingDir: &str) -> HostResult<BTreeMap<String, String>> {
    let runtimeDir = requiredAndroidRuntimePath("OPERIT_ANDROID_RUNTIME_DIR")?;
    let rootfsDir = requiredAndroidRuntimePath("OPERIT_ANDROID_ROOTFS_DIR")?;
    let runtimeRoot = requiredAndroidRuntimePath("OPERIT_ANDROID_RUNTIME_ROOT")?;
    let workspaceRoot = requiredAndroidRuntimePath("OPERIT_ANDROID_WORKSPACE_ROOT")?;
    let internalRoot = requiredAndroidRuntimePath("OPERIT_ANDROID_INTERNAL_ROOT")?;
    let tmpDir = requiredAndroidRuntimePath("OPERIT_ANDROID_RUNTIME_TMP")?;
    let proot = requiredAndroidRuntimePath("OPERIT_ANDROID_PROOT")?;
    let bash = requiredAndroidRuntimePath("OPERIT_ANDROID_BASH")?;
    let loader = requiredAndroidRuntimePath("OPERIT_ANDROID_LOADER")?;
    let busybox = requiredAndroidRuntimePath("OPERIT_ANDROID_BUSYBOX")?;
    let nativeLibraryDir = requiredAndroidRuntimePath("OPERIT_ANDROID_NATIVE_LIBRARY_DIR")?;
    let rootfsBash = rootfsDir.join("bin/bash");
    let workDir = nonBlank(workingDir, "working_directory")?;
    let mut info = BTreeMap::new();
    insertPathDebug(&mut info, "runtimeDir", &runtimeDir);
    insertPathDebug(&mut info, "rootfsDir", &rootfsDir);
    insertPathDebug(&mut info, "runtimeRoot", &runtimeRoot);
    insertPathDebug(&mut info, "workspaceRoot", &workspaceRoot);
    insertPathDebug(&mut info, "internalRoot", &internalRoot);
    insertPathDebug(&mut info, "tmpDir", &tmpDir);
    insertPathDebug(&mut info, "proot", &proot);
    insertPathDebug(&mut info, "bash", &bash);
    insertPathDebug(&mut info, "loader", &loader);
    insertPathDebug(&mut info, "busybox", &busybox);
    insertPathDebug(&mut info, "nativeLibraryDir", &nativeLibraryDir);
    insertPathDebug(&mut info, "rootfsBash", &rootfsBash);
    info.insert("workingDirectory".to_string(), workDir.clone());
    info.insert("promptCommand".to_string(), androidPtyPromptCommand());
    info.insert("bashTerminalType".to_string(), "bash".to_string());
    info.insert("shellTerminalType".to_string(), "shell".to_string());
    info.insert(
        "argv".to_string(),
        buildAndroidBashPtyCommand(&workDir)?
            .argv.iter()
            .map(|argument| quoteAndroidShellArgument(&argument.to_string_lossy()))
            .collect::<Vec<_>>()
            .join(" "),
    );
    Ok(info)
}

fn insertPathDebug(info: &mut BTreeMap<String, String>, key: &str, path: &Path) {
    info.insert(key.to_string(), path.to_string_lossy().to_string());
    info.insert(format!("{key}.exists"), path.exists().to_string());
    info.insert(format!("{key}.isFile"), path.is_file().to_string());
    info.insert(format!("{key}.isDir"), path.is_dir().to_string());
}

fn cstring(value: &str) -> HostResult<CString> {
    CString::new(value).map_err(|error| HostError::new(error.to_string()))
}

fn cstringPath(path: &Path) -> HostResult<CString> {
    CString::new(path.to_string_lossy().as_bytes())
        .map_err(|error| HostError::new(error.to_string()))
}

/// Starts a local child or a remote Shizuku PTY exactly once.
fn startAndroidPtyProcess(
    command: &AndroidPtyCommand,
    rows: u16,
    cols: u16,
) -> HostResult<(AndroidPtyProcess, RawFd, RawFd)> {
    if command.shizuku {
        let request = serde_json::json!({
            "operation": "start", "argv": command.argv.iter().map(|s| s.to_string_lossy()).collect::<Vec<_>>(),
            "env": command.envp.iter().map(|s| s.to_string_lossy()).collect::<Vec<_>>(),
            "workspace": command.workspace.as_ref().map(|endpoint| serde_json::json!({
                "endpoint": endpoint, "path": command.workingDir,
            })),
            "cwd": command.cwd.to_string_lossy(), "rows": rows, "cols": cols,
        });
        let response = crate::terminal_privilege::call(request)?;
        let pid = requiredPtyInteger(&response, "pid")?;
        let reader = requiredPtyInteger(&response, "readFd")?;
        let writer = requiredPtyInteger(&response, "writeFd")?;
        return Ok((AndroidPtyProcess::Shizuku(pid), reader, writer));
    }
    let (pid, fd) = forkPtyExecve(command, rows, cols)?;
    #[cfg(target_os = "android")]
    {
        let writer = unsafe { libc::fcntl(fd, libc::F_DUPFD_CLOEXEC, 0) };
        if writer < 0 {
            let _ = terminateAndroidPtyProcess(&AndroidPtyProcess::Local(pid, command.rootArguments.clone()));
            unsafe {
                libc::close(fd);
            }
            return Err(HostError::new("Could not duplicate Android PTY writer"));
        }
        Ok((AndroidPtyProcess::Local(pid, command.rootArguments.clone()), fd, writer))
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (pid, fd);
        unreachable!("forkPtyExecve rejects non-Android hosts")
    }
}

/// Rejects malformed process handles before they reach POSIX or Binder operations.
fn requiredPtyInteger(value: &serde_json::Value, key: &str) -> HostResult<i32> {
    value
        .get(key)
        .and_then(serde_json::Value::as_i64)
        .and_then(|v| i32::try_from(v).ok())
        .filter(|v| *v >= 0)
        .ok_or_else(|| HostError::new(format!("Invalid Android PTY {key}")))
}

/// One `/proc/<pid>` record needed to decide what a session close must kill.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ProcRecord {
    pid: i32,
    pgrp: i32,
    tracer_pid: i32,
}

/// Parses the fields after `comm` in `/proc/<pid>/stat`.
///
/// `comm` is parenthesised and may itself contain spaces or parentheses, so the
/// split must start after the LAST ')'. Field indexes below are relative to the
/// state character (proc(5) field 3).
fn parseProcStat(pid: i32, stat: &str) -> Option<ProcRecord> {
    let close = stat.rfind(')')?;
    let fields: Vec<&str> = stat.get(close + 1..)?.split_whitespace().collect();
    // fields[0]=state(3) fields[1]=ppid(4) fields[2]=pgrp(5)
    let pgrp = fields.get(2)?.parse::<i32>().ok()?;
    Some(ProcRecord { pid, pgrp, tracer_pid: 0 })
}

/// Reads `TracerPid:` from `/proc/<pid>/status`; 0 means untraced.
fn parseTracerPid(status: &str) -> i32 {
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("TracerPid:") {
            return rest.trim().parse::<i32>().unwrap_or(0);
        }
    }
    0
}

/// Computes the kill set for a session leader: its own process group plus every
/// task it traces.
///
/// proot is a ptrace tracer. Killing only the tracer detaches its guests, which
/// are then reparented to PID 1 and keep running (observed: a `bash -c` busy
/// loop at ~99% CPU for hours after the session reported a successful close).
/// Guests normally share the tracer's process group, but a guest that calls
/// setpgid escapes it, so tracees are collected explicitly as well.
///
/// Returns (process groups to signal, individual pids to signal). The leader pid
/// itself is always included so a leader that already left its group is covered.
fn sessionKillTargets(leader: i32, own_group: i32, records: &[ProcRecord]) -> (Vec<i32>, Vec<i32>) {
    let mut pids: Vec<i32> = vec![leader];
    for record in records {
        if record.pid != leader && record.tracer_pid == leader && !pids.contains(&record.pid) {
            pids.push(record.pid);
        }
    }
    // Group signalling is an optimisation for descendants that are neither the
    // leader nor a direct tracee (e.g. a shell's own children). It is only safe
    // when the group's leader is provably part of this session: proot remaps
    // group ids inside the guest namespace, so a guest can report the *caller's*
    // group. Signalling that blindly kills unrelated sessions (observed on
    // device: the calling shell died with SIGKILL).
    let mut groups: Vec<i32> = Vec::new();
    for record in records {
        if record.pgrp <= 0 || !pids.contains(&record.pid) {
            continue;
        }
        // Never signal the caller's own group: inside a proot guest the reported
        // group can be the host session's, and killing it terminates the app's
        // own terminal (observed on device: exit 137).
        if record.pgrp == own_group {
            continue;
        }
        // The group id must itself belong to the kill set as a process.
        if pids.contains(&record.pgrp) && !groups.contains(&record.pgrp) {
            groups.push(record.pgrp);
        }
    }
    (groups, pids)
}

/// Orders tracees before process groups and the tracer to prevent detached guests.
fn sessionKillSignals(leader: i32, groups: &[i32], pids: &[i32]) -> Vec<i32> {
    pids.iter().copied().filter(|pid| *pid != leader)
        .chain(groups.iter().map(|group| -*group))
        .chain(std::iter::once(leader)).collect()
}

/// Signals every target, tolerating only processes that have already exited.
#[cfg(target_os = "android")]
unsafe fn signalAndroidSessionTree(leader: i32, rootArguments: &[String])
    -> HostResult<Option<std::process::Child>> {
    let records = collectProcRecords();
    let (groups, pids) = sessionKillTargets(leader, libc::getpgrp(), &records);
    let targets = sessionKillSignals(leader, &groups, &pids);
    if let Some((su, arguments)) = rootArguments.split_first() {
        let mut script = String::from("failed=0;");
        for target in targets {
            let path = if target < 0 { format!("/proc/{}", -target) }
                else { format!("/proc/{target}") };
            script.push_str(&format!(
                "/system/bin/kill -KILL -- {target} 2>/dev/null || {{ [ ! -d {path} ] || failed=1; }};"
            ));
        }
        script.push_str("exit $failed");
        return std::process::Command::new(su).args(arguments).arg("-c").arg(script)
            .stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null()).spawn().map(Some).map_err(Into::into);
    }
    let mut failure = None;
    for target in targets {
        if libc::kill(target, libc::SIGKILL) < 0 {
            let error = std::io::Error::last_os_error();
            if error.raw_os_error() != Some(libc::ESRCH) && failure.is_none() {
                failure = Some(error);
            }
        }
    }
    match failure { Some(error) => Err(error.into()), None => Ok(None) }
}

/// Reaps signalled children through nonblocking polls on the shared Host scheduler.
#[cfg(target_os = "android")]
fn reapAndroidSession(leader: i32, mut root: Option<std::process::Child>) -> HostResult<()> {
    use operit_host_api::HostRuntimeTaskSchedulerHost;
    operit_host_native_common::NativeHostRuntimeTaskSchedulerHost::new()
        .scheduleHostRuntimeAsyncTask("android-terminal-reap", Box::new(move || Box::pin(async move {
            let result: HostResult<()> = async {
                let scheduler = operit_host_native_common::NativeHostRuntimeTaskSchedulerHost::new();
                while let Some(child) = root.as_mut() {
                    match child.try_wait()? {
                        Some(status) => {
                            if !status.success() {
                                return Err(HostError::new(format!("Root terminal close failed: {status}")));
                            }
                            root = None;
                        }
                        None => scheduler.waitForHostRuntimeDelay(10).await?,
                    }
                }
                loop {
                    let mut status = 0;
                    let result = unsafe { libc::waitpid(leader, &mut status, libc::WNOHANG) };
                    if result == leader { return Ok(()); }
                    if result < 0 {
                        let error = std::io::Error::last_os_error();
                        match error.raw_os_error() {
                            Some(libc::ECHILD) => return Ok(()),
                            Some(libc::EINTR) => continue,
                            _ => return Err(error.into()),
                        }
                    }
                    scheduler.waitForHostRuntimeDelay(10).await?;
                }
            }.await;
            if let Err(error) = result { androidLogError(&error.message); }
        })))
}

/// Snapshots the process table once so the kill set is computed from one view.
#[cfg(target_os = "android")]
fn collectProcRecords() -> Vec<ProcRecord> {
    let mut records = Vec::new();
    let Ok(entries) = std::fs::read_dir("/proc") else { return records };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let Ok(pid) = name.parse::<i32>() else { continue };
        let Ok(stat) = std::fs::read_to_string(format!("/proc/{name}/stat")) else { continue };
        let Some(mut record) = parseProcStat(pid, &stat) else { continue };
        if let Ok(status) = std::fs::read_to_string(format!("/proc/{name}/status")) {
            record.tracer_pid = parseTracerPid(&status);
        }
        records.push(record);
    }
    records
}

/// Stops a session through the same security context that created it.
fn terminateAndroidPtyProcess(process: &AndroidPtyProcess) -> HostResult<()> {
    match process {
        AndroidPtyProcess::Termux(control) => control.close(),
        AndroidPtyProcess::Shizuku(pid) => {
            crate::terminal_privilege::call(
                serde_json::json!({"operation": "close", "pid": pid}),
            )?;
        }
        AndroidPtyProcess::Local(pid, rootArguments) => {
            #[cfg(target_os = "android")]
            unsafe {
                let mut status = 0;
                // A reaped PID can already belong to an unrelated process.
                let pid = *pid;
                if pid <= 0 { return Ok(()); }
                loop {
                    match libc::waitpid(pid, &mut status, libc::WNOHANG) {
                        0 => break,
                        result if result == pid => return Ok(()),
                        _ => {}
                    }
                    let error = std::io::Error::last_os_error();
                    match error.raw_os_error() {
                        Some(libc::EINTR) => continue,
                        Some(libc::ECHILD) => return Ok(()),
                        _ => return Err(error.into()),
                    }
                }
                // Kill the whole session tree first: proot is a ptrace tracer and
                // its guests survive the tracer's death, get reparented to PID 1
                // and keep running. Signalling only `pid` used to leave an orphaned
                // `bash -c` burning a core after the close reported success.
                let root = signalAndroidSessionTree(pid, rootArguments)?;
                reapAndroidSession(pid, root)?;
            }
            #[cfg(not(target_os = "android"))]
            let _ = (pid, rootArguments);
        }
    }
    Ok(())
}

/// Resizes the remote controlling PTY rather than assuming a local child.
fn resizeAndroidPtyProcess(
    process: &mut AndroidPtyProcess,
    fd: RawFd,
    rows: u16,
    cols: u16,
) -> HostResult<()> {
    match process {
        AndroidPtyProcess::Termux(control) => control.resize(rows, cols),
        AndroidPtyProcess::Local(..) => setPtyWindowSize(fd, rows, cols),
        AndroidPtyProcess::Shizuku(pid) => crate::terminal_privilege::call(
            serde_json::json!({"operation": "resize", "pid": pid, "rows": rows, "cols": cols}),
        )
        .map(|_| ()),
    }
}

/// A root-started Shizuku (e.g. KernelSU) passes uid 0 to directly launched processes
/// children; the terminal promises shell identity, so drop before exec or die.
/// Mirrors Operit1's shell_identity_launcher: groups → gid → uid → setcon.
#[cfg(target_os = "android")]
unsafe fn dropRootToShellIdentity() {
    const SHELL_UID: libc::uid_t = 2000;
    const SHELL_GID: libc::gid_t = 2000;
    const SHELL_GROUPS: [libc::gid_t; 12] = [
        2000, // shell
        1004, // input
        1007, // log
        1011, // adb
        1015, // sdcard_rw
        1028, // sdcard_r
        3001, // net_bt_admin
        3002, // net_bt
        3003, // inet
        3006, // net_bw_stats
        3009, // readproc
        3011, // uhid
    ];
    let fail = |message: &[u8]| -> ! {
        libc::write(libc::STDERR_FILENO, message.as_ptr().cast(), message.len());
        libc::_exit(126);
    };
    if libc::setgroups(SHELL_GROUPS.len(), SHELL_GROUPS.as_ptr()) != 0 {
        fail(b"setgroups(shell) failed\n");
    }
    if libc::setgid(SHELL_GID) != 0 {
        fail(b"setgid(2000) failed\n");
    }
    if libc::setuid(SHELL_UID) != 0 {
        fail(b"setuid(2000) failed\n");
    }
    // Best effort: some su domains cannot dyntransition to u:r:shell:s0, and
    // uid 2000 already removes root DAC powers. Drop uid first because the
    // shell domain would deny setuid/setgid.
    let context = b"u:r:shell:s0\0";
    let fd = libc::open(
        b"/proc/self/attr/current\0".as_ptr().cast(),
        libc::O_WRONLY | libc::O_CLOEXEC,
    );
    let switched = fd >= 0 && {
        let written = libc::write(fd, context.as_ptr().cast(), context.len());
        libc::close(fd);
        written == context.len() as libc::ssize_t
    };
    if !switched {
        let message = b"setcon(u:r:shell:s0) failed; continuing as uid 2000\n";
        libc::write(libc::STDERR_FILENO, message.as_ptr().cast(), message.len());
    }
    if libc::getuid() != SHELL_UID || libc::getgid() != SHELL_GID {
        fail(b"shell identity verification failed\n");
    }
}

#[cfg(target_os = "android")]
const PTY_LAUNCH_CHDIR: u8 = 0;
#[cfg(target_os = "android")]
const PTY_LAUNCH_EXECVE: u8 = 1;

/// Sends the failed syscall and errno without allocating in the forked child.
#[cfg(target_os = "android")]
fn reportAndroidPtyLaunchFailure(mut writer: std::io::PipeWriter, stage: u8) -> ! {
    let errno = unsafe { *libc::__errno() };
    let mut report = [0; 5];
    report[0] = stage;
    report[1..].copy_from_slice(&errno.to_ne_bytes());
    let _ = writer.write_all(&report);
    unsafe { libc::_exit(1) }
}

/// Waits for exec to close the diagnostics pipe or for the child to report a failure.
#[cfg(target_os = "android")]
fn readAndroidPtyLaunchFailure(
    mut reader: std::io::PipeReader,
    command: &AndroidPtyCommand,
) -> HostResult<()> {
    use std::io::Read;

    let stage = match reader.by_ref().bytes().next().transpose()? {
        None => return Ok(()),
        Some(PTY_LAUNCH_CHDIR) => "chdir",
        Some(PTY_LAUNCH_EXECVE) => "execve",
        Some(_) => return Err(HostError::new("Invalid Android PTY launch failure stage")),
    };
    let mut errno = [0; 4];
    reader.read_exact(&mut errno)?;
    let errno = i32::from_ne_bytes(errno);
    Err(HostError::new(format!(
        "Android PTY child failed to launch: stage={stage} errno={errno} exec={} cwd={}",
        command.executable.to_string_lossy(),
        command.cwd.to_string_lossy(),
    )))
}

/// Forks the PTY child in the current process's Android security context.
fn forkPtyExecve(
    command: &AndroidPtyCommand,
    rows: u16,
    cols: u16,
) -> HostResult<(AndroidPid, RawFd)> {
    #[cfg(not(target_os = "android"))]
    {
        let _ = (command, rows, cols);
        return Err(HostError::new(
            "Android PTY is only available on Android target",
        ));
    }

    #[cfg(target_os = "android")]
    {
        let argv: Vec<_> = command
            .argv
            .iter()
            .map(|item| item.as_ptr())
            .chain(std::iter::once(ptr::null()))
            .collect();
        let envp: Vec<_> = command
            .envp
            .iter()
            .map(|item| item.as_ptr())
            .chain(std::iter::once(ptr::null()))
            .collect();
        let (reader, writer) = std::io::pipe().map_err(|error| {
            HostError::new(format!("Could not create Android PTY diagnostics pipe: {error}"))
        })?;
        let mut masterFd: libc::c_int = -1;
        let mut termios = operitTermios();
        let mut winsize = libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let pid =
            unsafe { libc::forkpty(&mut masterFd, ptr::null_mut(), &mut termios, &mut winsize) };
        if pid < 0 {
            androidLogError("forkpty failed");
            return Err(HostError::new("forkpty failed"));
        }
        if pid == 0 {
            drop(reader);
            unsafe {
                if command.dropRootToShell && libc::geteuid() == 0 {
                    dropRootToShellIdentity();
                }
                if libc::chdir(command.cwd.as_ptr()) != 0 {
                    reportAndroidPtyLaunchFailure(writer, PTY_LAUNCH_CHDIR);
                }
                libc::execve(command.executable.as_ptr(), argv.as_ptr(), envp.as_ptr());
            }
            reportAndroidPtyLaunchFailure(writer, PTY_LAUNCH_EXECVE);
        }
        drop(writer);
        let launch = if unsafe { libc::fcntl(masterFd, libc::F_SETFD, libc::FD_CLOEXEC) } < 0 {
            Err(HostError::new("Could not mark Android PTY close-on-exec"))
        } else {
            readAndroidPtyLaunchFailure(reader, command)
        };
        if let Err(error) = launch {
            let _ = terminateAndroidPtyProcess(&AndroidPtyProcess::Local(pid, command.rootArguments.clone()));
            unsafe {
                libc::close(masterFd);
            }
            return Err(error);
        }
        Ok((pid, masterFd))
    }
}

/// Forks a noninteractive child with separate stdout/stderr pipes so binary
/// output (e.g. screencap PNG) never passes through PTY line discipline.
#[cfg(target_os = "android")]
fn forkPipeExecve(command: &AndroidPtyCommand) -> HostResult<(AndroidPid, RawFd, RawFd)> {
    let mut stdoutPipe: [libc::c_int; 2] = [-1, -1];
    let mut stderrPipe: [libc::c_int; 2] = [-1, -1];
    unsafe {
        if libc::pipe(stdoutPipe.as_mut_ptr()) != 0 {
            return Err(HostError::new("stdout pipe failed"));
        }
        if libc::pipe(stderrPipe.as_mut_ptr()) != 0 {
            libc::close(stdoutPipe[0]);
            libc::close(stdoutPipe[1]);
            return Err(HostError::new("stderr pipe failed"));
        }
        let pid = libc::fork();
        if pid < 0 {
            for fd in stdoutPipe.iter().chain(stderrPipe.iter()) {
                libc::close(*fd);
            }
            return Err(HostError::new("fork failed"));
        }
        if pid == 0 {
            if libc::dup2(stdoutPipe[1], libc::STDOUT_FILENO) < 0
                || libc::dup2(stderrPipe[1], libc::STDERR_FILENO) < 0
            {
                libc::write(
                    stderrPipe[1],
                    b"dup2 failed\n".as_ptr().cast(),
                    b"dup2 failed\n".len(),
                );
                libc::_exit(1);
            }
            for fd in stdoutPipe.iter().chain(stderrPipe.iter()) {
                libc::close(*fd);
            }
            let fail = |message: &[u8]| -> ! {
                libc::write(libc::STDERR_FILENO, message.as_ptr().cast(), message.len());
                libc::_exit(1);
            };
            let null = libc::open(b"/dev/null\0".as_ptr().cast(), libc::O_RDONLY);
            if null < 0 || libc::dup2(null, libc::STDIN_FILENO) < 0 {
                fail(b"stdin /dev/null failed\n");
            }
            if null > libc::STDERR_FILENO {
                libc::close(null);
            }
            // After dup2 so a refused identity drop is visible in collected stderr.
            if command.dropRootToShell && libc::geteuid() == 0 {
                dropRootToShellIdentity();
            }
            if libc::chdir(command.cwd.as_ptr()) != 0 {
                fail(b"chdir failed\n");
            }
            let mut argv = command
                .argv
                .iter()
                .map(|item| item.as_ptr())
                .collect::<Vec<_>>();
            argv.push(ptr::null());
            let mut envp = command
                .envp
                .iter()
                .map(|item| item.as_ptr())
                .collect::<Vec<_>>();
            envp.push(ptr::null());
            libc::execve(command.executable.as_ptr(), argv.as_ptr(), envp.as_ptr());
            fail(b"execve failed\n");
        }
        libc::close(stdoutPipe[1]);
        libc::close(stderrPipe[1]);
        for fd in [stdoutPipe[0], stderrPipe[0]] {
            if libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) < 0 {
                let _ = terminateAndroidPtyProcess(&AndroidPtyProcess::Local(pid, Vec::new()));
                libc::close(stdoutPipe[0]);
                libc::close(stderrPipe[0]);
                return Err(HostError::new("Could not mark Android exec pipes close-on-exec"));
            }
        }
        Ok((pid, stdoutPipe[0], stderrPipe[0]))
    }
}

#[cfg(target_os = "android")]
fn operitTermios() -> libc::termios {
    let mut termios = unsafe { std::mem::zeroed::<libc::termios>() };
    termios.c_iflag = libc::ICRNL | libc::IXON | libc::IXANY;
    termios.c_oflag = libc::OPOST | libc::ONLCR;
    termios.c_lflag = libc::ISIG
        | libc::ICANON
        | libc::ECHO
        | libc::ECHOE
        | libc::ECHOK
        | libc::ECHONL
        | libc::IEXTEN;
    termios.c_cflag = libc::CS8 | libc::CREAD;
    termios.c_cc[libc::VINTR] = b'C' - b'@';
    termios.c_cc[libc::VQUIT] = b'\\' - b'@';
    termios.c_cc[libc::VERASE] = 0x7f;
    termios.c_cc[libc::VKILL] = b'U' - b'@';
    termios.c_cc[libc::VEOF] = b'D' - b'@';
    termios.c_cc[libc::VSTOP] = b'S' - b'@';
    termios.c_cc[libc::VSUSP] = b'Z' - b'@';
    termios.c_cc[libc::VSTART] = b'Q' - b'@';
    termios.c_cc[libc::VMIN] = 1;
    termios.c_cc[libc::VTIME] = 0;
    termios
}


/// Completes partial writes and retries interrupts so PTY input is never truncated.
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
fn writePtyBytesWith(
    mut write: impl FnMut(&[u8]) -> std::io::Result<usize>,
    data: &[u8],
) -> std::io::Result<usize> {
    let mut written = 0;
    while written < data.len() {
        match write(&data[written..]) {
            Ok(0) => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::WriteZero,
                    "PTY write accepted no bytes",
                ));
            }
            Ok(count) => written += count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        }
    }
    Ok(written)
}

/// Writes complete PTY input with bounded waits for nonblocking backpressure.
fn writePtyFd(fd: RawFd, data: &[u8]) -> HostResult<usize> {
    #[cfg(not(target_os = "android"))]
    {
        let _ = (fd, data);
        return Err(HostError::new(
            "Android PTY is only available on Android target",
        ));
    }

    #[cfg(target_os = "android")]
    {
        let deadline = Instant::now() + Duration::from_secs(10);
        writePtyBytesWith(
            |remaining| loop {
                let count =
                    unsafe { libc::write(fd, remaining.as_ptr().cast(), remaining.len()) };
                if count >= 0 {
                    return Ok(count as usize);
                }
                let error = std::io::Error::last_os_error();
                if error.kind() != std::io::ErrorKind::WouldBlock {
                    return Err(error);
                }
                let remainingTime = deadline.saturating_duration_since(Instant::now());
                if remainingTime.is_zero() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "Android PTY input submission timed out",
                    ));
                }
                let mut descriptor = libc::pollfd { fd, events: libc::POLLOUT, revents: 0 };
                let ready = unsafe {
                    libc::poll(
                        &mut descriptor,
                        1,
                        remainingTime.as_millis().min(i32::MAX as u128) as i32,
                    )
                };
                if ready < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            },
            data,
        )
        .map_err(|error| {
            androidLogError(&format!("write failed fd={fd} bytes={}: {error}", data.len()));
            HostError::new(format!("Android PTY input failed: {error}"))
        })
    }
}

fn setPtyWindowSize(fd: RawFd, rows: u16, cols: u16) -> HostResult<()> {
    #[cfg(not(target_os = "android"))]
    {
        let _ = (fd, rows, cols);
        return Err(HostError::new(
            "Android PTY is only available on Android target",
        ));
    }

    #[cfg(target_os = "android")]
    {
        let mut winsize = libc::winsize {
            ws_row: rows,
            ws_col: cols,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        let result = unsafe { libc::ioctl(fd, libc::TIOCSWINSZ, &mut winsize) };
        if result != 0 {
            androidLogError(&format!(
                "ioctl TIOCSWINSZ failed fd={fd} rows={rows} cols={cols}"
            ));
            return Err(HostError::new("ioctl TIOCSWINSZ failed for Android PTY"));
        }
        Ok(())
    }
}

/// Polls locally owned children or the Shizuku-owned remote process.
fn pollPidExitCode(process: &mut AndroidPtyProcess) -> HostResult<Option<i32>> {
    let pid = match process {
        AndroidPtyProcess::Termux(control) => return control.pollExit(),
        AndroidPtyProcess::Shizuku(pid) => {
            let response = crate::terminal_privilege::call(
                serde_json::json!({"operation": "poll", "pid": pid}),
            )?;
            return match response.get("exitCode") {
                Some(serde_json::Value::Null) => Ok(None),
                Some(value) => value
                    .as_i64()
                    .and_then(|v| i32::try_from(v).ok())
                    .map(Some)
                    .ok_or_else(|| HostError::new("Invalid Shizuku terminal exit code")),
                None => Err(HostError::new("Missing Shizuku terminal exit code")),
            };
        }
        AndroidPtyProcess::Local(pid, _) => *pid,
    };
    #[cfg(not(target_os = "android"))]
    {
        let _ = pid;
        return Err(HostError::new(
            "Android PTY is only available on Android target",
        ));
    }

    #[cfg(target_os = "android")]
    {
        let mut status: libc::c_int = 0;
        let result = unsafe { libc::waitpid(pid, &mut status, libc::WNOHANG) };
        if result == 0 {
            return Ok(None);
        }
        if result < 0 {
            androidLogError(&format!("waitpid failed pid={pid}"));
            return Err(HostError::new("waitpid failed for Android PTY"));
        }
        if libc::WIFEXITED(status) {
            return Ok(Some(libc::WEXITSTATUS(status)));
        }
        if libc::WIFSIGNALED(status) {
            return Ok(Some(128 + libc::WTERMSIG(status)));
        }
        Ok(Some(-1))
    }
}

/// Parses one privileged launch request; every child must keep the shell identity.
#[cfg(target_os = "android")]
fn privilegedPtyCommand(request: &serde_json::Value) -> HostResult<AndroidPtyCommand> {
    use serde_json::Value;
    let strings = |key: &str| -> HostResult<Vec<CString>> {
        request
            .get(key)
            .and_then(Value::as_array)
            .ok_or_else(|| HostError::new(format!("Missing PTY {key}")))?
            .iter()
            .map(|v| {
                v.as_str()
                    .ok_or_else(|| HostError::new("Invalid PTY argument"))
                    .and_then(cstring)
            })
            .collect()
    };
    let argv = strings("argv")?;
    let executable = argv
        .first()
        .ok_or_else(|| HostError::new("Empty PTY argv"))?
        .clone();
    let cwd = request
        .get("cwd")
        .and_then(Value::as_str)
        .ok_or_else(|| HostError::new("Missing PTY cwd"))?;
    Ok(AndroidPtyCommand {
        executable,
        argv,
        envp: strings("env")?,
        cwd: cstring(cwd)?,
        shizuku: false,
        workspace: None,
        rootArguments: Vec::new(),
        dropRootToShell: true,
        workingDir: None,
        startupInput: None,
    })
}

/// Provides PTY primitives to the privileged Binder service without invoking the app runtime.
#[cfg(target_os = "android")]
pub fn androidPrivilegedPtyOperation(request: &str) -> HostResult<String> {
    use serde_json::{json, Value};
    let request: Value =
        serde_json::from_str(request).map_err(|e| HostError::new(e.to_string()))?;
    if request.get("operation").and_then(Value::as_str) != Some("start")
        && request.get("operation").and_then(Value::as_str) != Some("exec")
        && requiredPtyInteger(&request, "pid")? == 0
    {
        return Err(HostError::new("Android PTY PID must be positive"));
    }
    let response = match request.get("operation").and_then(Value::as_str) {
        Some("start") => {
            let command = privilegedPtyCommand(&request)?;
            let rows = u16::try_from(requiredPtyInteger(&request, "rows")?)
                .map_err(|e| HostError::new(e.to_string()))?;
            let cols = u16::try_from(requiredPtyInteger(&request, "cols")?)
                .map_err(|e| HostError::new(e.to_string()))?;
            let (pid, fd) = forkPtyExecve(&command, rows, cols)?;
            json!({"pid": pid, "fd": fd})
        }
        Some("exec") => {
            let command = privilegedPtyCommand(&request)?;
            let (pid, stdoutFd, stderrFd) = forkPipeExecve(&command)?;
            json!({"pid": pid, "stdoutFd": stdoutFd, "stderrFd": stderrFd})
        }
        Some("poll") => {
            json!({"exitCode": pollPidExitCode(&mut AndroidPtyProcess::Local(requiredPtyInteger(&request, "pid")?, Vec::new()))?})
        }
        Some("close") => {
            terminateAndroidPtyProcess(&AndroidPtyProcess::Local(requiredPtyInteger(
                &request, "pid",
            )?, Vec::new()))?;
            json!({})
        }
        Some("resize") => {
            let rows = u16::try_from(requiredPtyInteger(&request, "rows")?)
                .map_err(|e| HostError::new(e.to_string()))?;
            let cols = u16::try_from(requiredPtyInteger(&request, "cols")?)
                .map_err(|e| HostError::new(e.to_string()))?;
            setPtyWindowSize(requiredPtyInteger(&request, "fd")?, rows, cols)?;
            json!({})
        }
        _ => return Err(HostError::new("Unsupported privileged PTY operation")),
    };
    Ok(response.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Appends child diagnostics to the transport error reported by the PTY reader.
    #[test]
    fn pty_reader_error_preserves_startup_stderr() {
        let error = androidPtyReaderError(
            HostError::new("I/O error (os error 5)"),
            &"proot error: unknown option '--operit-document-fs'\n".bytes().collect(),
        );
        assert!(error.message.contains("I/O error (os error 5)"));
        assert!(error.message.contains("proot error: unknown option '--operit-document-fs'"));
    }

    /// Failed command completion removes the hidden executor mapping.
    #[test]
    fn failed_hidden_command_clears_executor_mapping() {
        let host = AndroidTerminalHost::new();
        host.lockState().unwrap().hiddenExecutorKeyToSessionId.insert("bash:test".into(), "session".into());
        let command = Box::new(CooperativeCommand {
            host: host.clone(),
            sessionId: "session".into(),
            command: "echo hello".to_string(),
            terminal: "bash".to_string(),
            terminalType: "bash".to_string(),
            commandEcho: "echo hello".to_string(),
            commandOutput: Arc::new(operit_host_api::TerminalCommand::TerminalCommandBuffer::new(16)),
            timeoutMs: 100,
            collected: Vec::new(),
            workingDir: None,
            writer: Arc::new(Mutex::new(-1)),
        });
        let error = operit_host_api::TerminalCommand::TerminalCommandExecution::finish(
            command,
            Err(HostError::new("Android PTY reached EOF or stopped: I/O error (os error 5)")),
            Ok(()),
        )
        .unwrap_err();

        assert_eq!(error.message, "Android PTY reached EOF or stopped: I/O error (os error 5)");
        assert!(host.lockState().unwrap().hiddenExecutorKeyToSessionId.is_empty());
    }

    /// Resolves custom host mount roots and descendants without matching sibling names.
    #[test]
    fn mounted_workspaces_use_the_declared_guest_directory() {
        let mounts = vec![
            TerminalMount { source: "/storage/emulated/0/项目 with spaces".into(), target: "/workspace".into() },
            TerminalMount { source: "/storage/emulated/0/项目 with spaces/nested".into(), target: "/nested".into() },
        ];
        for (host, guest) in [
            ("/storage/emulated/0/项目 with spaces", "/workspace"),
            ("/storage/emulated/0/项目 with spaces/src/main", "/workspace/src/main"),
            ("/storage/emulated/0/项目 with spaces/nested/output", "/nested/output"),
            ("/storage/emulated/0/项目 with spaces-other", "/storage/emulated/0/项目 with spaces-other"),
            ("/storage/emulated/0/Operit/workspaces/chat", "/storage/emulated/0/Operit/workspaces/chat"),
        ] {
            assert_eq!(androidMountedWorkingDirectory(host, &mounts), guest);
        }
    }

    #[test]
    fn chroot_working_directories_respect_host_and_workspace_namespaces() {
        let home = "/private/chroot-home";
        let workspaces = vec!["/storage/emulated/0/projects".to_string()];
        let mounts = [TerminalMount {
            source: "/storage/emulated/0/projects".into(),
            target: "/workspace".into(),
        }];
        assert_eq!(androidChrootGuestDirectory(
            "/storage/emulated/0/projects/app", home, &workspaces, &mounts, false,
        ), "/workspace/app");
        assert_eq!(androidChrootGuestDirectory(
            "/storage/emulated/0/projects/app", home, &workspaces, &mounts, true,
        ), "/workspace/app");
        assert_eq!(androidChrootGuestDirectory("/data/local/tmp", home, &[], &[], true),
            "/android-host/data/local/tmp");
        assert_eq!(androidChrootGuestDirectory("/data/local/tmp", home, &[], &[], false),
            "/data/local/tmp");
        assert_eq!(androidChrootGuestDirectory("/root/project", home, &[], &[], true),
            "/root/project");
    }

    /// Tool sessions must consult the Termux profile before opening the chat workspace.
    #[test]
    fn termux_tool_directory_respects_profile_mode() {
        let host = AndroidTerminalHost::new().withTermuxLauncher(Arc::new(|_| panic!("unexpected launch")));
        let configured = |mode: &str| host.configuredTerminal(&operit_host_api::TerminalProfile {
            id: "termux".into(), name: "Termux".into(), nameKey: None,
            terminal: TERMUX_TERMINAL.into(), terminalType: "bash".into(),
            options: [("directoryMode".into(), mode.into())].into(),
        }).unwrap();
        let directory = "/operitapp/workspaces/chat";
        let resolve = |path: &str| {
            assert_eq!(path, directory);
            Err(HostError::new("workspace inaccessible"))
        };
        assert_eq!(configured("home").resolveWorkspaceDirectory(
            TERMUX_TERMINAL, "bash", directory, true, &resolve,
        ).unwrap(), terminal_termux::HOME);
        assert_eq!(configured("workspace").resolveWorkspaceDirectory(
            TERMUX_TERMINAL, "bash", directory, true, &resolve,
        ).unwrap_err().message, "workspace inaccessible");
    }

    /// Applies mount translation after VFS resolution while retaining explicit guest paths.
    #[test]
    fn configured_terminal_resolves_vfs_workspaces_into_its_mounts() {
        let host = AndroidTerminalHost {
            profile: Some(operit_host_api::TerminalProfile {
                id: "project".into(), name: "Project".into(), nameKey: None,
                terminal: PROOT_TERMINAL.into(), terminalType: "bash".into(),
                options: [("mounts".into(), r#"[{"source":"/storage/emulated/0/项目 with spaces","target":"/workspace"}]"#.into())].into(),
            }),
            ..AndroidTerminalHost::default()
        };
        assert_eq!(host.resolveWorkingDirectory(
            PROOT_TERMINAL, "bash", "/operitapp/outputs/chat", &|path| {
                assert_eq!(path, "/operitapp/outputs/chat");
                Ok("/storage/emulated/0/项目 with spaces/outputs/chat".into())
            },
        ).unwrap(), "/workspace/outputs/chat");
        assert_eq!(host.resolveWorkingDirectory(
            PROOT_TERMINAL, "bash", "/virtual/linux/root", &|_| panic!("guest directory"),
        ).unwrap(), "/root");
    }

    fn document_resource() -> String {
        operit_host_api::FileSystemResource::FileSystemResource {
            backend: "android_documents".into(),
            root: "content://com.android.externalstorage.documents/tree/primary%3AProjects".into(),
            path: "项目 with spaces".into(),
        }.encode().unwrap()
    }

    /// Document mounts preserve the VFS namespace regardless of the provider's opaque root ID.
    #[test]
    fn document_working_directory_is_mounted_by_android_provider() {
        let resource = document_resource();
        let vfs = "/virtual/android/documents/id/项目 with spaces";
        let directory = mountAndroidWorkingDirectory(vfs, &resource, &|request| {
            assert_eq!(request["operation"], "mountTerminalDirectory");
            assert_eq!(request["path"], resource);
            assert_eq!(request["mountPoint"], vfs);
            Ok(serde_json::json!(vfs))
        }).unwrap();
        assert_eq!(directory, vfs);
        assert_eq!(AndroidTerminalHost::default().resolveWorkingDirectory(
            "proot", "bash", vfs, &|_| Ok(directory.clone()),
        ).unwrap(), vfs);
    }

    /// Native and explicit guest paths do not require resource registration.
    #[test]
    fn native_and_guest_directories_do_not_call_document_provider() {
        let reject = |_: serde_json::Value| panic!("provider must not receive native paths");
        assert_eq!(mountAndroidWorkingDirectory("/virtual/android/root/storage/work", "/storage/work", &reject).unwrap(),
            "/storage/work");
        assert_eq!(AndroidTerminalHost::default().resolveWorkingDirectory("proot", "bash", "/virtual/linux/root", &|_| {
            panic!("guest paths must not reach host resolver")
        }).unwrap(), "/root");
    }

    /// Mount failures remain errors and providers cannot substitute native paths for VFS addresses.
    #[test]
    fn document_mount_errors_and_invalid_provider_responses_are_rejected() {
        let resource = document_resource();
        let vfs = "/virtual/android/documents/id/项目 with spaces";
        assert!(mountAndroidWorkingDirectory(vfs, &resource, &|_| {
            Err(HostError::new("Document tree permission was revoked"))
        }).unwrap_err().message.contains("permission was revoked"));
        for value in [serde_json::Value::Null, serde_json::json!("relative/path"),
            serde_json::json!("/storage/project")] {
            assert!(mountAndroidWorkingDirectory(vfs, &resource, &|_| Ok(value.clone())).is_err());
        }
        let unsupported = resource.replace("android_documents", "other_backend");
        assert!(mountAndroidWorkingDirectory(vfs, &unsupported, &|_| panic!("unsupported backend")).is_err());
    }

    /// Builds production shell argv without requiring an Android runtime or device.
    fn system_shell(
        transport: crate::terminal_privilege::ShellTransport,
        directory: &str,
    ) -> AndroidPtyCommand {
        buildAndroidSystemShellProcess(
            None,
            true,
            transport,
            None,
            directory,
            Path::new("/private/runtime"),
            Path::new("/data/user/0/app.operit/files"),
            Path::new("/private/tmp"),
            Path::new("/private/lib"),
            "/system/bin",
        )
        .unwrap()
    }

    #[test]
    fn native_bash_profiles_stay_in_android_and_validate_extension_choice() {
        let mut profile = operit_host_api::TerminalProfile {
            id: "native_bash".into(), name: "Android Bash".into(), nameKey: None,
            terminal: ANDROID_SYSTEM_TERMINAL.into(), terminalType: "bash".into(),
            options: BTreeMap::from([(MT_EXTENSION.into(), "off".into())]),
        };
        let base = AndroidTerminalHost::new();
        let entries = base.terminalProfileSupport().unwrap();
        let support = entries.iter().find(|s| s.terminal == ANDROID_SYSTEM_TERMINAL && s.terminalType == "bash").unwrap();
        assert_eq!(support.fields, [MT_EXTENSION]);
        assert_eq!(support.fieldChoices.as_ref().unwrap()[MT_EXTENSION], ["off"]);
        let host = base.configuredTerminal(&profile).unwrap();
        assert_eq!(host.terminalInfo().unwrap().terminalType, "bash");
        assert_eq!(host.resolveWorkingDirectory(ANDROID_SYSTEM_TERMINAL, "bash", "/virtual/linux/root",
            &|_| Ok("/android/path".into())).unwrap(), "/android/path");
        assert!(!nativeBashUsesMt(&profile).unwrap());
        profile.options.insert(MT_EXTENSION.into(), "on".into());
        assert!(nativeBashUsesMt(&profile).unwrap());
        profile.options.insert(MT_EXTENSION.into(), "/tmp/other".into());
        assert!(base.configuredTerminal(&profile).is_err());
        assert_eq!(base.terminalInfo().unwrap().terminal, PROOT_TERMINAL);
    }

    #[test]
    fn native_bash_uses_live_permission_mode_and_best_authorized_transport() {
        use crate::terminal_privilege::{ShellPrivileges, ShellTransport};
        use std::sync::atomic::{AtomicBool, Ordering};
        let setting = Arc::new(AtomicBool::new(false));
        let read = setting.clone();
        let host = AndroidTerminalHost::new().withManualBashAccess(Arc::new(move || read.load(Ordering::Relaxed)));
        assert!(!host.manualFullAccess(ANDROID_SYSTEM_TERMINAL, "bash"));
        setting.store(true, Ordering::Relaxed);
        assert!(host.manualFullAccess(ANDROID_SYSTEM_TERMINAL, "bash"));
        assert!(!host.manualFullAccess(CHROOT_TERMINAL, "bash"));
        assert_eq!(androidShellTransport(true, false, || panic!("no privilege query")).unwrap(), ShellTransport::App);
        for (root, authorized, expected) in [
            (true, true, ShellTransport::Root(vec!["su".into()])),
            (false, true, ShellTransport::Shizuku),
            (false, false, ShellTransport::App),
        ] {
            let actual = androidShellTransport(true, true, || Ok(ShellPrivileges {
                root_su_arguments: root.then(|| vec!["su".into()]), shizuku_authorized: authorized,
            })).unwrap();
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn privileged_native_bash_keeps_the_profile_and_maps_only_the_implicit_home() {
        use crate::terminal_privilege::ShellTransport;
        let launch = |transport, directory: &str| {
            let base = if transport == ShellTransport::Shizuku { "/data/local/tmp/shell" } else { "/app" };
            let bash = NativeBash {
                executable: Path::new(base).join("bin/bash"), home: Path::new(base).join("home"),
                mtPrefix: Some(Path::new(base).join("mtermex")),
            };
            buildAndroidSystemShellProcess(None, true, transport, Some(&bash), directory,
                Path::new("/app/runtime"), Path::new("/app"), Path::new("/app/tmp"), Path::new("/native"), "/system/bin").unwrap()
        };
        let root = launch(ShellTransport::Root(vec!["su".into()]), "/data");
        let text = root.argv.last().unwrap().to_str().unwrap().replace('\\', "/");
        assert!(text.contains("/system/bin/id -u") && text.contains("exec '/app/bin/bash'"));
        assert_eq!(root.rootArguments, ["su"]);
        let shell = launch(ShellTransport::Shizuku, "/app/android-bash/home");
        assert!(shell.shizuku && shell.workspace.is_none());
        assert_eq!(shell.workingDir.as_deref().map(Path::new), Some(Path::new("/data/local/tmp/shell/home")));
        let text = shell.argv[2].to_str().unwrap().replace('\\', "/");
        assert!(text.contains("PROMPT_COMMAND=") && text.contains("exec '/data/local/tmp/shell/bin/bash'"));
        assert!(text.contains("LD_LIBRARY_PATH=/data/local/tmp/shell/mtermex/lib:/native"));
        assert!(!text.contains("/app/"));
        let mounted = launch(ShellTransport::Shizuku, "/app/workspaces/chat");
        assert!(mounted.workspace.is_some());
        assert!(mounted.argv[2].to_str().unwrap().replace('\\', "/").contains("/native/liboperit_proot.so"));
    }

    #[test]
    fn native_bash_launch_keeps_mt_scoped_and_script_literal() {
        let launch = |mt: bool, script: Option<&str>| {
            let bash = NativeBash { executable: "/runtime/bash".into(), home: "/app/home".into(),
                mtPrefix: mt.then(|| "/cache/mt".into()) };
            buildAndroidSystemShellProcess(script, script.is_none(), crate::terminal_privilege::ShellTransport::App,
                Some(&bash), "/sdcard/My project", Path::new("/runtime"), Path::new("/app"),
                Path::new("/tmp"), Path::new("/native"), "/system/bin").unwrap()
        };
        let interactive = launch(false, None);
        let text = interactive.argv[2].to_str().unwrap();
        assert!(text.contains("PROMPT_COMMAND=") && text.contains("OperitPrompt="));
        assert!(!text.contains("/cache/mt") && !text.contains("proot"));
        assert!(text.ends_with("cd '/sdcard/My project' || exit; exec '/runtime/bash' '--noprofile' '-i'"));
        assert!(interactive.startupInput.is_none());
        let script = "printf '%s' \"$HOME\"";
        let task = launch(true, Some(script));
        let text = task.argv[2].to_str().unwrap();
        assert!(text.contains("PATH=/cache/mt/bin:/runtime:/app/home/bin:/system/bin"));
        assert!(text.contains("LD_LIBRARY_PATH=/cache/mt/lib:/native:/runtime"));
        assert!(text.ends_with(&format!("'-c' {}", quoteAndroidShellArgument(script))));
        assert!(!text.contains("PROMPT_COMMAND=") && !task.shizuku && task.rootArguments.is_empty());
    }

    /// A Root session launches su once and verifies its identity before accepting commands.
    #[test]
    fn root_system_shell_uses_verified_su_and_persistent_prompt() {
        let command = system_shell(
            crate::terminal_privilege::ShellTransport::Root(vec![
                "/custom path/su".into(),
                "--flag".into(),
            ]),
            "/data/user/0/app.operit/files",
        );
        let argv = command
            .argv
            .iter()
            .map(|s| s.to_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            &argv[..7],
            &[
                "/system/bin/sh",
                "-c",
                "exec \"$@\"",
                "operit-root-shell",
                "/custom path/su",
                "--flag",
                "-c"
            ]
        );
        assert!(argv[7].starts_with("[ \"$(/system/bin/id -u)\" = 0 ] || exit 126;"));
        assert!(argv[7].ends_with("exec /system/bin/sh -i"));
        assert!(command.startupInput.as_ref().unwrap().contains("OperitPrompt="));
        assert!(!command.shizuku);
    }

    /// The VFS path and the actual shell cwd must agree even with Shizuku authorized.
    #[test]
    fn shizuku_mounts_private_workspace_and_keeps_shared_paths_native() {
        let host = AndroidTerminalHost::default();
        use crate::terminal_privilege::ShellTransport;
        for (vfs, directory) in [
            ("/operitapp/workspaces/project", "/data/user/0/app.operit/files/workspaces/project"),
            ("/operitapp/workspaces/my project", "/data/user/0/app.operit/files/workspaces/my project"),
            ("/operitapp/outputs/chat", "/data/data/app.operit/files/runtime/identities/identity-test/data/chat_outputs/chat"),
        ] {
            let resolved = host.resolveWorkingDirectory(
                ANDROID_SYSTEM_TERMINAL, "shell", vfs,
                &|_| Ok(directory.into()),
            ).unwrap();
            let command = system_shell(ShellTransport::Shizuku, &resolved);
            assert!(command.shizuku);
            assert_eq!(command.cwd.to_str().unwrap(), "/");
            assert_eq!(command.workingDir.as_deref(), Some(directory));
            let script = command.argv[2].to_str().unwrap().replace('\\', "/");
            let endpoint = command.workspace.as_ref().unwrap();
            assert!(script.contains(&format!("exec '/private/lib/liboperit_proot.so' '--operit-document-fs={endpoint}'")));
            assert!(script.contains(&format!(r#"'-w' '/' '/system/bin/sh' '-c' 'cd "$1" || exit 1; shift; exec "$@"' 'operit-workspace' '{directory}' '/system/bin/sh' '-i'"#)));
            assert!(script.contains("PROOT_LOADER=/private/lib/liboperit_loader.so"));
        }
        for directory in [
            "/sdcard/custom",
            "/data/data/app.operit-other/files/workspaces/project",
            "/data/user/10/app.operit/files/workspaces/project",
        ] {
            let command = system_shell(ShellTransport::Shizuku, directory);
            assert!(command.shizuku);
            assert_eq!(command.cwd.to_str().unwrap(), "/");
            assert_eq!(command.workingDir.as_deref(), Some(directory));
            assert!(command.workspace.is_none());
            for value in command.envp {
                assert!(!value.to_str().unwrap().contains("/private/"));
            }
        }
    }

    /// Literal paths cannot inject commands and the app shell keeps its original private directory.
    #[test]
    fn app_system_shell_preserves_directory_and_quotes_literals() {
        let directory = "/data/user/0/app.operit/files/a'b; touch bad";
        let command = system_shell(crate::terminal_privilege::ShellTransport::App, directory);
        assert!(!command.shizuku);
        assert_eq!(command.workingDir.as_deref(), Some(directory));
        assert!(command.argv[2]
            .to_str()
            .unwrap()
            .contains("cd '/data/user/0/app.operit/files/a'\\''b; touch bad' || exit;"));
        assert_eq!(command.argv[0].to_str().unwrap(), "/system/bin/sh");
        assert_eq!(quoteAndroidShellArgument("$(id)"), "'$(id)'");
    }

    /// Resolves proot guest paths without invoking the Android host VFS mapper.
    #[test]
    fn manual_proot_directory_uses_guest_namespace() {
        let host = AndroidTerminalHost::new();
        let resolveHost = |_: &str| Err(HostError::new("/virtual/linux is not mounted"));
        assert_eq!(
            host.resolveWorkingDirectory("proot", "bash", "/virtual/linux/root", &resolveHost)
                .unwrap(),
            "/root",
        );
    }

    /// Leaves Android system-shell mount errors intact instead of selecting proot.
    #[test]
    fn manual_system_shell_preserves_host_mount_failure() {
        let host = AndroidTerminalHost::new();
        let resolveHost = |_: &str| Err(HostError::new("/virtual/linux is not mounted"));
        assert_eq!(
            host.resolveWorkingDirectory(
                "android-system",
                "shell",
                "/virtual/linux/root",
                &resolveHost
            )
            .unwrap_err()
            .message,
            "/virtual/linux is not mounted",
        );
    }

    /// Retains the actual proot startup failure in the returned terminal error.
    #[test]
    fn startup_errors_include_process_output() {
        let error = androidPtyStartupError(b"proot: execve(/bin/bash): Permission denied\r\n");
        assert_eq!(
            error.message,
            "Timed out waiting for Android terminal prompt\nStartup output:\nproot: execve(/bin/bash): Permission denied",
        );
    }

    /// Ensures the native system shell and proot Bash have distinct implementation identities.
    #[test]
    fn interpreter_types_select_exact_android_implementations() {
        assert_eq!(
            androidTerminalName("shell").unwrap(),
            ANDROID_SYSTEM_TERMINAL
        );
        assert_eq!(androidTerminalName("bash").unwrap(), PROOT_TERMINAL);
        assert_ne!(sessionKey("shell", "chat"), sessionKey("bash", "chat"));
    }

    /// Rejects an unsupported explicit interpreter before creating any PTY or accessing runtime paths.
    #[test]
    fn typed_session_rejects_unsupported_interpreter() {
        let host = AndroidTerminalHost::new();
        let error = host
            .createOrGetTypedSession("chat", "powershell")
            .unwrap_err();
        assert_eq!(
            error.message,
            "Unsupported Android terminal type: powershell"
        );
        assert!(host.lockState().unwrap().ptySessions.is_empty());
    }

    /// Rejects an empty explicit interpreter instead of creating the default proot session.
    #[test]
    fn typed_session_rejects_empty_interpreter() {
        let host = AndroidTerminalHost::new();
        let error = host.createOrGetTypedSession("chat", " ").unwrap_err();
        assert_eq!(error.message, "type parameter is required");
        assert!(host.lockState().unwrap().ptySessions.is_empty());
    }

    /// A short write must not truncate the command: the remainder is submitted in order.
    #[test]
    fn pty_write_completes_partial_writes() {
        let data = b"printf '%s\\n' '327429f1'\r";
        let mut submitted = Vec::new();
        let written = writePtyBytesWith(
            |remaining| {
                let count = remaining.len().min(3);
                submitted.extend_from_slice(&remaining[..count]);
                Ok(count)
            },
            data,
        )
        .unwrap();
        assert_eq!(written, data.len());
        assert_eq!(submitted, data);
    }

    /// An interrupted write is retried instead of failing or dropping the command.
    #[test]
    fn pty_write_retries_interrupted_writes() {
        let data = b"echo '5c8a733d'\r";
        let mut calls = 0;
        let mut submitted = Vec::new();
        let written = writePtyBytesWith(
            |remaining| {
                calls += 1;
                if calls <= 2 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::Interrupted,
                        "EINTR",
                    ));
                }
                let count = remaining.len().min(4);
                submitted.extend_from_slice(&remaining[..count]);
                Ok(count)
            },
            data,
        )
        .unwrap();
        assert_eq!(written, data.len());
        assert_eq!(submitted, data);
    }

    /// Zero progress and hard failures surface as errors; empty input never writes.
    #[test]
    fn pty_write_rejects_zero_progress_and_hard_errors() {
        let zero = writePtyBytesWith(|_| Ok(0), b"x").unwrap_err();
        assert_eq!(zero.kind(), std::io::ErrorKind::WriteZero);
        let broken = writePtyBytesWith(
            |_| Err(std::io::Error::new(std::io::ErrorKind::BrokenPipe, "EPIPE")),
            b"x",
        )
        .unwrap_err();
        assert_eq!(broken.kind(), std::io::ErrorKind::BrokenPipe);
        assert_eq!(writePtyBytesWith(|_| panic!("empty input must not write"), b"").unwrap(), 0);
    }

    /// proot guests share the leader's group; the kill set must cover the group.
    #[test]
    fn session_kill_targets_cover_the_leader_group() {
        let records = vec![
            ProcRecord { pid: 100, pgrp: 100, tracer_pid: 0 },
            ProcRecord { pid: 101, pgrp: 100, tracer_pid: 100 },
            ProcRecord { pid: 102, pgrp: 100, tracer_pid: 100 },
            ProcRecord { pid: 900, pgrp: 900, tracer_pid: 0 },
        ];
        let (groups, pids) = sessionKillTargets(100, 9999, &records);
        // Group 100 is led by the session leader itself, so it is safe.
        assert_eq!(groups, vec![100]);
        assert_eq!(pids, vec![100, 101, 102]);
        // An unrelated session must never be signalled.
        assert!(!pids.contains(&900));
        assert!(!groups.contains(&900));
    }

    /// A tracee that moved into its own group is killed by pid; its group is
    /// signalled only because the tracee itself leads that group.
    #[test]
    fn session_kill_targets_follow_tracees_that_left_the_group() {
        let records = vec![
            ProcRecord { pid: 100, pgrp: 100, tracer_pid: 0 },
            ProcRecord { pid: 777, pgrp: 777, tracer_pid: 100 },
        ];
        let (groups, pids) = sessionKillTargets(100, 9999, &records);
        assert_eq!(groups, vec![100, 777]);
        assert_eq!(pids, vec![100, 777]);
    }

    /// proot remaps guest group ids onto the caller's group. A tracee reporting
    /// a foreign group must be killed by pid only, never by that group.
    #[test]
    fn session_kill_targets_never_signal_a_foreign_group() {
        let records = vec![
            ProcRecord { pid: 100, pgrp: 100, tracer_pid: 0 },
            // Guest claims group 4805, which belongs to an unrelated live shell.
            ProcRecord { pid: 101, pgrp: 4805, tracer_pid: 100 },
            ProcRecord { pid: 4805, pgrp: 4805, tracer_pid: 0 },
            ProcRecord { pid: 4806, pgrp: 4805, tracer_pid: 4805 },
        ];
        let (groups, pids) = sessionKillTargets(100, 9999, &records);
        assert_eq!(groups, vec![100]);
        assert_eq!(pids, vec![100, 101]);
        assert!(!groups.contains(&4805));
        assert!(!pids.contains(&4805));
        assert!(!pids.contains(&4806));
    }

    /// A leader missing from the snapshot still yields its own pid, never a guess.
    #[test]
    fn session_kill_targets_without_leader_record_signal_only_the_leader() {
        let records = vec![ProcRecord { pid: 500, pgrp: 500, tracer_pid: 42 }];
        let (groups, pids) = sessionKillTargets(100, 9999, &records);
        assert!(groups.is_empty());
        assert_eq!(pids, vec![100]);
    }

    /// `comm` may contain spaces and parentheses; pgrp must still parse.
    #[test]
    fn proc_stat_parses_comm_with_spaces_and_parens() {
        let stat = "123 (bash (weird) name) S 1 123 123 0 -1 4194560 0 0 0 0 0 0 0 0 20 0 1 0 100 0 0";
        let record = parseProcStat(123, stat).unwrap();
        assert_eq!(record.pid, 123);
        assert_eq!(record.pgrp, 123);
        assert!(parseProcStat(1, "garbage").is_none());
    }

    /// TracerPid is read from status; absent or malformed means untraced.
    #[test]
    fn tracer_pid_parses_status_and_defaults_to_zero() {
        let status = "Name:\tbash\nPPid:\t100\nTracerPid:\t100\nUid:\t0";
        assert_eq!(parseTracerPid(status), 100);
        assert_eq!(parseTracerPid("PPid:\t1\n"), 0);
        assert_eq!(parseTracerPid("TracerPid:\tnope\n"), 0);
    }

    /// The app's own group is protected even if a target has the same group ID.
    #[test]
    fn session_kill_targets_never_signal_the_callers_group() {
        let records = vec![ProcRecord { pid: 100, pgrp: 100, tracer_pid: 0 }];
        assert_eq!(sessionKillTargets(100, 100, &records), (vec![], vec![100]));
    }

    /// Tracees receive their signal before group signalling can kill the tracer.
    #[test]
    fn session_kill_signals_leave_the_tracer_until_last() {
        assert_eq!(sessionKillSignals(100, &[100, 777], &[100, 101, 777]),
            vec![101, 777, -100, -777, 100]);
    }

}
