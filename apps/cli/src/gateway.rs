//! Headless Core gateway: single-instance lock, gateway lifecycle, and the
//! local control channel shared by the gateway, TUI and Link listeners.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use fs2::FileExt;
use operit_host_native_common::DaemonHost::ControlStream;
use operit_link::{
    CoreCallRequest, CoreCallResponse, CoreEvent, CoreEventStream, CoreLinkClient, CoreLinkError,
    CoreLinkPushSession, CorePushRequest, CoreRequestId, CoreValue, CoreWatchRequest,
};
use operit_node_runtime::NodeServices::PeerTransport;
use operit_proxy_local::{GeneratedCoreProxy, LocalCoreProxy};
use operit_runtime::services::RuntimeHostInteractionService::{
    requestChatToolPermissionAsync, RuntimeHostInteractionToolPermissionTool,
    RuntimeHostInteractionToolPermissionToolParameter,
};
use operit_tools::ToolExecutionManager::AITool;
use operit_tools::tools::ToolPermissionSystem::PermissionRequestResult;
use operit_util::AppLogger::AppLogger;
use operit_command_core::progress::CoreCommandEvent;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::watch;
use tokio::task::{JoinHandle, JoinSet};

use crate::bootstrap::{active_cli_identity, CliIdentity};
use crate::core_proxy::SharedLocalCore;
use crate::create_cli_core_application_configured;
use crate::host::daemon::{self as GatewayHost, ControlListener};
use operit_host_native_common::GatewayControlClient::{
    ControlRequest, ControlResponse, GatewayConnector, GatewayStatus, ProxyPushFrame,
    ProxyWatchFrame, CONTROL_CONNECT_TIMEOUT, CONTROL_READ_TIMEOUT, decode_payload,
    encode_payload, write_control_frame,
};
pub(crate) use operit_host_native_common::GatewayControlClient::GatewayCoreLinkClient;

/// One control request or response; a command line must stay below this cap.
const MAX_CONTROL_BYTES: usize = 16 * 1024 * 1024;
/// Size cap for the detached gateway output file.
const GATEWAY_OUT_MAX_BYTES: u64 = 4 * 1024 * 1024;
/// Newest bytes kept when the detached gateway output file is trimmed.
const GATEWAY_OUT_KEEP_BYTES: usize = 1024 * 1024;
const GATEWAY_READY_TIMEOUT: Duration = Duration::from_secs(60);

/// Whether this process owns the identity's Core. Short-lived CLI Cores must
/// use a different plugin SDK IPC instance so they do not fight the owner for
/// the same bus name.
static OWNER_PROCESS: AtomicBool = AtomicBool::new(false);

/// Reports whether this process owns the active identity Core.
pub(crate) fn process_is_owner() -> bool {
    OWNER_PROCESS.load(Ordering::Relaxed)
}

/// Reports whether another process (or this one) currently holds the owner
/// lock. Used to keep short-lived CLI Cores from claiming the sync worker.
pub(crate) fn owner_is_running() -> bool {
    let Ok(paths) = GatewayPaths::for_active_identity() else {
        return false;
    };
    owner_lock_held(&paths)
}

/// Identity-scoped gateway paths. The control socket lives outside the
/// identity directory (Unix socket paths have a short length limit) but is
/// namespaced per identity, so parallel identities on one device never share
/// an endpoint. On-disk names keep the historical `daemon` prefix for
/// compatibility with a still-running pre-rename owner during the
/// deprecation window.
#[derive(Clone, Debug)]
pub(crate) struct GatewayPaths {
    pub identity_id: String,
    pub identity_name: String,
    pub daemon_dir: PathBuf,
    pub lock_path: PathBuf,
    pub status_path: PathBuf,
    pub socket_path: PathBuf,
    pub output_log_path: PathBuf,
    /// Manual-stop intent marker: written by `gateway stop`, cleared whenever
    /// a gateway becomes owner. Attached TUIs check it so an explicit stop is
    /// not undone by their auto-restart supervisor.
    pub stop_marker_path: PathBuf,
}

impl GatewayPaths {
    /// Resolves gateway paths for the selected CLI identity.
    pub(crate) fn for_active_identity() -> Result<Self, String> {
        let (identity, runtime_root, _) = active_cli_identity();
        Ok(Self::at(&runtime_root, &identity))
    }

    /// Builds persistent paths and the host-owned endpoint for one identity.
    ///
    /// The per-identity socket is a legacy endpoint: it now only serves
    /// standalone owners such as `link listen`. The device gateway binds one
    /// shared socket instead and routes by request identity.
    fn at(identity_root: &Path, identity: &CliIdentity) -> Self {
        let daemon_dir = identity_root.join("daemon");
        let socket_dir = operit_host_native_common::GatewayControlClient::gateway_control_socket_dir()
            .join("identities")
            .join(&identity.id);
        Self {
            identity_id: identity.id.clone(),
            identity_name: identity.name.clone(),
            lock_path: daemon_dir.join("owner.lock"),
            status_path: daemon_dir.join("status.json"),
            socket_path: GatewayHost::control_endpoint(&socket_dir, &identity.id),
            output_log_path: identity_root.join("logs").join("daemon.out"),
            stop_marker_path: daemon_dir.join("stop-requested"),
            daemon_dir,
        }
    }
}

/// Records the manual-stop intent so attached TUIs pause their auto-restart
/// supervisor until a gateway becomes owner again.
fn write_manual_stop_marker(paths: &GatewayPaths) -> Result<(), String> {
    fs::write(&paths.stop_marker_path, std::process::id().to_string())
        .map_err(|error| format!("cannot record gateway stop: {error}"))
}

/// Clears the manual-stop intent; called when a gateway becomes owner.
fn clear_manual_stop_marker(paths: &GatewayDevicePaths) {
    let _ = fs::remove_file(&paths.stop_marker_path);
}

/// Returns whether the user manually stopped the gateway and no gateway has
/// become owner since (any owner start clears the marker).
pub(crate) fn manual_stop_requested() -> bool {
    GatewayDevicePaths::resolve()
        .map(|paths| paths.stop_marker_path.exists())
        .unwrap_or(false)
}

/// Holds the exclusive owner lock for one identity. The gateway and the TUI
/// must not run at the same time: both would own the same sync worker and
/// listener state.
pub(crate) struct OwnerGuard {
    paths: GatewayPaths,
    _lock: File,
    status: GatewayStatus,
}

impl OwnerGuard {
    /// Acquires exclusive Core ownership for the active identity.
    pub(crate) fn acquire(mode: &str) -> Result<Self, String> {
        Self::acquire_at(GatewayPaths::for_active_identity()?, mode)
    }

    /// Locks one identity before publishing its initial owner status.
    fn acquire_at(paths: GatewayPaths, mode: &str) -> Result<Self, String> {
        ensure_private_dir(&paths.daemon_dir)?;
        if let Some(parent) = paths.output_log_path.parent() {
            ensure_private_dir(parent)?;
        }
        let mut options = GatewayHost::private_open_options();
        options.read(true).write(true).create(true);
        let lock = options
            .open(&paths.lock_path)
            .map_err(|error| format!("cannot open {}: {error}", paths.lock_path.display()))?;
        match lock.try_lock_exclusive() {
            Ok(()) => {}
            Err(error) if error.raw_os_error() == fs2::lock_contended_error().raw_os_error() => {
                let detail = read_status(&paths.status_path)
                    .map(|status| {
                        format!(
                            " (pid {}, mode {}, state {})",
                            status.pid, status.mode, status.state
                        )
                    })
                    .unwrap_or_default();
                return Err(format!(
                    "another Core owner is already running for identity '{}'{detail}; \
                     stop it with 'operit2 gateway stop' or close its terminal interface",
                    paths.identity_name
                ));
            }
            Err(error) => {
                return Err(format!(
                    "cannot lock {}: {error}",
                    paths.lock_path.display()
                ))
            }
        }
        let status = GatewayStatus {
            pid: std::process::id(),
            mode: mode.to_string(),
            state: "starting".to_string(),
            identity_id: paths.identity_id.clone(),
            identity_name: paths.identity_name.clone(),
            started_at: now_millis(),
            socket: paths.socket_path.display().to_string(),
            log_path: AppLogger::get_log_file_path().unwrap_or_default(),
            output_log: paths.output_log_path.display().to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            commands: 0,
        };
        write_status(&paths.status_path, &status)?;
        OWNER_PROCESS.store(true, Ordering::Relaxed);
        Ok(Self {
            paths,
            _lock: lock,
            status,
        })
    }

    /// Returns the paths protected by this owner lock.
    pub(crate) fn paths(&self) -> &GatewayPaths {
        &self.paths
    }

    /// Returns the latest persisted owner status.
    pub(crate) fn status(&self) -> &GatewayStatus {
        &self.status
    }

    /// Captures the runtime log path once Core startup has initialized the
    /// logger; before that AppLogger has no file yet.
    pub(crate) fn refresh_log_path(&mut self) -> Result<(), String> {
        self.status.log_path = AppLogger::get_log_file_path().unwrap_or_default();
        write_status(&self.paths.status_path, &self.status)
    }

    /// Publishes readiness after the host control endpoint has bound.
    pub(crate) fn mark_ready(&mut self) -> Result<(), String> {
        self.status.state = "ready".to_string();
        write_status(&self.paths.status_path, &self.status)
    }
}

impl Drop for OwnerGuard {
    /// Removes owner metadata before releasing the identity lock.
    fn drop(&mut self) {
        OWNER_PROCESS.store(false, Ordering::Relaxed);
        let _ = GatewayHost::cleanup_endpoint(&self.paths.socket_path);
        let _ = fs::remove_file(&self.paths.status_path);
    }
}

/// One snapshot of the device gateway, shared by status queries and responses.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GatewayDeviceStatus {
    pub pid: u32,
    pub mode: String,
    /// `starting` until the device socket has bound, then `ready`.
    pub state: String,
    pub started_at: u64,
    pub socket: String,
    pub log_path: String,
    pub output_log: String,
    pub version: String,
    /// Commands routed through the device control channel.
    #[serde(default)]
    pub commands: u64,
    /// Assembled identity Cores hosted by this gateway.
    #[serde(default)]
    pub identities: Vec<GatewayIdentityStatus>,
}

/// One identity's assembled Core as reported by device status.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct GatewayIdentityStatus {
    pub identity_id: String,
    pub identity_name: String,
    pub state: String,
    pub started_at: u64,
    #[serde(default)]
    pub commands: u64,
}

/// Device-level gateway paths: one socket, one status file, one owner lock per
/// machine. The gateway process is identity-agnostic at startup; identities
/// are resolved per request and their Cores are assembled lazily.
#[derive(Clone, Debug)]
pub(crate) struct GatewayDevicePaths {
    pub dir: PathBuf,
    pub lock_path: PathBuf,
    pub status_path: PathBuf,
    pub socket_path: PathBuf,
    pub output_log_path: PathBuf,
    pub stop_marker_path: PathBuf,
}

impl GatewayDevicePaths {
    /// Resolves the device gateway paths under the shared runtime directory.
    pub(crate) fn resolve() -> Result<Self, String> {
        let dir = operit_host_native_common::GatewayControlClient::gateway_control_socket_dir();
        Ok(Self {
            socket_path: GatewayHost::control_endpoint(&dir, ""),
            status_path: dir.join("status.json"),
            lock_path: dir.join("gateway.lock"),
            output_log_path: dir.join("gateway.out"),
            stop_marker_path: dir.join("stop-requested"),
            dir,
        })
    }
}

