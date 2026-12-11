use operit_link::CoreBuffer;
use arc_swap::ArcSwap;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex, OnceLock};

use operit_host_api::TerminalProfiles::{
    TerminalDistribution, TerminalDistributionStorage, TerminalInstallProgressCallback, TerminalProfileSettings,
    TerminalProfileSupport,
};
use operit_host_api::{HostRuntimeTaskSchedulerHost, TerminalHost, TerminalSessionListEntry};
use operit_store::{
    CoreNodeIdentityStore::CoreNodeIdentityStore,
    PreferencesDataStore::{mutableStateFlow, MutableStateFlow, StateFlow},
    RuntimeStorePaths::RuntimeStorePaths,
};
use serde::{Deserialize, Serialize};

use operit_host_api::HostManager::HostManager;
use operit_util::stream::HotStream::MutableSharedStreamImpl;
use operit_util::stream::Stream::{CollectFuture, Stream};
use operit_vfs::VfsPath;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
/// Published terminal session metadata for UI session lists.
pub struct RuntimeTerminalSessionInfo {
    pub sessionId: String,
    pub sessionName: String,
    pub platform: String,
    pub terminal: String,
    pub terminalType: String,
    pub sessionKind: String,
    pub workingDir: String,
    pub commandRunning: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
/// Current terminal screen snapshot returned by the host.
pub struct RuntimeTerminalScreen {
    pub sessionId: String,
    pub platform: String,
    pub terminal: String,
    pub terminalType: String,
    pub rows: i32,
    pub cols: i32,
    pub content: String,
    pub commandRunning: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
/// Describes one terminal type that may be created by the active host.
pub struct RuntimeTerminalTypeInfo {
    pub terminal: String,
    pub terminalType: String,
    pub available: bool,
    pub description: String,
    #[serde(default)]
    pub nameKey: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
/// Describes all terminal types exposed by the active host.
pub struct RuntimeTerminalInfo {
    pub platform: String,
    pub terminal: String,
    pub terminalType: String,
    pub types: Vec<RuntimeTerminalTypeInfo>,
}

/// A bounded installation job that can be observed after reconnecting to the Core.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeTerminalInstall {
    pub installId: String,
    pub distributionId: String,
    pub name: String,
    pub state: String,
    pub downloadedBytes: u64,
    pub totalBytes: u64,
    pub profileId: Option<String>,
    pub error: Option<String>,
}

struct TerminalInstallJob {
    host: std::sync::Weak<dyn TerminalHost>,
    control: operit_host_api::HttpDownloadControl,
    snapshot: RuntimeTerminalInstall,
}

static TERMINAL_INSTALL_JOBS: OnceLock<Mutex<Vec<TerminalInstallJob>>> = OnceLock::new();

/// Returns the bounded host-owned installation registry shared by service handles.
fn terminal_install_jobs() -> &'static Mutex<Vec<TerminalInstallJob>> {
    TERMINAL_INSTALL_JOBS.get_or_init(|| Mutex::new(Vec::new()))
}

impl TerminalInstallJob {
    /// Reports whether this attempt has released its installation resources.
    fn isFinished(&self) -> bool {
        matches!(
            self.snapshot.state.as_str(),
            "completed" | "failed" | "cancelled"
        )
    }
}

/// Facade over host terminal APIs and shared terminal output streams.
#[derive(Clone)]
pub struct RuntimeTerminalService {
    terminalHost: Arc<dyn TerminalHost>,
    context: HostManager,
}

#[derive(Clone, Debug)]
/// Stream wrapper exposing PTY output to Kotlin-style collectors.
pub struct RuntimeTerminalPtyOutputStream {
    upstream: MutableSharedStreamImpl<CoreBuffer>,
    command: Option<Arc<str>>,
}

impl Stream for RuntimeTerminalPtyOutputStream {
    type Item = CoreBuffer;