/// Shared mutable device status; the owner guard and the control server both
/// publish snapshots to the status file through this handle.
#[derive(Clone)]
struct DeviceStatusHandle {
    paths: GatewayDevicePaths,
    status: Arc<std::sync::Mutex<GatewayDeviceStatus>>,
}

impl DeviceStatusHandle {
    fn new(paths: GatewayDevicePaths, status: GatewayDeviceStatus) -> Self {
        Self {
            paths,
            status: Arc::new(std::sync::Mutex::new(status)),
        }
    }

    /// Returns the latest in-memory device status.
    fn snapshot(&self) -> GatewayDeviceStatus {
        self.status.lock().unwrap().clone()
    }

    /// Applies one update and republishes the status file atomically.
    fn mutate(&self, update: impl FnOnce(&mut GatewayDeviceStatus)) -> Result<(), String> {
        let mut status = self.status.lock().unwrap();
        update(&mut status);
        write_status(&self.paths.status_path, &*status)
    }
}

/// Holds the device-level gateway lock. Only one gateway process may serve a
/// device: the lock makes any second binder fail loudly instead of silently
/// replacing the endpoint that every identity's frontends attach to.
struct GatewayDeviceGuard {
    paths: GatewayDevicePaths,
    _lock: File,
    status: DeviceStatusHandle,
}

impl GatewayDeviceGuard {
    /// Acquires exclusive device gateway ownership and publishes the starting status.
    fn acquire(mode: &str) -> Result<Self, String> {
        let paths = GatewayDevicePaths::resolve()?;
        ensure_private_dir(&paths.dir)?;
        let mut options = GatewayHost::private_open_options();
        options.read(true).write(true).create(true);
        let lock = options
            .open(&paths.lock_path)
            .map_err(|error| format!("cannot open {}: {error}", paths.lock_path.display()))?;
        match lock.try_lock_exclusive() {
            Ok(()) => {}
            Err(error) if error.raw_os_error() == fs2::lock_contended_error().raw_os_error() => {
                let detail = read_status(&paths.status_path)
                    .map(|status| format!(" (pid {}, state {})", status.pid, status.state))
                    .unwrap_or_default();
                return Err(format!(
                    "a gateway is already running on this device{detail}; \
                     stop it with 'operit2 gateway stop'"
                ));
            }
            Err(error) => {
                return Err(format!(
                    "cannot lock {}: {error}",
                    paths.lock_path.display()
                ))
            }
        }
        let status = DeviceStatusHandle::new(
            paths.clone(),
            GatewayDeviceStatus {
                pid: std::process::id(),
                mode: mode.to_string(),
                state: "starting".to_string(),
                started_at: now_millis(),
                socket: paths.socket_path.display().to_string(),
                log_path: AppLogger::get_log_file_path().unwrap_or_default(),
                output_log: paths.output_log_path.display().to_string(),
                version: env!("CARGO_PKG_VERSION").to_string(),
                commands: 0,
                identities: Vec::new(),
            },
        );
        status.mutate(|_| ())?;
        OWNER_PROCESS.store(true, Ordering::Relaxed);
        Ok(Self {
            paths,
            _lock: lock,
            status,
        })
    }

    /// Returns the paths protected by the device lock.
    fn paths(&self) -> &GatewayDevicePaths {
        &self.paths
    }

    /// Shares the device status handle with the control server.
    fn status(&self) -> DeviceStatusHandle {
        self.status.clone()
    }

    /// Captures the runtime log path once an assembled Core has bound the logger.
    fn refresh_log_path(&self) -> Result<(), String> {
        self.status
            .mutate(|status| status.log_path = AppLogger::get_log_file_path().unwrap_or_default())
    }

    /// Publishes readiness after the device control endpoint has bound.
    fn mark_ready(&self) -> Result<(), String> {
        self.status.mutate(|status| status.state = "ready".to_string())
    }
}

impl Drop for GatewayDeviceGuard {
    /// Removes device metadata before releasing the gateway lock.
    fn drop(&mut self) {
        OWNER_PROCESS.store(false, Ordering::Relaxed);
        let _ = GatewayHost::cleanup_endpoint(&self.paths.socket_path);
        let _ = fs::remove_file(&self.paths.status_path);
    }
}

/// Holds one identity's core-ownership lock while the gateway hosts its Core.
/// The same lock arbitrates against standalone owners (`link listen`, legacy
/// binaries), so an identity never has two live Cores on one device.
struct IdentityCoreGuard {
    _lock: File,
}

impl IdentityCoreGuard {
    /// Locks the identity's daemon directory before assembling its Core.
    fn acquire(identity: &CliIdentity, identity_root: &Path) -> Result<Self, String> {
        let paths = GatewayPaths::at(identity_root, identity);
        ensure_private_dir(&paths.daemon_dir)?;
        let mut options = GatewayHost::private_open_options();
        options.read(true).write(true).create(true);
        let lock = options
            .open(&paths.lock_path)
            .map_err(|error| format!("cannot open {}: {error}", paths.lock_path.display()))?;
        match lock.try_lock_exclusive() {
            Ok(()) => {}
            Err(error) if error.raw_os_error() == fs2::lock_contended_error().raw_os_error() => {
                let detail = read_status(&paths.status_path)
                    .map(|status| {
                        format!(
                            " (pid {}, mode {}, state {})",
                            status.pid, status.mode, status.state
                        )
                    })
                    .unwrap_or_default();
                return Err(format!(
                    "another Core owner is already running for identity '{}'{detail}; \
                     stop it or close its terminal interface before the gateway can host it",
                    identity.name
                ));
            }
            Err(error) => {
                return Err(format!(
                    "cannot lock {}: {error}",
                    paths.lock_path.display()
                ))
            }
        }
        Ok(Self { _lock: lock })
    }
}

/// One assembled identity Core plus everything needed to serve its requests.
struct IdentityCore {
    identity: CliIdentity,
    client: Arc<LocalCoreProxy>,
    link: crate::cli::link::LinkCommandContext,
    commands: Arc<AtomicU64>,
    started_at: u64,
    _guard: IdentityCoreGuard,
}

/// Everything needed to dispatch control operations for one identity's Core.
#[derive(Clone)]
struct CoreDispatch {
    client: Arc<LocalCoreProxy>,
    link: crate::cli::link::LinkCommandContext,
    commands: Arc<AtomicU64>,
}

/// Per-identity assembled Cores inside the gateway process. Everything lives
/// on the single-threaded LocalSet, so interior mutability needs no locking.
/// The `CoreApplication` trees live outside the shared handles because
/// `CoreApplication::shutdown` consumes the application.
struct IdentityCores {
    /// Serializes assemblies so concurrent first requests for different
    /// identities assemble one after another instead of interleaving.
    assembly: tokio::sync::Mutex<()>,
    cores: RefCell<HashMap<String, Rc<IdentityCore>>>,
    applications: RefCell<HashMap<String, operit_core_application::CoreApplication>>,
}

impl IdentityCores {
    fn new() -> Self {
        Self {
            assembly: tokio::sync::Mutex::new(()),
            cores: RefCell::new(HashMap::new()),
            applications: RefCell::new(HashMap::new()),
        }
    }

    /// Returns the identity's Core, assembling it on first use. The flag
    /// reports whether this call performed the assembly.
    async fn core_for(&self, identity_id: &str, options: &RunOptions) -> Result<(Rc<IdentityCore>, bool), String> {
        if let Some(core) = self.cores.borrow().get(identity_id) {
            return Ok((core.clone(), false));
        }
        let _serial = self.assembly.lock().await;
        if let Some(core) = self.cores.borrow().get(identity_id) {
            return Ok((core.clone(), false));
        }
        let (core, application) = assemble_identity_core(identity_id, options).await?;
        self.applications
            .borrow_mut()
            .insert(identity_id.to_string(), application);
        let core = Rc::new(core);
        self.cores
            .borrow_mut()
            .insert(identity_id.to_string(), core.clone());
        Ok((core, true))
    }

    /// Builds the identity list for device status snapshots.
    fn statuses(&self) -> Vec<GatewayIdentityStatus> {
        self.cores
            .borrow()
            .values()
            .map(|core| GatewayIdentityStatus {
                identity_id: core.identity.id.clone(),
                identity_name: core.identity.name.clone(),
                state: "ready".to_string(),
                started_at: core.started_at,
                commands: core.commands.load(Ordering::Relaxed),
            })
            .collect()
    }

    /// Shuts every assembled Core down and releases the per-identity locks.
    async fn shutdown_all(&self) {
        for (_, application) in self.applications.borrow_mut().drain() {
            application.shutdown().await;
        }
        self.cores.borrow_mut().clear();
    }
}

/// Assembles one identity's Core tree inside the gateway process, returning
/// the shared serving handles and the owning application tree.
///
/// The identity's owner lock is taken first so a standalone owner (`link
/// listen`, a legacy binary) keeps exclusive ownership; assembly failures and
/// contended locks surface as request errors, never as gateway failures.
async fn assemble_identity_core(
    identity_id: &str,
    options: &RunOptions,
) -> Result<(IdentityCore, operit_core_application::CoreApplication), String> {
    let (identity, identity_root, _) = crate::bootstrap::resolve_cli_identity(identity_id)?;
    let guard = IdentityCoreGuard::acquire(&identity, &identity_root)?;
    let assembled = async {
        let application =
            crate::bootstrap::create_cli_core_application_for_identity(identity_id, |local_core| {
                install_chat_permission_requester(local_core);
                Ok(())
            })
            .await?;
        start_listeners(&application, options).await?;
        join_gateway_paired_nodes(&application, &options.join_nodes).await;
        let client = application.localClient();
        let link = crate::cli::link::LinkCommandContext::new(&application);
        AppLogger::i(
            "Gateway",
            &format!("core assembled identity={} storage={}", identity.id, identity_root.display()),
        );
        let core = IdentityCore {
            identity,
            client,
            link,
            commands: Arc::new(AtomicU64::new(0)),
            started_at: now_millis(),
            _guard: guard,
        };
        Ok((core, application))
    }
    .await;
    if let Err(error) = &assembled {
        AppLogger::e(
            "Gateway",
            &format!("identity {identity_id} assembly failed: {error}"),
        );
    }
    assembled
}

/// Accepts control connections while the owning Core is alive. Every command
/// gets its own generated proxy over the same local Core handle.
///
/// Legacy single-identity owner server, still used by standalone owners such
/// as `link listen`. The multi-identity device gateway uses
/// [`GatewayControlServer`].
pub(crate) struct ControlServer {
    listener: ControlListener,
    dispatch: CoreDispatch,
    status: Arc<GatewayStatus>,
    shutdown: watch::Sender<bool>,
}

impl ControlServer {
    /// Binds the host control endpoint before publishing the owner's ready status.
    pub(crate) fn bind(
        owner: &mut OwnerGuard,
        application: &operit_core_application::CoreApplication,
    ) -> Result<Self, String> {
        let path = &owner.paths().socket_path;
        let listener = ControlListener::bind(path)
            .map_err(|error| format!("cannot bind {}: {error}", path.display()))?;
        owner.mark_ready()?;
        let (shutdown, _) = watch::channel(false);
        Ok(Self {
            listener,
            dispatch: CoreDispatch {
                client: application.localClient(),
                link: crate::cli::link::LinkCommandContext::new(application),
                commands: Arc::new(AtomicU64::new(0)),
            },
            status: Arc::new(owner.status().clone()),
            shutdown,
        })
    }

    /// Shares a persistent shutdown state with the owner and the accept loop.
    pub(crate) fn shutdown_token(&self) -> watch::Sender<bool> {
        self.shutdown.clone()
    }

    /// Spawns the accept loop on the current LocalSet; generated Core futures
    /// are not Send, so this must not use the multi-threaded spawn.
    pub(crate) fn spawn_local(self) -> JoinHandle<()> {
        tokio::task::spawn_local(async move {
            self.serve().await;
        })
    }

    /// Accepts control requests until the shared shutdown state is set.
    async fn serve(self) {
        let Self {
            mut listener,
            dispatch,
            status,
            shutdown,
        } = self;
        let mut stopped = shutdown.subscribe();
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                biased;
                _ = stopped.wait_for(|value| *value) => break,
                accepted = listener.accept() => {
                    match accepted {
                        Ok(stream) => {
                            let dispatch = dispatch.clone();
                            let status = status.clone();
                            let shutdown = shutdown.clone();
                            connections.spawn_local(async move {
                                Box::pin(handle_connection(stream, dispatch, status, shutdown)).await;
                            });
                        }
                        Err(error) => {
                            AppLogger::e(
                                "GatewayControl",
                                &format!("control channel accept failed: {error}"),
                            );
                            break;
                        }
                    }
                }
                Some(_) = connections.join_next(), if !connections.is_empty() => {}
            }
        }
        let drain = async { while connections.join_next().await.is_some() {} };
        if tokio::time::timeout(Duration::from_secs(3), drain)
            .await
            .is_err()
        {
            connections.abort_all();
        }
    }
}

/// Serves every identity through the device control socket: requests carry
/// their identity id, and the matching Core is assembled on first use.
pub(crate) struct GatewayControlServer {
    listener: ControlListener,
    identities: Arc<IdentityCores>,
    status: DeviceStatusHandle,
    commands: Arc<AtomicU64>,
    options: Arc<RunOptions>,
    shutdown: watch::Sender<bool>,
}

impl GatewayControlServer {
    /// Binds the device endpoint before any Core exists; the socket answers
    /// immediately after startup and identities assemble lazily.
    pub(crate) fn bind(status: DeviceStatusHandle, options: RunOptions) -> Result<Self, String> {
        let paths = GatewayDevicePaths::resolve()?;
        let listener = ControlListener::bind(&paths.socket_path)
            .map_err(|error| format!("cannot bind {}: {error}", paths.socket_path.display()))?;
        let (shutdown, _) = watch::channel(false);
        Ok(Self {
            listener,
            identities: Arc::new(IdentityCores::new()),
            status,
            commands: Arc::new(AtomicU64::new(0)),
            options: Arc::new(options),
            shutdown,
        })
    }

    /// Shares the assembled-identity registry with the gateway lifecycle.
    pub(crate) fn identities(&self) -> Arc<IdentityCores> {
        self.identities.clone()
    }

    /// Shares a persistent shutdown state with the owner and the accept loop.
    pub(crate) fn shutdown_token(&self) -> watch::Sender<bool> {
        self.shutdown.clone()
    }

    /// Spawns the accept loop on the current LocalSet; generated Core futures
    /// are not Send, so this must not use the multi-threaded spawn.
    pub(crate) fn spawn_local(self) -> JoinHandle<()> {
        tokio::task::spawn_local(async move {
            self.serve().await;
        })
    }

    /// Accepts control requests until the shared shutdown state is set.
    async fn serve(self) {
        let Self {
            mut listener,
            identities,
            status,
            commands,
            options,
            shutdown,
        } = self;
        let mut stopped = shutdown.subscribe();
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                biased;
                _ = stopped.wait_for(|value| *value) => break,
                accepted = listener.accept() => {
                    match accepted {
                        Ok(stream) => {
                            let identities = identities.clone();
                            let status = status.clone();
                            let commands = commands.clone();
                            let options = options.clone();
                            let shutdown = shutdown.clone();
                            connections.spawn_local(async move {
                                Box::pin(serve_gateway_connection(
                                    stream, identities, status, commands, options, shutdown,
                                ))
                                .await;
                            });
                        }
                        Err(error) => {
                            AppLogger::e(
                                "GatewayControl",
                                &format!("control channel accept failed: {error}"),
                            );
                            break;
                        }
                    }
                }
                Some(_) = connections.join_next(), if !connections.is_empty() => {}
            }
        }
        let drain = async { while connections.join_next().await.is_some() {} };
        if tokio::time::timeout(Duration::from_secs(3), drain)
            .await
            .is_err()
        {
            connections.abort_all();
        }
    }
}

/// Handles one framed request on the device socket. Gateway-level operations
/// (ping/status/protocol/shutdown) need no identity; everything else routes
/// through the request's identityId to its lazily assembled Core.
async fn serve_gateway_connection(
    stream: ControlStream,
    identities: Arc<IdentityCores>,
    status: DeviceStatusHandle,
    commands: Arc<AtomicU64>,
    options: Arc<RunOptions>,
    shutdown: watch::Sender<bool>,
) {
    let mut line = String::new();
    let mut stream = stream;
    let read_result = {
        let mut reader = BufReader::new(&mut stream);
        tokio::time::timeout(Duration::from_secs(10), reader.read_line(&mut line)).await
    };
    let request = match read_result {
        Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return,
        Ok(Ok(_)) if line.len() > MAX_CONTROL_BYTES => return,
        Ok(Ok(_)) => match serde_json::from_str::<ControlRequest>(&line) {
            Ok(request) => request,
            Err(_) => return,
        },
    };
    match request.op.as_str() {
        "ping" => respond(stream, ControlResponse::ok()).await,
        "status" => {
            let mut snapshot = status.snapshot();
            snapshot.commands = commands.load(Ordering::Relaxed);
            snapshot.identities = identities.statuses();
            respond(stream, ControlResponse::typed(snapshot)).await;
        }
        "protocol" => respond(stream, protocol_response(&request)).await,
        "shutdown" => {
            let result = GatewayDevicePaths::resolve().and_then(|paths| {
                fs::write(&paths.stop_marker_path, std::process::id().to_string())
                    .map_err(|error| format!("cannot record gateway stop: {error}"))
            });
            match result {
                Ok(()) => {
                    shutdown.send_replace(true);
                    respond(stream, ControlResponse::ok()).await;
                }
                Err(error) => respond(stream, ControlResponse::error(error)).await,
            }
        }
        "run-stream" => {
            let dispatch = match resolve_dispatch(&identities, &request, &options, &status).await {
                Ok(dispatch) => dispatch,
                Err(response) => return respond(stream, response).await,
            };
            // Streamed command observation owns the connection; the stream is
            // split here because the proxy stream arms below still need the
            // raw socket.
            let (read_half, mut write_half) = tokio::io::split(stream);
            let _reader = BufReader::new(read_half);
            if let Err(error) = serve_command_stream(&mut write_half, dispatch, request.argv).await {
                AppLogger::e(
                    "GatewayControl",
                    &format!("command observation disconnected: {error}"),
                );
            }
        }
        "proxy-watch-open" | "proxy-push-open" => {
            let dispatch = match resolve_dispatch(&identities, &request, &options, &status).await {
                Ok(dispatch) => dispatch,
                Err(response) => return respond(stream, response).await,
            };
            // Stream operations own the connection: frames flow after the ack.
            handle_proxy_stream_connection(stream, request, dispatch.client).await;
        }
        "peer-connection-code" | "link" | "run" | "proxy-call" | "proxy-watch-snapshot" => {
            let dispatch = match resolve_dispatch(&identities, &request, &options, &status).await {
                Ok(dispatch) => dispatch,
                Err(response) => return respond(stream, response).await,
            };
            commands.fetch_add(1, Ordering::Relaxed);
            let response = dispatch_identity_operation(request, &dispatch).await;
            respond(stream, response).await;
        }
        other => respond(
            stream,
            ControlResponse::error(format!("unknown control operation: {other}")),
        )
        .await,
    }
}

/// Writes one bounded JSON response frame and flushes it.
async fn respond(mut stream: ControlStream, response: ControlResponse) {
    let text = serde_json::to_string(&response).unwrap_or_else(|_| {
        "{\"ok\":false,\"error\":\"response serialization failed\"}".to_string()
    });
    let text = if text.len() <= MAX_CONTROL_BYTES {
        text
    } else {
        serde_json::to_string(&ControlResponse::error(
            "command output is too large to return over the control channel",
        ))
        .expect("error response must serialize")
    };
    let _ = stream.write_all(text.as_bytes()).await;
    let _ = stream.write_all(b"\n").await;
    let _ = stream.flush().await;
}

/// Resolves the request's identity to an assembled Core, assembling it on
/// first use. Identity-scoped operations never touch a foreign identity, and
/// an identity that does not exist on this device is rejected up front.
async fn resolve_dispatch(
    identities: &IdentityCores,
    request: &ControlRequest,
    options: &RunOptions,
    status: &DeviceStatusHandle,
) -> Result<CoreDispatch, ControlResponse> {
    let identity_id = request
        .identityId
        .as_deref()
        .map(str::trim)
        .filter(|identity_id| !identity_id.is_empty())
        .ok_or_else(|| {
            ControlResponse::error(
                "control request is missing identityId; upgrade this client to match the gateway",
            )
        })?;
    let (core, assembled) = identities
        .core_for(identity_id, options)
        .await
        .map_err(ControlResponse::error)?;
    if assembled {
        // The first assembled Core binds the process log files; publish the
        // concrete log location for `gateway status` diagnostics.
        let _ = status.mutate(|status| status.log_path = AppLogger::get_log_file_path().unwrap_or_default());
        let _ = status.mutate(|status| status.identities = identities.statuses());
    }
    Ok(CoreDispatch {
        client: core.client.clone(),
        link: core.link.clone(),
        commands: core.commands.clone(),
    })
}

/// Answers the protocol probe: the device gateway echoes the requested
/// identity after checking it exists, so clients can distinguish "gateway
/// down" from "identity unknown".
fn protocol_response(request: &ControlRequest) -> ControlResponse {
    let Some(identity_id) = request
        .identityId
        .as_deref()
        .map(str::trim)
        .filter(|identity_id| !identity_id.is_empty())
    else {
        return ControlResponse::error(
            "control request is missing identityId; upgrade this client to match the gateway",
        );
    };
    match crate::bootstrap::resolve_cli_identity(identity_id) {
        Ok(_) => ControlResponse::typed(serde_json::json!({
            "controlProtocol": 3,
            "identityId": identity_id,
        })),
        Err(error) => ControlResponse::error(error),
    }
}

/// Rejects requests whose claimed identity is not this owner's. The control
/// endpoint is shared across frontends, so an unvalidated request could
/// otherwise silently operate on another identity's Core.
fn identity_rejection(line: &str, status: &GatewayStatus) -> Option<String> {
    #[derive(Deserialize)]
    #[allow(non_snake_case)]
    struct RequestIdentity {
        #[serde(default)]
        identityId: Option<String>,
    }
    let envelope: RequestIdentity = serde_json::from_str(line).ok()?;
    match envelope.identityId.as_deref() {
        None => Some(
            "control request is missing identityId; upgrade this client to match the gateway"
                .to_string(),
        ),
        Some(client) if client != status.identity_id => Some(format!(
            "identity mismatch: client={client} owner={}",
            status.identity_id
        )),
        Some(_) => None,
    }
}