    /// Collects PTY output asynchronously until the host closes the stream.
    fn collect<'a>(&'a mut self, collector: &'a mut dyn FnMut(Self::Item)) -> CollectFuture<'a> {
        Box::pin(async move {
            if let Some(command) = &self.command {
                collector(CoreBuffer(format!("[command]\r\n{}\r\n\r\n", command.replace("\r\n", "\n").replace('\n', "\r\n")).into_bytes().into()));
            }
            self.upstream.collect(collector).await;
        })
    }
}

static TERMINAL_PTY_OUTPUT_STREAMS: OnceLock<ArcSwap<HashMap<String, RuntimeTerminalPtyOutputStream>>> =
    OnceLock::new();
static TERMINAL_SESSIONS_FLOW: OnceLock<MutableStateFlow<Vec<RuntimeTerminalSessionInfo>>> =
    OnceLock::new();

/// Returns lock-free snapshots so output reads cannot wait for session registration or teardown.
fn terminal_pty_output_streams() -> &'static ArcSwap<HashMap<String, RuntimeTerminalPtyOutputStream>> {
    TERMINAL_PTY_OUTPUT_STREAMS.get_or_init(|| ArcSwap::from_pointee(HashMap::new()))
}

fn terminal_sessions_flow() -> &'static MutableStateFlow<Vec<RuntimeTerminalSessionInfo>> {
    TERMINAL_SESSIONS_FLOW.get_or_init(|| mutableStateFlow(Vec::new()))
}

fn runtime_terminal_session_info(session: TerminalSessionListEntry) -> RuntimeTerminalSessionInfo {
    RuntimeTerminalSessionInfo {
        sessionId: session.sessionId,
        sessionName: session.sessionName,
        platform: session.platform,
        terminal: session.terminal,
        terminalType: session.terminalType,
        sessionKind: session.sessionKind,
        workingDir: session.workingDir,
        commandRunning: session.commandRunning,
    }
}

/// Lists live PTY processes without counting retained completion records as active sessions.
fn load_terminal_sessions(
    terminalHost: &dyn TerminalHost,
) -> Result<Vec<RuntimeTerminalSessionInfo>, String> {
    let sessions = terminalHost
        .listSessions()
        .map_err(|error| error.message)?;
    let mut active = Vec::with_capacity(sessions.len());
    for session in sessions {
        let exitCode = terminalHost
            .pollPtyExitCode(&session.sessionId)
            .map_err(|error| error.message)?;
        if exitCode.is_none() {
            active.push(runtime_terminal_session_info(session));
        }
    }
    Ok(active)
}

fn publish_terminal_sessions(
    terminalHost: &dyn TerminalHost,
) -> Result<Vec<RuntimeTerminalSessionInfo>, String> {
    let sessions = load_terminal_sessions(terminalHost)?;
    terminal_sessions_flow().set_value(sessions.clone());
    Ok(sessions)
}

/// Publishes the current terminal session snapshot for non-service terminal callers.
pub fn publish_terminal_sessions_for_host(
    terminalHost: &dyn TerminalHost,
) -> Result<Vec<RuntimeTerminalSessionInfo>, String> {
    publish_terminal_sessions(terminalHost)
}

/// Releases the presentation stream only after the session owner has closed the host.
pub(crate) fn close_terminal_pty_output_stream(sessionId: &str) {
    let previous = terminal_pty_output_streams().rcu(|streams| {
        let mut streams = HashMap::clone(streams);
        streams.remove(sessionId);
        streams
    });
    if let Some(entry) = previous.get(sessionId) {
        entry.upstream.close();
    }
}

/// Registers command output before publishing a session, with the observer as its sole reader.
pub(crate) fn register_terminal_command_output(sessionId: &str, command: &str) {
    let entry = RuntimeTerminalPtyOutputStream { upstream: MutableSharedStreamImpl::new(512), command: Some(command.into()) };
    terminal_pty_output_streams().rcu(|streams| {
        let mut streams = HashMap::clone(streams);
        streams.insert(sessionId.into(), entry.clone());
        streams
    });
}

/// Fans out the observer's original bytes without consuming another host output channel.
pub(crate) fn publish_terminal_command_output(sessionId: &str, bytes: &[u8]) {
    if bytes.is_empty() { return; }
    let entry = terminal_pty_output_streams().load()
        .get(sessionId).filter(|entry| entry.command.is_some()).cloned();
    if let Some(entry) = entry {
        entry.upstream.emit(CoreBuffer(bytes.to_vec().into()));
    }
}

fn start_terminal_pty_output_reader(
    terminalHost: Arc<dyn TerminalHost>,
    taskScheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    sessionId: String,
    stream: MutableSharedStreamImpl<CoreBuffer>,
) {
    taskScheduler
        .scheduleHostRuntimeAsyncTask(
            "operit-terminal-pty-output",
            Box::new(move || {
                Box::pin(async move {
                    loop {
                        match terminalHost.nextPtySessionOutput(&sessionId).await {
                            Ok(Some(data)) => stream.emit(CoreBuffer(data.into())),
                            Ok(None) | Err(_) => break,
                        }
                    }
                    // The host drains its final bytes before producing EOF.
                    let _ = publish_terminal_sessions(terminalHost.as_ref());
                    close_terminal_pty_output_stream(&sessionId);
                })
            }),
        )
        .expect("terminal PTY output task must be scheduled");
}

impl RuntimeTerminalService {
    #[allow(non_snake_case)]
    /// Creates a terminal service from application host context.
    pub fn getInstance(context: &HostManager) -> Self {
        Self {
            terminalHost: context
                .terminalHost
                .clone()
                .expect("TerminalHost must be configured for RuntimeTerminalService"),
            context: context.clone(),
        }
    }