/// Handles one framed request over the host control stream.
async fn handle_connection(
    mut stream: ControlStream,
    dispatch: CoreDispatch,
    status: Arc<GatewayStatus>,
    shutdown: watch::Sender<bool>,
) {
    let mut line = String::new();
    let read_result = {
        let mut reader = BufReader::new(&mut stream);
        tokio::time::timeout(Duration::from_secs(10), reader.read_line(&mut line)).await
    };
    match read_result {
        Ok(Ok(0)) | Ok(Err(_)) | Err(_) => return,
        Ok(Ok(_)) if line.len() > MAX_CONTROL_BYTES => return,
        Ok(Ok(_)) => {
            if let Some(error) = identity_rejection(&line, &status) {
                let (read_half, mut write_half) = tokio::io::split(stream);
                let _reader = BufReader::new(read_half);
                let rejection = ControlResponse::error(error);
                let text = serde_json::to_string(&rejection).unwrap_or_else(|_| {
                    "{\"ok\":false,\"error\":\"identity rejected\"}".to_string()
                });
                let _ = write_half.write_all(text.as_bytes()).await;
                let _ = write_half.write_all(b"\n").await;
                let _ = write_half.flush().await;
                return;
            }
            match serde_json::from_str::<ControlRequest>(&line) {
                Ok(request) if request.op == "run-stream" => {
                    // Streamed command observation owns the connection; the
                    // stream is split here because the proxy stream arms below
                    // still need the raw socket.
                    let (read_half, mut write_half) = tokio::io::split(stream);
                    let _reader = BufReader::new(read_half);
                    if let Err(error) =
                        serve_command_stream(&mut write_half, dispatch, request.argv).await
                    {
                        AppLogger::e(
                            "GatewayControl",
                            &format!("command observation disconnected: {error}"),
                        );
                    }
                    return;
                }
                Ok(request) if request.op == "proxy-watch-open" || request.op == "proxy-push-open" => {
                    // Stream operations own the connection: frames flow after the ack.
                    return Box::pin(handle_proxy_stream_connection(stream, request, dispatch.client)).await;
                }
                Ok(request) => {
                    let (read_half, mut write_half) = tokio::io::split(stream);
                    let _reader = BufReader::new(read_half);
                    let response =
                        Box::pin(handle_request(request, dispatch, status, shutdown)).await;
                    let text = serde_json::to_string(&response).unwrap_or_else(|_| {
                        "{\"ok\":false,\"error\":\"response serialization failed\"}".to_string()
                    });
                    let text = if text.len() <= MAX_CONTROL_BYTES {
                        text
                    } else {
                        serde_json::to_string(&ControlResponse::error(
                            "command output is too large to return over the control channel",
                        ))
                        .expect("error response must serialize")
                    };
                    let _ = write_half.write_all(text.as_bytes()).await;
                    let _ = write_half.write_all(b"\n").await;
                    let _ = write_half.flush().await;
                }
                Err(_) => return,
            }
        }
    }
}

/// Relays the same generic command events used by in-process CLI callers.
async fn serve_command_stream(
    writer: &mut (impl tokio::io::AsyncWrite + Unpin),
    dispatch: CoreDispatch,
    argv: Vec<String>,
) -> Result<(), String> {
    dispatch.commands.fetch_add(1, Ordering::Relaxed);
    let mut proxy = GeneratedCoreProxy::new(SharedLocalCore(dispatch.client));
    let mut stream = match proxy.runCoreCommandStream(&argv).await {
        Ok(stream) => stream,
        Err(error) => return write_command_frame(writer, &CoreCommandEvent::Failed { error: error.to_string() }).await,
    };
    while let Some(frame) = stream.recv().await {
        let event: CoreCommandEvent = operit_link::fromCoreValue(frame.value).map_err(|error| error.to_string())?;
        let terminal = frame.kind == operit_link::CoreEventKind::Completed;
        crate::command_output::validate_command_frame(&event, terminal)?;
        write_command_frame(writer, &event).await?;
        if terminal { return Ok(()); }
    }
    write_command_frame(writer, &CoreCommandEvent::Failed {
        error: "Command stream closed before its terminal result".into(),
    }).await
}

/// Writes one bounded JSON event and flushes it immediately instead of buffering until completion.
async fn write_command_frame(
    writer: &mut (impl tokio::io::AsyncWrite + Unpin),
    event: &CoreCommandEvent,
) -> Result<(), String> {
    let text = serde_json::to_string(event).map_err(|error| error.to_string())?;
    if text.len() + 1 > MAX_CONTROL_BYTES {
        let error = serde_json::to_string(&CoreCommandEvent::Failed {
            error: "Command event exceeds control frame limit".into(),
        }).map_err(|error| error.to_string())?;
        writer.write_all(error.as_bytes()).await.map_err(|error| error.to_string())?;
        writer.write_all(b"\n").await.map_err(|error| error.to_string())?;
        writer.flush().await.map_err(|error| error.to_string())?;
        return Err("Command event exceeds control frame limit".into());
    }
    writer.write_all(text.as_bytes()).await.map_err(|error| error.to_string())?;
    writer.write_all(b"\n").await.map_err(|error| error.to_string())?;
    writer.flush().await.map_err(|error| error.to_string())
}

/// Dispatches owner operations and commands against the shared Core.
async fn handle_request(
    request: ControlRequest,
    dispatch: CoreDispatch,
    status: Arc<GatewayStatus>,
    shutdown: watch::Sender<bool>,
) -> ControlResponse {
    match request.op.as_str() {
        "ping" => ControlResponse::ok(),
        "status" => {
            let mut status = (*status).clone();
            status.commands = dispatch.commands.load(Ordering::Relaxed);
            ControlResponse::status(status)
        }
        "shutdown" => {
            if status.mode == "tui" {
                return ControlResponse::error("the TUI owns this identity; quit it from the TUI");
            }
            let result = GatewayPaths::for_active_identity()
                .and_then(|paths| write_manual_stop_marker(&paths));
            if let Err(error) = result { return ControlResponse::error(error); }
            shutdown.send_replace(true);
            ControlResponse::ok()
        }
        "protocol" => ControlResponse::typed(serde_json::json!({
            "controlProtocol": 3,
            "identityId": status.identity_id,
        })),
        "peer-connection-code" | "link" | "run" | "proxy-call" | "proxy-watch-snapshot" => {
            dispatch_identity_operation(request, &dispatch).await
        }
        other => ControlResponse::error(format!("unknown control operation: {other}")),
    }
}

/// Dispatches identity-scoped operations against one assembled Core.
async fn dispatch_identity_operation(
    request: ControlRequest,
    dispatch: &CoreDispatch,
) -> ControlResponse {
    match request.op.as_str() {
        "peer-connection-code" => {
            let mut proxy = GeneratedCoreProxy::new(SharedLocalCore(dispatch.client.clone()));
            match Box::pin(proxy.server_runtime_remote_link_service().peerConnectionCode()).await {
                Ok(code) => ControlResponse::output(code, String::new()),
                Err(error) => ControlResponse::error(error.to_string()),
            }
        }
        "link" => {
            dispatch.commands.fetch_add(1, Ordering::Relaxed);
            let json = request.argv.iter().any(|arg| arg == "--json");
            let args = request.argv.into_iter().filter(|arg| arg != "--json").collect::<Vec<_>>();
            // Management contains large Core state machines. Each connection owns
            // its heap-pinned command rather than embedding it in the listener future.
            match Box::pin(crate::cli::link::execute_owned_link_command(&dispatch.link, &args, json)).await {
                Ok(output) => ControlResponse::output(output, String::new()),
                Err(error) => ControlResponse::error(error),
            }
        }
        "run" => {
            if request.argv.is_empty() {
                return ControlResponse::error("run requires argv");
            }
            dispatch.commands.fetch_add(1, Ordering::Relaxed);
            let mut proxy = GeneratedCoreProxy::new(SharedLocalCore(dispatch.client.clone()));
            match Box::pin(proxy.runCoreCommand(&request.argv)).await {
                Ok(output) => ControlResponse::output(output.stdout, output.stderr),
                Err(error) => ControlResponse::error(error.to_string()),
            }
        }
        "proxy-call" => {
            dispatch.commands.fetch_add(1, Ordering::Relaxed);
            let request: CoreCallRequest = match parse_proxy_payload(&request) {
                Ok(request) => request,
                Err(response) => return response,
            };
            let mut shared = SharedLocalCore(dispatch.client.clone());
            ControlResponse::typed(
                encode_payload(&shared.call(request).await)
                    .unwrap_or(serde_json::Value::Null),
            )
        }
        "proxy-watch-snapshot" => {
            dispatch.commands.fetch_add(1, Ordering::Relaxed);
            let request: CoreWatchRequest = match parse_proxy_payload(&request) {
                Ok(request) => request,
                Err(response) => return response,
            };
            let mut shared = SharedLocalCore(dispatch.client.clone());
            match shared.watchSnapshot(request).await {
                Ok(event) => ControlResponse::typed(
                    encode_payload(&event).unwrap_or(serde_json::Value::Null),
                ),
                Err(error) => ControlResponse::error(error.to_string()),
            }
        }
        other => ControlResponse::error(format!("unknown control operation: {other}")),
    }
}

/// Parses one typed Link payload from a control request.
fn parse_proxy_payload<T: serde::de::DeserializeOwned>(
    request: &ControlRequest,
) -> Result<T, ControlResponse> {
    decode_payload(&request.payload.clone().unwrap_or(serde_json::Value::Null)).map_err(
        |error| {
            ControlResponse::error(format!(
                "invalid {} payload: {error}",
                request.op
            ))
        },
    )
}

/// Serves one long-lived `proxy-watch-open` or `proxy-push-open` connection.
async fn handle_proxy_stream_connection(
    stream: ControlStream,
    request: ControlRequest,
    client: Arc<LocalCoreProxy>,
) {
    match request.op.as_str() {
        "proxy-push-open" => serve_proxy_push(stream, request, client).await,
        _ => serve_proxy_watch(stream, request, client).await,
    }
}

/// Streams one local watch to the attached client until it completes or is cancelled.
async fn serve_proxy_watch(
    mut stream: ControlStream,
    request: ControlRequest,
    client: Arc<LocalCoreProxy>,
) {
    let watch: CoreWatchRequest = match parse_proxy_payload(&request) {
        Ok(watch) => watch,
        Err(response) => {
            let _ = write_control_frame(&mut stream, &response).await;
            return;
        }
    };
    operit_util::AppLogger::AppLogger::i(
        "GatewayProxyWatch",
        &format!(
            "open requestId={} target={} property={} args={}",
            watch.requestId.0, watch.target, watch.propertyName, serde_json::to_string(&watch.args).unwrap_or_default()
        ),
    );
    let mut shared = SharedLocalCore(client);
    let mut events = match shared.watch(watch).await {
        Ok(events) => events,
        Err(error) => {
            operit_util::AppLogger::AppLogger::e(
                "GatewayProxyWatch",
                &format!("open failed error={error}"),
            );
            let _ = write_control_frame(&mut stream, &ControlResponse::error(error.to_string()))
                .await;
            return;
        }
    };
    let (read_half, mut write_half) = tokio::io::split(stream);
    let mut reader = BufReader::new(read_half);
    if write_control_frame(
        &mut write_half,
        &ControlResponse::typed(serde_json::json!({ "kind": "open" })),
    )
    .await
    .is_err()
    {
        return;
    }
    let mut line = String::new();
    loop {
        tokio::select! {
            biased;
            cancelled = reader.read_line(&mut line) => {
                // Any client frame, half-close or EOF cancels the watch.
                let _ = cancelled;
                return;
            }
            event = events.recv() => match event {
                Some(event) => {
                    operit_util::AppLogger::AppLogger::v_with_level(
                        "GatewayProxyWatch",
                        &format!(
                            "frame kind={:?} target={} property={}",
                            event.kind, event.target, event.propertyName
                        ),
                        5,
                    );
                    // carries its encode outcome: serializing the Result wraps
                    // every event in {"Ok": ...} and clients reject it.
                    let frame = match ProxyWatchFrame::item(&event) {
                        Ok(frame) => ControlResponse::typed(
                            serde_json::to_value(frame).unwrap_or(serde_json::Value::Null),
                        ),
                        Err(error) => ControlResponse::typed(serde_json::json!({
                            "kind": "error", "error": error,
                        })),
                    };
                    if write_control_frame(&mut write_half, &frame).await.is_err() {
                        return;
                    }
                }
                None => {
                    operit_util::AppLogger::AppLogger::i(
                        "GatewayProxyWatch",
                        "source stream completed",
                    );
                    let frame =
                        ControlResponse::typed(serde_json::json!({ "kind": "closed" }));
                    let _ = write_control_frame(&mut write_half, &frame).await;
                    return;
                }
            }
        }
    }
}