    #[allow(non_snake_case)]
    /// Lists terminal sessions currently known by the host.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn listTerminalSessions(
        &self,
        targetNodeId: Option<String>,
    ) -> Result<Vec<RuntimeTerminalSessionInfo>, String> {
        let _ = targetNodeId;
        publish_terminal_sessions(self.terminalHost.as_ref())
    }

    #[allow(non_snake_case)]
    /// Returns a state flow of published terminal sessions.
    pub fn terminalSessionsFlow(
        &self,
    ) -> Result<StateFlow<Vec<RuntimeTerminalSessionInfo>>, String> {
        publish_terminal_sessions(self.terminalHost.as_ref())?;
        Ok(terminal_sessions_flow().asStateFlow())
    }

    #[allow(non_snake_case)]
    /// Returns the host-declared terminal type for manual PTY creation.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn defaultTerminalType(&self, targetNodeId: Option<String>) -> Result<String, String> {
        let _ = targetNodeId;
        self.terminalHost
            .terminalInfo()
            .map(|info| info.terminalType)
            .map_err(|error| error.message)
    }

    #[allow(non_snake_case)]
    /// Returns every terminal type that the active host exposes to users.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn terminalInfo(
        &self,
        targetNodeId: Option<String>,
    ) -> Result<RuntimeTerminalInfo, String> {
        let _ = targetNodeId;
        let info = self
            .terminalHost
            .terminalInfo()
            .map_err(|error| error.message)?;
        let settings = self
            .terminalHost
            .terminalProfileSettings()
            .map_err(|error| error.message)?;
        let selected = settings
            .profiles
            .iter()
            .find(|profile| profile.id == settings.defaultProfileId)
            .ok_or_else(|| "Default terminal profile is missing".to_string())?;
        Ok(RuntimeTerminalInfo {
            platform: info.platform,
            terminal: format!("profile:{}", selected.id),
            terminalType: selected.terminalType.clone(),
            types: settings
                .profiles
                .into_iter()
                .map(|profile| {
                    let available = !profile.options.is_empty()
                        || info.types.iter().any(|entry| {
                            entry.terminal == profile.terminal
                                && entry.terminalType == profile.terminalType
                                && entry.available
                        });
                    RuntimeTerminalTypeInfo {
                        terminal: format!("profile:{}", profile.id),
                        terminalType: profile.terminalType,
                        available,
                        description: profile.name,
                        nameKey: profile.nameKey,
                    }
                })
                .collect(),
        })
    }

    /// Reads terminal profiles owned by the active Core device.
    pub fn terminalProfileSettings(&self) -> Result<TerminalProfileSettings, String> {
        self.terminalHost
            .terminalProfileSettings()
            .map_err(|error| error.message)
    }

    /// Lists editable fields registered by each platform terminal implementation.
    pub fn terminalProfileSupport(&self) -> Result<Vec<TerminalProfileSupport>, String> {
        self.terminalHost
            .terminalProfileSupport()
            .map_err(|error| error.message)
    }

    /// Persists an explicitly selected default and custom launch configurations for new sessions.
    pub fn saveTerminalProfileSettings(
        &self,
        settings: TerminalProfileSettings,
    ) -> Result<TerminalProfileSettings, String> {
        self.terminalHost
            .saveTerminalProfileSettings(settings)
            .map_err(|error| error.message)?;
        self.terminalHost
            .terminalProfileSettings()
            .map_err(|error| error.message)
    }

    /// Lists downloadable distributions supported by the connected Core host.
    pub fn terminalDistributions(&self) -> Result<Vec<TerminalDistribution>, String> {
        self.terminalHost
            .terminalDistributions()
            .map_err(|error| error.message)
    }

    /// Runs filesystem scans and deletion outside the proxy and UI request locks.
    fn distributionStorageTask<T: Send + 'static>(
        &self,
        name: &'static str,
        operation: impl FnOnce(Arc<dyn TerminalHost>) -> operit_host_api::HostResult<T> + Send + 'static,
    ) -> impl Future<Output = Result<T, String>> + 'static {
        let host = self.terminalHost.clone();
        let scheduler = self.context.hostRuntimeTaskSchedulerHost.clone();
        async move {
            let scheduler = scheduler.ok_or("Terminal storage requires a host task scheduler")?;
            let (send, receive) = tokio::sync::oneshot::channel();
            scheduler.scheduleHostRuntimeTask(name, Box::new(move || {
                let _ = send.send(operation(host).map_err(|error| error.message));
            })).map_err(|error| error.message)?;
            receive.await.map_err(|_| "Terminal storage worker stopped".to_string())?
        }
    }

    /// Lists installed and orphaned Linux filesystems with retained download byte counts.
    pub fn terminalDistributionStorage(&self) -> impl Future<Output = Result<Option<TerminalDistributionStorage>, String>> + 'static {
        self.distributionStorageTask("terminal-distribution-storage", |host| host.terminalDistributionStorage())
    }

    /// Removes a selected managed instance after host-owned reference and session checks.
    pub fn removeTerminalDistribution(&self, instanceId: String) -> impl Future<Output = Result<(), String>> + 'static {
        self.distributionStorageTask("remove-terminal-distribution", move |host| host.removeTerminalDistribution(&instanceId))
    }

    /// Clears resumable archive bytes without removing installed systems.
    pub fn clearTerminalDistributionCache(&self) -> impl Future<Output = Result<(), String>> + 'static {
        self.distributionStorageTask("clear-terminal-distribution-cache", |host| host.clearTerminalDistributionCache())
    }

    /// Opens the Core device's file manager at the exact managed instance.
    pub fn openTerminalDistributionDirectory(&self, instanceId: String) -> impl Future<Output = Result<(), String>> + 'static {
        self.distributionStorageTask("open-terminal-distribution-directory", move |host| host.openTerminalDistributionDirectory(&instanceId))
    }

    /// Starts a cancellable installation on the host pool and immediately returns its progress handle.
    pub fn startTerminalDistributionInstall(
        &self,
        distributionId: String,
        name: String,
    ) -> Result<RuntimeTerminalInstall, String> {
        if name.trim().is_empty() || name.contains('\0') {
            return Err("Terminal name must not be blank or contain NUL".into());
        }
        let distribution = self
            .terminalHost
            .terminalDistributions()
            .map_err(|error| error.message)?
            .into_iter()
            .find(|entry| entry.id == distributionId)
            .ok_or("Terminal distribution is not registered")?;
        let scheduler = self
            .context
            .hostRuntimeTaskSchedulerHost
            .clone()
            .ok_or("Terminal installation requires a host task scheduler")?;
        let installId = format!("rootfs_{}", uuid::Uuid::new_v4().simple());
        let snapshot = RuntimeTerminalInstall {
            installId: installId.clone(),
            distributionId: distributionId.clone(),
            name: name.trim().into(),
            state: "queued".into(),
            downloadedBytes: 0,
            totalBytes: distribution.downloadBytes,
            profileId: None,
            error: None,
        };
        let control = operit_host_api::HttpDownloadControl::new();
        {
            let mut jobs = terminal_install_jobs()
                .lock()
                .map_err(|_| "Terminal installation registry is poisoned")?;
            jobs.retain(|job| job.host.strong_count() > 0);
            let host = Arc::downgrade(&self.terminalHost);
            if jobs.iter().any(|job| {
                std::sync::Weak::ptr_eq(&job.host, &host)
                    && job.snapshot.distributionId == distributionId
                    && !job.isFinished()
            }) {
                return Err("This terminal distribution is already being installed".into());
            }
            if jobs.iter().filter(|job| !job.isFinished()).count() >= 4 {
                return Err("Too many active terminal installations".into());
            }
            if jobs.len() >= 32 {
                if let Some(index) = jobs.iter().position(TerminalInstallJob::isFinished) {
                    jobs.remove(index);
                }
            }
            jobs.push(TerminalInstallJob {
                host,
                control: control.clone(),
                snapshot: snapshot.clone(),
            });
        }
        let progressId = installId.clone();
        let progress: TerminalInstallProgressCallback = Arc::new(move |value| {
            let mut jobs = terminal_install_jobs()
                .lock()
                .expect("Terminal installation registry is poisoned");
            if let Some(job) = jobs
                .iter_mut()
                .find(|job| job.snapshot.installId == progressId)
            {
                job.snapshot.state = value.state;
                job.snapshot.downloadedBytes = value.downloadedBytes;
                job.snapshot.totalBytes = value.totalBytes;
            }
        });
        let host = self.terminalHost.clone();
        let workerId = installId.clone();
        let result = scheduler.scheduleHostRuntimeTask(
            "install-terminal-distribution",
            Box::new(move || {
                let result = host.installTerminalDistribution(
                    &distributionId,
                    &workerId,
                    &name,
                    control.clone(),
                    progress,
                );
                let mut jobs = terminal_install_jobs()
                    .lock()
                    .expect("Terminal installation registry is poisoned");
                if let Some(job) = jobs
                    .iter_mut()
                    .find(|job| job.snapshot.installId == workerId)
                {
                    match result {
                        Ok(profile) => {
                            job.snapshot.state = "completed".into();
                            job.snapshot.profileId = Some(profile.id);
                        }
                        Err(error) => {
                            job.snapshot.state = if control.isCancelled() {
                                "cancelled"
                            } else {
                                "failed"
                            }
                            .into();
                            job.snapshot.error = Some(error.message);
                        }
                    }
                }
            }),
        );
        if let Err(error) = result {
            terminal_install_jobs()
                .lock()
                .map_err(|_| "Terminal installation registry is poisoned")?
                .retain(|job| job.snapshot.installId != installId);
            return Err(error.message);
        }
        Ok(snapshot)
    }

    /// Reads this host's installation attempts in start order, including terminal errors.
    pub fn terminalDistributionInstalls(&self) -> Result<Vec<RuntimeTerminalInstall>, String> {
        let jobs = terminal_install_jobs()
            .lock()
            .map_err(|_| "Terminal installation registry is poisoned")?;
        Ok(jobs
            .iter()
            .filter(|job| std::sync::Weak::ptr_eq(&job.host, &Arc::downgrade(&self.terminalHost)))
            .map(|job| job.snapshot.clone())
            .collect())
    }

    /// Requests cancellation while retaining the job until download and staging cleanup finish.
    pub fn cancelTerminalDistributionInstall(&self, installId: String) -> Result<(), String> {
        let jobs = terminal_install_jobs()
            .lock()
            .map_err(|_| "Terminal installation registry is poisoned")?;
        let job = jobs
            .iter()
            .find(|job| job.snapshot.installId == installId)
            .filter(|job| std::sync::Weak::ptr_eq(&job.host, &Arc::downgrade(&self.terminalHost)))
            .ok_or("Terminal installation does not exist")?;
        if job.isFinished() {
            return Err("Terminal installation has already finished".into());
        }
        job.control.cancel();
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Starts a PTY on the host's blocking pool without holding the Core proxy lock.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn startTerminalPty(
        &self,
        sessionName: String,
        terminal: String,
        terminalType: String,
        workingDir: String,
        rows: i32,
        cols: i32,
        targetNodeId: Option<String>,
    ) -> impl Future<Output = Result<String, String>> + 'static {
        let _ = targetNodeId;
        let service = Self {
            terminalHost: self.terminalHost.clone(),
            context: self.context.clone(),
        };
        async move {
            let scheduler = service
                .context
                .hostRuntimeTaskSchedulerHost
                .clone()
                .ok_or_else(|| {
                    "Starting a terminal requires a runtime task scheduler".to_string()
                })?;
            let (send, receive) = tokio::sync::oneshot::channel();
            scheduler
                .scheduleHostRuntimeTask(
                    "start-terminal-pty",
                    Box::new(move || {
                        let result = service.start_terminal_pty(
                            sessionName,
                            terminal,
                            terminalType,
                            workingDir,
                            rows,
                            cols,
                        );
                        if let Err(Ok(session_id)) = send.send(result) {
                            let _ = service.closeTerminalPty(session_id, None);
                        }
                    }),
                )
                .map_err(|error| error.message)?;
            receive
                .await
                .map_err(|_| "Terminal startup worker stopped".to_string())?
        }
    }

    #[allow(non_snake_case)]
    /// Resolves the working directory, starts the host PTY, and publishes it.
    fn start_terminal_pty(
        &self,
        sessionName: String,
        terminal: String,
        terminalType: String,
        workingDir: String,
        rows: i32,
        cols: i32,
    ) -> Result<String, String> {
        let localWorkingDir = CoreNodeIdentityStore::localVfsPath(&workingDir, self.context.runtimeStorageHost.clone())?;
        let resolvedWorkingDir = self
            .terminalHost
            .resolveWorkingDirectory(
                &terminal,
                &terminalType,
                localWorkingDir,
                &|path| resolve_terminal_working_dir(&self.context, self.terminalHost.as_ref(), path)
                    .map_err(operit_host_api::HostError::new),
            )
            .map_err(|error| format!(
                "Cannot resolve terminal working directory for {terminal}/{terminalType} at {workingDir}: {}",
                error.message,
            ))?;
        let sessionId = self
            .terminalHost
            .startPtySession(
                &sessionName,
                &terminal,
                &terminalType,
                &resolvedWorkingDir,
                rows as u16,
                cols as u16,
            )
            .map_err(|error| error.message)?;
        if let Err(error) = operit_host_api::TerminalWorkingDirectory::enterTerminalDirectory(
            self.terminalHost.as_ref(),
            &sessionId,
            &terminalType,
            &resolvedWorkingDir,
        ) {
            let _ = self.terminalHost.closePtySession(&sessionId);
            return Err(error.message);
        }
        self.ensureTerminalPtyOutputStream(sessionId.clone());
        publish_terminal_sessions(self.terminalHost.as_ref())?;
        Ok(sessionId)
    }

    #[allow(non_snake_case)]
    /// Returns the shared output stream for a PTY session.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute", stream)]
    pub fn terminalPtyOutput(
        &self,
        sessionId: String,
        targetNodeId: Option<String>,
    ) -> RuntimeTerminalPtyOutputStream {
        let _ = targetNodeId;
        self.ensureTerminalPtyOutputStream(sessionId)
    }

    #[allow(non_snake_case)]
    /// Writes binary bytes directly to a PTY session.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn writeTerminalPty(
        &self,
        sessionId: String,
        data: Vec<u8>,
        targetNodeId: Option<String>,
    ) -> Result<i32, String> {
        let _ = targetNodeId;
        self.terminalHost
            .writePtySession(&sessionId, &data)
            .map(|written| written as i32)
            .map_err(|error| error.message)
    }

    #[allow(non_snake_case)]
    /// Resizes a PTY session.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn resizeTerminalPty(
        &self,
        sessionId: String,
        rows: i32,
        cols: i32,
        targetNodeId: Option<String>,
    ) -> Result<(), String> {
        let _ = targetNodeId;
        self.terminalHost
            .resizePtySession(&sessionId, rows as u16, cols as u16)
            .map_err(|error| error.message)
    }

    #[allow(non_snake_case)]
    /// Polls the exit code for a PTY session.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn pollTerminalPtyExit(
        &self,
        sessionId: String,
        targetNodeId: Option<String>,
    ) -> Result<Option<i32>, String> {
        let _ = targetNodeId;
        self.terminalHost
            .pollPtyExitCode(&sessionId)
            .map_err(|error| error.message)
    }

    #[allow(non_snake_case)]
    /// Closes a PTY session and removes its output stream.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn closeTerminalPty(
        &self,
        sessionId: String,
        targetNodeId: Option<String>,
    ) -> Result<(), String> {
        let _ = targetNodeId;
        self.terminalHost
            .closePtySession(&sessionId)
            .map_err(|error| error.message)?;
        close_terminal_pty_output_stream(&sessionId);
        publish_terminal_sessions(self.terminalHost.as_ref())?;
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Sends text input to a terminal session.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn inputTerminalSession(
        &self,
        sessionId: String,
        input: String,
        targetNodeId: Option<String>,
    ) -> Result<i32, String> {
        let _ = targetNodeId;
        self.terminalHost
            .inputInSession(&sessionId, Some(&input), None)
            .map(|output| output.acceptedChars as i32)
            .map_err(|error| error.message)
    }

    #[allow(non_snake_case)]
    /// Reads the current screen contents for a terminal session.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn getTerminalSessionScreen(
        &self,
        sessionId: String,
        targetNodeId: Option<String>,
    ) -> Result<RuntimeTerminalScreen, String> {
        let _ = targetNodeId;
        self.terminalHost
            .getSessionScreen(&sessionId)
            .map_err(|error| error.message)
            .map(|screen| RuntimeTerminalScreen {
                sessionId: screen.sessionId,
                platform: screen.platform,
                terminal: screen.terminal,
                terminalType: screen.terminalType,
                rows: screen.rows as i32,
                cols: screen.cols as i32,
                content: screen.content,
                commandRunning: screen.commandRunning,
            })
    }

    #[allow(non_snake_case)]
    /// Shares observer-owned command output or starts the sole reader for an interactive PTY.
    fn ensureTerminalPtyOutputStream(
        &self,
        sessionId: String,
    ) -> RuntimeTerminalPtyOutputStream {
        if let Some(entry) = terminal_pty_output_streams().load().get(&sessionId) {
            return entry.clone();
        }
        let stream = RuntimeTerminalPtyOutputStream { upstream: MutableSharedStreamImpl::new(512), command: None };
        let previous = terminal_pty_output_streams().rcu(|streams| {
            let mut streams = HashMap::clone(streams);
            streams.entry(sessionId.clone()).or_insert_with(|| stream.clone());
            streams
        });
        if let Some(entry) = previous.get(&sessionId) { return entry.clone(); }
        let taskScheduler = self
            .context
            .hostRuntimeTaskSchedulerHost
            .clone()
            .expect("RuntimeTerminalService requires a HostRuntimeTaskSchedulerHost");
        start_terminal_pty_output_reader(
            self.terminalHost.clone(),
            taskScheduler,
            sessionId,
            stream.upstream.clone(),
        );
        stream
    }
}