/// Feeds one client-owned input stream into the local push session.
async fn serve_proxy_push(
    mut stream: ControlStream,
    request: ControlRequest,
    client: Arc<LocalCoreProxy>,
) {
    let push: CorePushRequest = match parse_proxy_payload(&request) {
        Ok(push) => push,
        Err(response) => {
            let _ = write_control_frame(&mut stream, &response).await;
            return;
        }
    };
    let mut shared = SharedLocalCore(client);
    let mut session = match shared.openPush(push).await {
        Ok(session) => session,
        Err(error) => {
            let _ = write_control_frame(&mut stream, &ControlResponse::error(error.to_string()))
                .await;
            return;
        }
    };
    let (mut read_half, mut write_half) = tokio::io::split(stream);
    if write_control_frame(
        &mut write_half,
        &ControlResponse::typed(serde_json::json!({ "kind": "open" })),
    )
    .await
    .is_err()
    {
        return;
    }
    let mut reader = BufReader::new(read_half);
    let mut line = String::new();
    loop {
        let read = match reader.read_line(&mut line).await {
            Ok(count) => count,
            Err(_) => return,
        };
        if read == 0 {
            // Client vanished: close the input stream so the target method finishes.
            let _ = session.close().await;
            return;
        }
        let parsed: Result<ProxyPushFrame, _> = serde_json::from_str(line.trim());
        line.clear();
        let frame = match parsed {
            Ok(ProxyPushFrame { item: Some(value), .. }) => {
                let decoded: Result<CoreValue, ControlResponse> =
                    decode_payload(&value).map_err(|error| {
                        ControlResponse::error(format!("invalid push item payload: {error}"))
                    });
                let value = match decoded {
                    Ok(value) => value,
                    Err(response) => {
                        if write_control_frame(&mut write_half, &response).await.is_err() {
                            return;
                        }
                        continue;
                    }
                };
                match session.send(value).await {
                    Ok(()) => ControlResponse::typed(serde_json::json!({
                        "kind": "item-ack", "ok": true,
                    })),
                    Err(error) => ControlResponse::typed(serde_json::json!({
                        "kind": "item-ack", "ok": false, "error": error.to_string(),
                    })),
                }
            }
            Ok(ProxyPushFrame { close: true, .. }) => {
                let result = session.close().await;
                let frame = match result {
                    Ok(()) => ControlResponse::typed(serde_json::json!({ "kind": "closed", "ok": true })),
                    Err(error) => ControlResponse::typed(serde_json::json!({
                        "kind": "closed", "ok": false, "error": error.to_string(),
                    })),
                };
                let _ = write_control_frame(&mut write_half, &frame).await;
                return;
            }
            Ok(_) => ControlResponse::error("push frame carried neither item nor close"),
            Err(error) => ControlResponse::error(format!("invalid push frame: {error}")),
        };
        if write_control_frame(&mut write_half, &frame).await.is_err() {
            return;
        }
    }
}

/// Attaches to a control endpoint that speaks the proxy protocol for this
/// identity: the device gateway first, then a legacy standalone per-identity
/// owner (`link listen`).
pub(crate) async fn attach_gateway_client() -> Option<GatewayCoreLinkClient> {
    let (identity, _, _) = active_cli_identity();
    let device_socket = operit_host_native_common::GatewayControlClient::gateway_control_socket_path();
    let device = GatewayCoreLinkClient::with_connector(
        device_socket,
        Some(identity.id.clone()),
        platform_gateway_connector(),
    );
    if device.protocol_version().await.unwrap_or(0) >= 2 {
        return Some(device);
    }
    let paths = GatewayPaths::for_active_identity().ok()?;
    if !owner_lock_held(&paths) {
        return None;
    }
    let legacy = GatewayCoreLinkClient::with_connector(
        paths.socket_path,
        Some(paths.identity_id.clone()),
        platform_gateway_connector(),
    );
    if legacy.protocol_version().await.unwrap_or(0) >= 2 {
        Some(legacy)
    } else {
        None
    }
}

/// Returns the running owner's pid for attach diagnostics.
pub(crate) async fn attached_gateway_owner_pid() -> Option<u32> {
    if let Ok(paths) = GatewayDevicePaths::resolve() {
        if let Ok(Some(status)) = query_device_status(&paths).await {
            return Some(status.pid);
        }
    }
    let paths = GatewayPaths::for_active_identity().ok()?;
    query_status_at(&paths).await.ok()?.map(|status| status.pid)
}

/// Builds the platform control-channel connector for the shared client.
fn platform_gateway_connector() -> GatewayConnector {
    std::sync::Arc::new(move |path| {
        Box::pin(async move { GatewayHost::connect(&path).await })
    })
}

/// Sends management to the sole Core owner; an unavailable owner never opens a second Core.
pub(crate) async fn owner_link_command(args: &[String], json: bool) -> Option<Result<String, String>> {
    let paths = match GatewayPaths::for_active_identity() {
        Ok(paths) => paths,
        Err(error) => return Some(Err(error)),
    };
    Some(async {
        let stream = connect_identity_stream(&paths).await.ok_or("The Core owner is unavailable; retry after it is ready")?;
        let mut argv = args.to_vec();
        if json { argv.push("--json".into()); }
        let response = exchange(stream, &ControlRequest { op: "link".into(), argv, identityId: Some(paths.identity_id.clone()), payload: None }).await?;
        if !response.ok { return Err(response.error.unwrap_or_else(|| "Owner link command failed".into())); }
        Ok(response.stdout.unwrap_or_default())
    }.await)
}

/// Reads the live owner's listener coordinates. A failed owner is never replaced by a second Core.
pub(crate) async fn owner_peer_connection_code() -> Option<Result<String, String>> {
    let paths = match GatewayPaths::for_active_identity() {
        Ok(paths) => paths,
        Err(error) => return Some(Err(error)),
    };
    Some(async {
        let stream = connect_identity_stream(&paths).await.ok_or("The Core owner is unavailable; retry after it is ready")?;
        let response = exchange_with_timeout(stream, &ControlRequest {
            op: "peer-connection-code".into(), argv: Vec::new(), identityId: Some(paths.identity_id.clone()), payload: None,
        }, Duration::from_secs(8)).await?;
        if !response.ok { return Err(response.error.unwrap_or_else(|| "Core could not share a connection code".into())); }
        response.stdout.filter(|code| !code.is_empty()).ok_or_else(|| "Core returned no connection code".into())
    }.await)
}

/// Runs CLI commands through an owning daemon/TUI when one is available.
/// Returns `None` when no owner exists and the caller should boot its own
/// short-lived Core as before.
pub(crate) async fn try_run_cli_command(args: &[String], json: bool) -> Option<Result<(), String>> {
    if !route_supported(args) {
        return None;
    }
    let paths = match GatewayPaths::for_active_identity() {
        Ok(paths) => paths,
        Err(error) => return Some(Err(error)),
    };
    let mut argv = args.to_vec();
    if json {
        argv.push("--json".to_string());
    }
    let request = ControlRequest {
        op: "run-stream".to_string(),
        argv,
        identityId: Some(paths.identity_id.clone()),
        payload: None,
    };
    let stream = match connect_identity_stream(&paths).await {
        Some(stream) => stream,
        None => {
            if owner_lock_held(&paths) || device_owner_present() {
                return Some(Err(format!(
                    "a Core owner is starting or unresponsive for identity '{}'; retry shortly \
                     or run 'operit2 gateway status'",
                    paths.identity_name
                )));
            }
            return None;
        }
    };
    match exchange_command_stream(stream, &request, json).await {
        Ok(output) => Some(print_response(ControlResponse::output(output.stdout, output.stderr), json)),
        Err(error) => Some(Err(format!("control command failed: {error}"))),
    }
}

/// Delivers real progress while retaining stdout as one final command result document.
async fn exchange_command_stream(
    mut stream: ControlStream,
    request: &ControlRequest,
    json: bool,
) -> Result<operit_command_core::CoreCommandOutput, String> {
    let request = serde_json::to_string(request).map_err(|error| error.to_string())? + "\n";
    stream.write_all(request.as_bytes()).await.map_err(|error| error.to_string())?;
    stream.flush().await.map_err(|error| error.to_string())?;
    read_command_stream(BufReader::new(stream), json).await
}

/// Reads explicit progress and terminal frames; EOF cannot stand in for successful completion.
async fn read_command_stream(
    mut reader: impl tokio::io::AsyncBufRead + Unpin,
    json: bool,
) -> Result<operit_command_core::CoreCommandOutput, String> {
    let mut renderer = crate::command_output::CommandProgressRenderer::default();
    loop {
        let text = tokio::time::timeout(CONTROL_READ_TIMEOUT, read_command_frame(&mut reader)).await
            .map_err(|_| "Control command event timed out".to_string())??;
        let event: CoreCommandEvent = serde_json::from_slice(&text)
            .map_err(|error| format!("Invalid command event: {error}"))?;
        match event {
            CoreCommandEvent::Progress { progress } => renderer.write(&progress, json)?,
            CoreCommandEvent::Completed { output } => return Ok(output),
            CoreCommandEvent::Failed { error } => return Err(error),
        }
    }
}

/// Bounds memory before parsing each newline-delimited command frame.
async fn read_command_frame(reader: &mut (impl tokio::io::AsyncBufRead + Unpin)) -> Result<Vec<u8>, String> {
    let mut frame = Vec::new();
    loop {
        let buffer = reader.fill_buf().await.map_err(|error| error.to_string())?;
        if buffer.is_empty() { return Err("Control channel closed before a terminal command event".into()); }
        let end = buffer.iter().position(|byte| *byte == b'\n');
        let consumed = end.map_or(buffer.len(), |end| end + 1);
        if frame.len().saturating_add(consumed) > MAX_CONTROL_BYTES {
            return Err("Command event exceeds control frame limit".into());
        }
        frame.extend_from_slice(&buffer[..consumed]);
        reader.consume(consumed);
        if end.is_some() { return Ok(frame); }
    }
}

/// Commands that must run in the invoking process: interactive shells, local
/// storage/OAuth flows, and link operations that own their own listener.
fn route_supported(args: &[String]) -> bool {
    let args = if args.first().map(String::as_str) == Some("--cwd") {
        &args[args.len().min(2)..]
    } else {
        args
    };
    let Some(command) = args.first().map(String::as_str) else {
        return false;
    };
    match command {
        "model" => args.get(1).map(String::as_str) != Some("codex-login"),
        "chat" => args.get(1).map(String::as_str) != Some("shell"),
        "version" | "storage" | "stt" | "export" | "import" | "backup" | "market"
        | "update" | "shell" | "web" | "link" | "identity" | "install" | "uninstall" | "rescue"
        | "host" => false,
        _ => true,
    }
}

/// Waits for whichever endpoint can host this identity to finish binding:
/// the device gateway first, then a legacy standalone owner's per-identity
/// socket. Returns `None` quickly when no owner exists or is starting.
async fn connect_identity_stream(paths: &GatewayPaths) -> Option<ControlStream> {
    let device = operit_host_native_common::GatewayControlClient::gateway_control_socket_path();
    for _ in 0..20 {
        let legacy_owner = owner_lock_held(paths);
        if device.exists() {
            if let Ok(Ok(stream)) = tokio::time::timeout(
                CONTROL_CONNECT_TIMEOUT,
                GatewayHost::connect(&device),
            )
            .await
            {
                return Some(stream);
            }
        }
        if legacy_owner {
            if let Ok(Ok(stream)) = tokio::time::timeout(
                CONTROL_CONNECT_TIMEOUT,
                GatewayHost::connect(&paths.socket_path),
            )
            .await
            {
                return Some(stream);
            }
        }
        if !device.exists() && !legacy_owner && !device_owner_starting() {
            return None;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    None
}

/// Checks whether an existing owner holds the given lock file.
fn lock_held(lock_path: &Path) -> bool {
    let Ok(file) = OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock_path)
    else {
        return false;
    };
    match file.try_lock_shared() {
        Ok(()) => {
            let _ = FileExt::unlock(&file);
            false
        }
        Err(_) => true,
    }
}

/// Returns whether the device gateway lock is held (running or starting).
fn device_owner_starting() -> bool {
    GatewayDevicePaths::resolve()
        .map(|paths| lock_held(&paths.lock_path))
        .unwrap_or(false)
}

/// Returns whether a device gateway currently advertises itself as running.
fn device_owner_present() -> bool {
    operit_host_native_common::GatewayControlClient::gateway_control_socket_path().exists()
}

/// Connects to one host endpoint and enforces response deadlines.
async fn request_at_with_timeout(
    path: &Path,
    request: &ControlRequest,
    read_timeout: Duration,
) -> Result<ControlResponse, String> {
    let stream = tokio::time::timeout(CONTROL_CONNECT_TIMEOUT, GatewayHost::connect(path))
        .await
        .map_err(|_| "control channel connect timed out".to_string())?
        .map_err(|error| error.to_string())?;
    exchange_with_timeout(stream, request, read_timeout).await
}

/// Requests live owner status over its control channel.
async fn status_request(path: &Path, identity_id: &str) -> Result<ControlResponse, String> {
    request_at_with_timeout(
        path,
        &ControlRequest {
            op: "status".to_string(),
            argv: Vec::new(),
            identityId: Some(identity_id.to_string()),
            payload: None,
        },
        Duration::from_secs(2),
    )
    .await
}

/// Exchanges one command using the normal command response deadline.
async fn exchange(
    stream: ControlStream,
    request: &ControlRequest,
) -> Result<ControlResponse, String> {
    exchange_with_timeout(stream, request, CONTROL_READ_TIMEOUT).await
}

/// Writes one JSON request and reads its bounded JSON response.
async fn exchange_with_timeout(
    mut stream: ControlStream,
    request: &ControlRequest,
    read_timeout: Duration,
) -> Result<ControlResponse, String> {
    let mut line = serde_json::to_string(request).map_err(|error| error.to_string())?;
    line.push('\n');
    stream
        .write_all(line.as_bytes())
        .await
        .map_err(|error| error.to_string())?;
    stream.flush().await.map_err(|error| error.to_string())?;
    let mut reader = BufReader::new(stream);
    let mut response = String::new();
    let read = tokio::time::timeout(read_timeout, reader.read_line(&mut response))
        .await
        .map_err(|_| "control channel response timed out".to_string())?
        .map_err(|error| error.to_string())?;
    if read == 0 {
        return Err("control channel closed without a response".to_string());
    }
    if response.len() > MAX_CONTROL_BYTES {
        return Err("control response is too large".to_string());
    }
    serde_json::from_str(&response).map_err(|error| format!("invalid control response: {error}"))
}

/// Prints the returned command output and preserves errors.
fn print_response(response: ControlResponse, json: bool) -> Result<(), String> {
    if let Some(stdout) = response.stdout {
        if !stdout.is_empty() {
            if json {
                println!("{stdout}");
            } else {
                print!("{}", crate::cli::rewrite_core_command_usage_message(stdout));
            }
        }
    }
    if !json {
        if let Some(stderr) = response.stderr {
            if !stderr.is_empty() {
                eprint!("{}", crate::cli::rewrite_core_command_usage_message(stderr));
            }
        }
    }
    if response.ok {
        Ok(())
    } else {
        Err(response
            .error
            .unwrap_or_else(|| "control command failed".to_string()))
    }
}

/// Checks whether an existing owner holds the identity lock.
fn owner_lock_held(paths: &GatewayPaths) -> bool {
    lock_held(&paths.lock_path)
}

/// Distinguishes stopped, starting, and responsive ready owners.
async fn query_status_at(paths: &GatewayPaths) -> Result<Option<GatewayStatus>, String> {
    if !owner_lock_held(paths) {
        return Ok(None);
    }
    let bytes = match fs::read(&paths.status_path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read owner status: {error}")),
    };
    let status: GatewayStatus =
        serde_json::from_slice(&bytes).map_err(|error| format!("invalid owner status: {error}"))?;
    if status.state == "starting" {
        return Ok(Some(status));
    }
    match status_request(&paths.socket_path, &paths.identity_id).await {
        Ok(response) if response.ok => Ok(response.status),
        Ok(response) => Err(response
            .error
            .unwrap_or_else(|| "status request failed".to_string())),
        Err(error) => {
            if owner_lock_held(paths) {
                Err(format!("control channel is unresponsive: {error}"))
            } else {
                Ok(None)
            }
        }
    }
}

/// Distinguishes stopped, starting, and responsive ready device gateways.
async fn query_device_status(paths: &GatewayDevicePaths) -> Result<Option<GatewayDeviceStatus>, String> {
    if !lock_held(&paths.lock_path) {
        return Ok(None);
    }
    let bytes = match fs::read(&paths.status_path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("cannot read owner status: {error}")),
    };
    let status: GatewayDeviceStatus =
        serde_json::from_slice(&bytes).map_err(|error| format!("invalid owner status: {error}"))?;
    if status.state == "starting" {
        return Ok(Some(status));
    }
    let response = request_at_with_timeout(
        &paths.socket_path,
        &ControlRequest {
            op: "status".to_string(),
            argv: Vec::new(),
            identityId: None,
            payload: None,
        },
        Duration::from_secs(2),
    )
    .await?;
    if response.ok {
        let payload = response
            .payload
            .ok_or_else(|| "status response carried no payload".to_string())?;
        let status: GatewayDeviceStatus = serde_json::from_value(payload)
            .map_err(|error| format!("invalid status payload: {error}"))?;
        Ok(Some(status))
    } else if lock_held(&paths.lock_path) {
        Err(format!(
            "control channel is unresponsive: {}",
            response.error.unwrap_or_else(|| "status request failed".to_string())
        ))
    } else {
        Ok(None)
    }
}

/// Root entry point for `operit2 gateway ...`.
pub(crate) async fn run(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("run") => run_foreground(&args[1..]).await,
        Some("start") => start_background(&args[1..], true).await,
        Some("restart") => {
            restart_command(&args[1..], args.iter().any(|arg| arg == "--json")).await
        }
        Some("status") => status_command(args.iter().any(|arg| arg == "--json")).await,
        Some("stop") => stop_command(args.iter().any(|arg| arg == "--json")).await,
        Some("help" | "-h" | "--help") | None => {
            print_usage();
            Ok(())
        }
        Some(other) => Err(format!(
            "unknown gateway command: {other}; run 'operit2 gateway help'"
        )),
    }
}

/// Deprecated `operit2 daemon ...` alias; forwards to the gateway verbs.
pub(crate) async fn run_deprecated(args: &[String]) -> Result<(), String> {
    let verb = args.first().map(String::as_str).unwrap_or("help");
    eprintln!("warning: 'operit2 daemon {verb}' is deprecated; use 'operit2 gateway {verb}'");
    run(args).await
}

/// Prints the supported gateway commands.
fn print_usage() {
    println!("operit2 gateway run [--no-listen] [--link-listen <transport>[,<transport>...]] [--link-join <node-id>]");
    println!("operit2 gateway start [--no-listen] [--link-listen <transport>[,<transport>...]] [--link-join <node-id>]");
    println!("operit2 gateway restart [--no-listen] [--link-listen <transport>[,<transport>...]] [--link-join <node-id>]");
    println!("operit2 gateway status [--json]");
    println!("operit2 gateway stop [--json]");
    println!();
    println!("run      Run in the foreground (use this under systemd).");
    println!("start    Spawn a detached gateway and wait until it is ready.");
    println!("restart  Stop the running gateway (if any) and start a new one.");
    println!("status   Show the device gateway and its assembled identities.");
    println!("stop     Ask the running gateway to shut down.");
    println!();
    println!("One gateway hosts every identity on this device; identity Cores");
    println!("assemble lazily when the first request for them arrives.");
    println!("Routed `operit2 cli ...` commands use the owner's control channel.");
    println!("'operit2 daemon ...' is a deprecated alias for 'operit2 gateway ...'.");
}

/// Stops the running owner (if any) and starts a fresh detached gateway.
async fn restart_command(args: &[String], json: bool) -> Result<(), String> {
    // Validate listener options before touching the running owner.
    RunOptions::parse(args)?;
    let paths = GatewayDevicePaths::resolve()?;
    if query_device_status(&paths).await?.is_some() {
        stop_command(json).await?;
    } else if lock_held(&paths.lock_path) {
        return Err("a gateway is already starting on this device; retry shortly".to_string());
    }
    start_background(args, true).await
}

#[derive(Default)]
struct RunOptions {
    no_listen: bool,
    listen: Vec<PeerTransport>,
    join_nodes: Vec<String>,
}

impl RunOptions {
    /// Parses listener options without changing identity configuration.
    fn parse(args: &[String]) -> Result<Self, String> {
        let mut options = Self::default();
        let mut index = 0;
        while index < args.len() {
            match args[index].as_str() {
                "--no-listen" => {
                    options.no_listen = true;
                    index += 1;
                }
                "--link-join" => {
                    index += 1;
                    let node = args.get(index).ok_or_else(|| {
                        "usage: operit2 gateway run --link-join <node-id>".to_string()
                    })?;
                    options.join_nodes.push(node.clone());
                    index += 1;
                }
                "--link-listen" => {
                    let value = args.get(index + 1).ok_or_else(|| {
                        "usage: operit2 gateway run [--no-listen] --link-listen <http|ws|tcp|serial|bluetooth>[,<transport>...]".to_string()
                    })?;
                    for spelling in value.split(',') {
                        let transport = parse_transport(spelling.trim())?;
                        if !options.listen.contains(&transport) {
                            options.listen.push(transport);
                        }
                    }
                    index += 2;
                }
                other => return Err(format!("unknown gateway option: {other}")),
            }
        }
        Ok(options)
    }
}

/// Resolves one explicitly supported listener transport.
fn parse_transport(value: &str) -> Result<PeerTransport, String> {
    match value {
        "http" => Ok(PeerTransport::Http),
        "ws" => Ok(PeerTransport::WebSocket),
        "tcp" => Ok(PeerTransport::Tcp),
        "serial" => Ok(PeerTransport::Serial),
        "bluetooth" => Ok(PeerTransport::Bluetooth),
        _ => Err(format!(
            "unknown transport: {value}; expected http, ws, tcp, serial or bluetooth"
        )),
    }
}