/// Prepares conversation outputs on the executing device before resolving its native directory.
fn resolve_terminal_working_dir(
    context: &HostManager,
    terminalHost: &dyn TerminalHost,
    workingDir: &str,
) -> Result<String, String> {
    let filesystem = context.vfs()?;
    let path = filesystem.resolveResourcePath(None, workingDir.trim())?;
    if path.rsplit_once('/').is_some_and(|(parent, name)| {
        parent == "/operitapp/outputs" && !name.is_empty()
    }) {
        let storage = context.runtimeStorageHost.clone()
            .ok_or("RuntimeStorageHost is required for terminal output directories")?;
        operit_store::ChatOutputStore::ChatOutputStore::new(storage).prepareDirectory(&path)?;
    }
    filesystem.terminalDirectory(terminalHost, &path)
}

#[cfg(test)]
mod binary_output_tests {
    use super::*;

    /// Reopening command viewers replays the script and bytes without stealing or duplicating live output.
    #[tokio::test]
    async fn command_viewers_share_replay_and_live_bytes() {
        let id = format!("command-view-{}", uuid::Uuid::new_v4());
        register_terminal_command_output(&id, "printf first\nprintf second");
        publish_terminal_command_output(&id, b"first\r\n");
        let mut first = terminal_pty_output_streams().load().get(&id).unwrap().clone();
        let mut reopened = first.clone();
        let (mut received, mut replayed) = (Vec::new(), Vec::new());
        let mut collect_first = |bytes: CoreBuffer| received.extend_from_slice(bytes.as_ref());
        let mut collect_reopened = |bytes: CoreBuffer| replayed.extend_from_slice(bytes.as_ref());
        let mut live = first.collect(&mut collect_first);
        assert!(futures_util::poll!(&mut live).is_pending());
        publish_terminal_command_output(&id, &[0, 255, 195, 169, 27]);
        publish_terminal_command_output(&id, &[0, 255, 195, 169, 27]);
        let mut replay = reopened.collect(&mut collect_reopened);
        assert!(futures_util::poll!(&mut replay).is_pending());
        close_terminal_pty_output_stream(&id);
        live.await;
        replay.await;
        let mut expected = b"[command]\r\nprintf first\r\nprintf second\r\n\r\nfirst\r\n".to_vec();
        expected.extend_from_slice(&[0, 255, 195, 169, 27, 0, 255, 195, 169, 27]);
        assert_eq!(received, expected);
        assert_eq!(replayed, expected);
        assert!(!terminal_pty_output_streams().load().contains_key(&id));
    }

    /// Verifies the actual stream item serializes as binary rather than an integer array.
    #[test]
    fn pty_stream_replay_keeps_shared_binary_ownership() {
        let bytes = operit_link::CoreBytes::from(vec![0, 255, 195, 169, 27]);
        let stream = MutableSharedStreamImpl::new(2);
        stream.emit(CoreBuffer::from(bytes.clone()));
        let replay = stream.replay_cache();
        let value = operit_link::toCoreValue(replay[0].clone()).unwrap();
        match value {
            operit_link::CoreValue::Bytes(decoded) => {
                assert_eq!(decoded.as_ref(), bytes.as_ref());
                assert_eq!(decoded.as_ptr(), bytes.as_ptr());
            }
            _ => panic!("PTY output must use the binary Core Link representation"),
        }
    }
}