/// Installs the chat-scoped permission requester so tool approvals become
/// chat state that every reader of the chat can see and answer, matching the
/// Flutter bridge and the Link server. The gateway hosts the identity's Core,
/// so the requester must live in this process; attached TUIs answer through
/// the chat route.
pub(crate) fn install_chat_permission_requester(core: &mut LocalCoreProxy) {
    let handler = core.localApplicationMut().toolHandler.clone();
    handler
        .getToolPermissionSystem()
        .setAsyncPermissionRequester(move |tool, description, chatId| async move {
            let Some(chatId) = chatId else {
                return PermissionRequestResult::ERROR("Tool approval requires a chat context.".into());
            };
            let response = match requestChatToolPermissionAsync(
                chatId,
                tool_to_permission_payload(&tool),
                description,
                Duration::from_secs(60),
            )
            .await
            {
                Ok(response) => response,
                Err(error) => {
                    AppLogger::e(
                        "GatewayApproval",
                        &format!("permission request failed: {error}"),
                    );
                    return PermissionRequestResult::ERROR(error);
                }
            };
            match response.as_str() {
                "allow" => PermissionRequestResult::ALLOW,
                "allow_session" => PermissionRequestResult::ALLOW_SESSION,
                "deny" => PermissionRequestResult::DENY,
                other => {
                    AppLogger::e("GatewayApproval", &format!("unknown permission result: {other}"));
                    PermissionRequestResult::ERROR(format!("Unknown tool permission response result: {other}"))
                }
            }
        });
}

/// Converts a typed tool into the chat permission request schema.
fn tool_to_permission_payload(tool: &AITool) -> RuntimeHostInteractionToolPermissionTool {
    RuntimeHostInteractionToolPermissionTool {
        name: tool.name.clone(),
        parameters: tool
            .parameters
            .iter()
            .map(
                |parameter| RuntimeHostInteractionToolPermissionToolParameter {
                    name: parameter.name.clone(),
                    value: parameter.value.clone(),
                },
            )
            .collect(),
    }
}

/// Owns the device gateway until a control or host shutdown request arrives.
/// The socket binds before any Core exists; identity Cores assemble lazily on
/// the first request that names them.
async fn run_foreground(args: &[String]) -> Result<(), String> {
    let options = RunOptions::parse(args)?;
    let guard = GatewayDeviceGuard::acquire("gateway")?;
    // Becoming the owner revokes any earlier manual-stop intent: attached
    // TUIs may resume their auto-restart supervisor from here on.
    clear_manual_stop_marker(guard.paths());
    let server = GatewayControlServer::bind(guard.status(), options)?;
    guard.mark_ready()?;
    AppLogger::i(
        "Gateway",
        &format!(
            "gateway ready pid={} socket={}",
            std::process::id(),
            guard.paths().socket_path.display()
        ),
    );
    println!(
        "gateway ready (pid {}, socket {})",
        std::process::id(),
        guard.paths().socket_path.display()
    );
    let identities = server.identities();
    let result = async {
        let shutdown = server.shutdown_token();
        let mut stopped = shutdown.subscribe();

        let local = tokio::task::LocalSet::new();
        local
            .run_until(async {
                let mut server_task = server.spawn_local();
                let outcome = tokio::select! {
                    biased;
                    _ = stopped.wait_for(|value| *value) => Ok(()),
                    signal = tokio::signal::ctrl_c() => signal.map_err(|error| error.to_string()),
                    signal = GatewayHost::termination_signal() => signal.map_err(|error| error.to_string()),
                    result = &mut server_task => {
                        return match result {
                            Ok(()) => Err("gateway control server stopped unexpectedly".to_string()),
                            Err(error) => Err(format!("gateway control server failed: {error}")),
                        };
                    }
                };
                // Let the accept loop drain the shutdown response before dropping it.
                shutdown.send_replace(true);
                let _ = tokio::time::timeout(Duration::from_secs(5), server_task).await;
                outcome
            })
            .await
    }
    .await;

    identities.shutdown_all().await;
    AppLogger::i("Gateway", "gateway stopped");
    drop(guard);
    result
}

/// Joins configured paired device spaces after the gateway core is up.
/// Join failures degrade to warnings: a bad node id must never block the
/// gateway from serving the identity.
async fn join_gateway_paired_nodes(
    core_application: &operit_core_application::CoreApplication,
    join_nodes: &[String],
) {
    let service = core_application.accessServices();
    for nodeId in join_nodes {
        match service.joinPairedDeviceSpace(nodeId.clone()).await {
            Ok(space) => println!(
                "gateway link joined node={nodeId} space={} members={}",
                space.spaceName,
                space.members.len()
            ),
            Err(error) => {
                AppLogger::w(
                    "GatewayJoin",
                    &format!("automatic join failed for node {nodeId}: {error}"),
                );
                println!("gateway link join failed node={nodeId}: {error}");
            }
        }
    }
}

/// Ensures the identity's gateway runs, starting it when necessary with the
/// given run arguments (`--no-listen`, `--link-listen`, `--link-join`).
/// An already-running gateway is left untouched with its own listeners.
pub(crate) async fn ensure_started(extra_args: &[String]) -> Result<(), String> {
    start_background(extra_args, true).await
}

/// Same startup without terminal announcements. The attached TUI restarts the
/// gateway from inside its alternate screen, where raw prints would corrupt
/// the layout; it surfaces progress through its own UI instead.
pub(crate) async fn ensure_started_quiet(extra_args: &[String]) -> Result<(), String> {
    start_background(extra_args, false).await
}

/// Starts the listeners selected by explicit or saved configuration.
async fn start_listeners(
    core_application: &operit_core_application::CoreApplication,
    options: &RunOptions,
) -> Result<(), String> {
    if options.no_listen {
        return Ok(());
    }
    let services = core_application.accessServices();
    let explicit = !options.listen.is_empty();
    let transports = if explicit {
        let mut config = services.localHostConfig()?.ok_or("Node listener preferences are not initialized")?;
        config.transports = options.listen.clone();
        config.updatedAt = operit_host_api::TimeUtils::currentTimeMillis();
        services.saveLocalHostConfig(config)?;
        options.listen.clone()
    } else {
        let Some(config) = services.localHostConfig()? else {
            return Ok(());
        };
        let capabilities = services.listenerCapabilities()?;
        let mut transports = Vec::new();
        for transport in config.transports {
            if capabilities.transports.contains(&transport) && !transports.contains(&transport) {
                transports.push(transport);
            }
        }
        transports
    };
    if transports.is_empty()
        && services
            .localHostConfig()?
            .is_none_or(|config| config.discovery.is_none())
        && services.relayServer()?.is_empty()
    {
        return Ok(());
    }
    match services.startListening(transports).await {
        Ok(()) => Ok(()),
        Err(error) if explicit => Err(error),
        Err(error) => {
            AppLogger::w(
                "GatewayListener",
                &format!("automatic listener start failed: {error}"),
            );
            Ok(())
        }
    }
}

/// Starts a detached device gateway and waits for its ready status.
async fn start_background(args: &[String], announce: bool) -> Result<(), String> {
    RunOptions::parse(args)?;
    let paths = GatewayDevicePaths::resolve()?;
    if let Some(status) = query_device_status(&paths).await? {
        if announce {
            println!(
                "gateway already running (pid {}, state {})",
                status.pid, status.state
            );
        }
        return Ok(());
    }
    if lock_held(&paths.lock_path) {
        return Err("a gateway is already starting on this device; retry shortly".to_string());
    }
    spawn_detached(args, &paths)?;
    let started = Instant::now();
    loop {
        if let Some(status) = query_device_status(&paths).await? {
            if status.state == "ready" {
                if announce {
                    print_device_status_human(&status);
                }
                return Ok(());
            }
        }
        if started.elapsed() >= GATEWAY_READY_TIMEOUT {
            return Err(format!(
                "gateway did not become ready within {}s; see {}",
                GATEWAY_READY_TIMEOUT.as_secs(),
                paths.output_log_path.display()
            ));
        }
        if !paths.status_path.exists() && started.elapsed() > Duration::from_secs(5) {
            return Err(format!(
                "gateway exited during startup; see {}",
                paths.output_log_path.display()
            ));
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// Keeps the detached gateway output bounded by dropping its oldest records
/// before the new gateway reopens the file. Best effort: a failed trim must
/// never block gateway startup.
fn trim_gateway_output(path: &Path) {
    let Ok(metadata) = fs::metadata(path) else {
        return;
    };
    if !metadata.is_file() || metadata.len() <= GATEWAY_OUT_MAX_BYTES {
        return;
    }
    let Ok(content) = fs::read(path) else {
        return;
    };
    // Raw process output may not be UTF-8: cut on byte boundaries only,
    // resuming at the next line start so every kept record stays whole.
    let mut cut = content.len().saturating_sub(GATEWAY_OUT_KEEP_BYTES);
    while cut < content.len() && (content[cut] & 0xC0) == 0x80 {
        cut += 1;
    }
    while cut < content.len() && content[cut] != b'\n' {
        cut += 1;
    }
    let kept = if cut < content.len() {
        &content[cut + 1..]
    } else {
        &content[content.len()..]
    };
    let mut trimmed = b"gateway output trimmed; oldest records evicted\n".to_vec();
    trimmed.extend_from_slice(kept);
    let _ = fs::write(path, &trimmed);
}

/// Redirects gateway output and delegates process creation to the host.
fn spawn_detached(args: &[String], paths: &GatewayDevicePaths) -> Result<u32, String> {
    if let Some(parent) = paths.output_log_path.parent() {
        ensure_private_dir(parent)?;
    }
    trim_gateway_output(&paths.output_log_path);
    let executable =
        std::env::current_exe().map_err(|error| format!("cannot resolve the current executable: {error}"))?;
    let mut options = GatewayHost::private_open_options();
    options.create(true).append(true);
    let log = options.open(&paths.output_log_path).map_err(|error| {
        format!(
            "cannot open gateway output {}: {error}",
            paths.output_log_path.display()
        )
    })?;
    let stderr = log
        .try_clone()
        .map_err(|error| format!("cannot clone daemon output handle: {error}"))?;
    let mut command = Command::new(executable);
    command
        .arg("gateway")
        .arg("run")
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(stderr));
    let child = GatewayHost::spawn_detached(&mut command)
        .map_err(|error| format!("cannot start gateway: {error}"))?;
    Ok(child.id())
}

/// Prints the current device gateway status.
async fn status_command(json: bool) -> Result<(), String> {
    let paths = GatewayDevicePaths::resolve()?;
    let status = query_device_status(&paths).await?;
    if json {
        println!(
            "{}",
            serde_json::to_string(&serde_json::json!({
                "running": status.is_some(),
                "status": status,
            }))
            .map_err(|error| error.to_string())?
        );
        return Ok(());
    }
    match status {
        Some(status) => print_device_status_human(&status),
        None => {
            if lock_held(&paths.lock_path) {
                if let Ok(status) = read_status(&paths.status_path) {
                    println!(
                        "gateway: starting (pid {}, mode {}, state {})",
                        status.pid, status.mode, status.state
                    );
                    println!("socket: {} (not ready)", status.socket);
                    return Ok(());
                }
            }
            println!("gateway: not running");
            if let Ok(stale) = read_status(&paths.status_path) {
                println!(
                    "stale status: pid {} ({}), socket {}",
                    stale.pid, stale.state, stale.socket
                );
            }
        }
    }
    Ok(())
}

/// Requests orderly shutdown and waits for the gateway lock to release.
async fn stop_command(json: bool) -> Result<(), String> {
    let paths = GatewayDevicePaths::resolve()?;
    let Some(status) = query_device_status(&paths).await? else {
        if json {
            println!("{}", serde_json::json!({"running": false}));
        } else {
            println!("gateway: not running");
        }
        return Ok(());
    };
    let response = request_at_with_timeout(
        &paths.socket_path,
        &ControlRequest {
            op: "shutdown".to_string(),
            argv: Vec::new(),
            identityId: None,
            payload: None,
        },
        Duration::from_secs(10),
    )
    .await?;
    if !response.ok {
        return Err(response
            .error
            .unwrap_or_else(|| "shutdown request failed".to_string()));
    }
    // The owner persisted its stop intent before closing any client watches.
    let deadline = Instant::now() + Duration::from_secs(20);
    while lock_held(&paths.lock_path) {
        if let Ok(Some(new_status)) = query_device_status(&paths).await {
            if new_status.pid != status.pid {
                return Err(format!(
                    "gateway (pid {}) stopped, but a new instance (pid {}) is already running; \
                     an attached TUI restarted it before seeing the stop marker — run \
                     'gateway stop' again",
                    status.pid, new_status.pid
                ));
            }
        }
        if Instant::now() >= deadline {
            return Err(
                "shutdown was requested but the gateway is still running; check its log".to_string(),
            );
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    if json {
        println!(
            "{}",
            serde_json::json!({"running": false, "pid": status.pid})
        );
    } else {
        println!("gateway stopped (pid {})", status.pid);
        println!(
            "attached TUIs pause auto-restart; run 'gateway start' or reopen the TUI to start it again"
        );
    }
    Ok(())
}

/// Prints the human-readable device gateway diagnostics.
fn print_device_status_human(status: &GatewayDeviceStatus) {
    println!(
        "gateway: running (pid {}, state {})",
        status.pid, status.state
    );
    println!("socket: {}", status.socket);
    println!("log: {}", status.log_path);
    println!("stdout: {}", status.output_log);
    if status.commands > 0 {
        println!("routed commands: {}", status.commands);
    }
    if status.identities.is_empty() {
        println!("identities: none assembled yet");
    } else {
        println!("identities:");
        for identity in &status.identities {
            let commands = if identity.commands > 0 {
                format!(", {} commands", identity.commands)
            } else {
                String::new()
            };
            println!(
                "  {} ({}) — {}{}",
                identity.identity_name, identity.identity_id, identity.state, commands
            );
        }
    }
    println!("version: {}", status.version);
}

/// Creates a gateway directory using its host's permission model.
fn ensure_private_dir(path: &Path) -> Result<(), String> {
    GatewayHost::ensure_private_dir(path).map_err(|error| {
        format!(
            "cannot create private directory {}: {error}",
            path.display()
        )
    })
}

/// Atomically publishes the complete status file with host permissions.
fn write_status<S: serde::Serialize>(path: &Path, status: &S) -> Result<(), String> {
    let temporary = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(status).map_err(|error| error.to_string())?;
    let mut options = GatewayHost::private_open_options();
    options.write(true).create(true).truncate(true);
    let mut file = options
        .open(&temporary)
        .map_err(|error| format!("cannot write {}: {error}", temporary.display()))?;
    file.write_all(&bytes)
        .map_err(|error| format!("cannot write {}: {error}", temporary.display()))?;
    file.sync_all()
        .map_err(|error| format!("cannot sync {}: {error}", temporary.display()))?;
    drop(file);
    fs::rename(&temporary, path)
        .map_err(|error| format!("cannot publish {}: {error}", path.display()))
}

/// Reads one persisted owner status without altering it.
fn read_status(path: &Path) -> Result<GatewayStatus, String> {
    let bytes = fs::read(path).map_err(|error| error.to_string())?;
    serde_json::from_slice(&bytes).map_err(|error| error.to_string())
}

/// Reads the wall-clock timestamp used by owner diagnostics.
fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Streams a real progress frame before the final output becomes available.
    #[tokio::test]
    async fn command_frames_arrive_before_terminal_output() {
        let (mut writer, reader) = tokio::io::duplex(64);
        let (seen_tx, seen_rx) = tokio::sync::oneshot::channel();
        let progress = CoreCommandEvent::Progress { progress:
            operit_command_core::progress::CoreCommandProgress::ChatSubmitting { chatId: "chat".into() } };
        let produce = async {
            write_command_frame(&mut writer, &progress).await.unwrap();
            seen_rx.await.unwrap();
            let mut output = operit_command_core::CoreCommandOutput::new();
            output.push_stdout("{\"receipt\":true}");
            write_command_frame(&mut writer, &CoreCommandEvent::Completed {
                output,
            }).await.unwrap();
        };
        let consume = async {
            let mut reader = BufReader::new(reader);
            let first = read_command_frame(&mut reader).await.unwrap();
            assert_eq!(serde_json::from_slice::<CoreCommandEvent>(&first).unwrap(), progress);
            seen_tx.send(()).unwrap();
            let terminal = read_command_frame(&mut reader).await.unwrap();
            let CoreCommandEvent::Completed { output } = serde_json::from_slice(&terminal).unwrap() else {
                panic!("expected a terminal output frame");
            };
            assert_eq!(output.stdout, "{\"receipt\":true}");
        };
        tokio::join!(produce, consume);
    }

    /// EOF, incomplete frames, and over-limit frames cannot be interpreted as command success.
    #[tokio::test]
    async fn command_frame_reader_rejects_truncation_and_overflow() {
        for bytes in [Vec::new(), b"{\"type\":\"completed\"}".to_vec(), vec![b'x'; MAX_CONTROL_BYTES + 1]] {
            let mut reader = BufReader::new(bytes.as_slice());
            assert!(read_command_frame(&mut reader).await.is_err());
        }
        let mut reader = BufReader::new(b"{bad json}\n".as_slice());
        assert!(read_command_stream(&mut reader, true).await.unwrap_err().contains("Invalid command event"));
    }

    /// Structured command failures retain their actual error and do not become an empty result.
    #[tokio::test]
    async fn daemon_command_stream_preserves_failure() {
        let bytes = serde_json::to_string(&CoreCommandEvent::Failed { error: "provider failure".into() }).unwrap() + "\n";
        assert_eq!(read_command_stream(BufReader::new(bytes.as_bytes()), true).await.unwrap_err(), "provider failure");
    }

    /// Over-limit output produces an explicit failure frame before the control writer stops.
    #[tokio::test]
    async fn oversized_output_has_a_terminal_error_frame() {
        let mut output = operit_command_core::CoreCommandOutput::new();
        output.push_stdout("x".repeat(MAX_CONTROL_BYTES));
        let mut writer = Vec::new();
        assert!(write_command_frame(&mut writer, &CoreCommandEvent::Completed { output }).await.is_err());
        let event: CoreCommandEvent = serde_json::from_slice(&writer).unwrap();
        assert_eq!(event, CoreCommandEvent::Failed { error: "Command event exceeds control frame limit".into() });
    }

    /// Checks that interactive and local-only commands bypass owner routing.
    #[test]
    fn interactive_commands_stay_in_the_invoking_process() {
        assert!(route_supported(&["package".into(), "list".into()]));
        assert!(route_supported(&["chat".into(), "list".into()]));
        assert!(route_supported(&["terminal".into(), "profiles".into()]));
        assert!(route_supported(&["theme".into(), "list".into()]));
        assert!(route_supported(&["tts".into(), "config".into(), "list".into()]));
        assert!(!route_supported(&["chat".into(), "shell".into()]));
        assert!(!route_supported(&[
            "model".into(),
            "codex-login".into(),
            "device".into()
        ]));
        assert!(!route_supported(&[
            "link".into(),
            "space".into(),
            "show".into()
        ]));
        assert!(!route_supported(&["version".into()]));
        assert!(!route_supported(&[]));
    }

    /// Checks that ownership is exclusive and released when its guard drops.
    #[test]
    fn owner_lock_is_exclusive_per_identity() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        let root = std::env::temp_dir().join(format!(
            "operit-gateway-test-{}-{unique}",
            std::process::id()
        ));
        let identity = CliIdentity {
            id: "test".to_string(),
            name: "Test".to_string(),
            createdAt: 0,
        };
        let paths = GatewayPaths::at(&root, &identity);
        let first = OwnerGuard::acquire_at(paths.clone(), "test").expect("first owner");
        assert!(OwnerGuard::acquire_at(paths.clone(), "test").is_err());
        drop(first);
        let third = OwnerGuard::acquire_at(paths, "test").expect("lock must be released");
        drop(third);
        let _ = fs::remove_dir_all(root);
    }

    /// Device status snapshots round-trip with the identity list, and status
    /// files written before identities were tracked stay readable.
    #[test]
    fn device_status_round_trips_identities() {
        let status = GatewayDeviceStatus {
            pid: 42,
            mode: "gateway".to_string(),
            state: "ready".to_string(),
            started_at: 7,
            socket: "/run/user/1000/operit2/control.sock".to_string(),
            log_path: "/tmp/operit.log".to_string(),
            output_log: "/run/user/1000/operit2/gateway.out".to_string(),
            version: "0.0.0".to_string(),
            commands: 5,
            identities: vec![GatewayIdentityStatus {
                identity_id: "identity-a".to_string(),
                identity_name: "A".to_string(),
                state: "ready".to_string(),
                started_at: 9,
                commands: 3,
            }],
        };
        let bytes = serde_json::to_vec(&status).unwrap();
        let parsed: GatewayDeviceStatus = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(parsed.identities.len(), 1);
        assert_eq!(parsed.identities[0].identity_id, "identity-a");
        assert_eq!(parsed.commands, 5);
        let legacy: GatewayDeviceStatus = serde_json::from_slice(
            br#"{"pid":1,"mode":"gateway","state":"ready","startedAt":1,"socket":"s","logPath":"l","outputLog":"o","version":"v"}"#,
        )
        .unwrap();
        assert!(legacy.identities.is_empty());
        assert_eq!(legacy.commands, 0);
    }

    #[test]
    fn daemon_output_is_trimmed_to_newest_records() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        let root = std::env::temp_dir().join(format!(
            "operit-gateway-trim-{}-{unique}",
            std::process::id()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("gateway.out");
        let line = format!("{}x\n", "y".repeat(4096));
        let records = (GATEWAY_OUT_MAX_BYTES / 4096 as u64 + 64) as usize;
        let body: String = (0..records).map(|index| format!("record-{index} {line}")).collect();
        fs::write(&path, &body).unwrap();

        trim_gateway_output(&path);
        let trimmed = fs::read(&path).unwrap();
        assert!(
            (trimmed.len() as u64) <= GATEWAY_OUT_MAX_BYTES,
            "trimmed output must stay under the cap"
        );
        assert!(trimmed.starts_with(b"gateway output trimmed; oldest records evicted\n"));
        let text = String::from_utf8_lossy(&trimmed);
        assert!(!text.contains("record-0 "), "oldest records must be evicted");
        assert!(
            text.contains(&format!("record-{} ", records - 1)),
            "newest records must survive"
        );

        let before = fs::read(&path).unwrap();
        trim_gateway_output(&path);
        assert_eq!(fs::read(&path).unwrap(), before, "must be a no-op under the cap");
        let _ = fs::remove_dir_all(root);
    }
}
