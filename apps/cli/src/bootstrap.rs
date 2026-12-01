use std::env;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use operit_link::protocol::LinkDeviceInfo;
use operit_core_application::{CoreApplication, CoreApplicationConfig};
use operit_host_api::HostManager::HostManager;
use operit_host_api::{ClipboardHost, HostError, HostResult, ToastHost};
#[cfg(target_os = "linux")]
use operit_host_linux_native::{
    LinuxAudioPlaybackHost as NativeAudioPlaybackHost, LinuxBluetoothHost as NativeBluetoothHost,
    LinuxBrowserAutomationHost as NativeBrowserAutomationHost,
    LinuxFileSystemHost as NativeFileSystemHost,
    LinuxHostRuntimeEventHost as NativeHostRuntimeEventHost,
    LinuxHostRuntimeEventSchedulerHost as NativeHostRuntimeEventSchedulerHost,
    LinuxHostRuntimeTaskSchedulerHost as NativeHostRuntimeTaskSchedulerHost,
    LinuxHttpHost as NativeHttpHost, LinuxManagedRuntimeHost as NativeManagedRuntimeHost,
    LinuxPluginSdkIpcHost as NativePluginSdkIpcHost,
    LinuxRuntimeStorageHost as NativeRuntimeStorageHost,
    LinuxServiceDiscoveryHost as NativeServiceDiscoveryHost,
    LinuxSystemOperationHost as NativeSystemOperationHost, LinuxTerminalHost as NativeTerminalHost,
};
#[cfg(target_os = "macos")]
use operit_host_macos_native::{
    MacosBrowserAutomationHost as NativeBrowserAutomationHost,
    MacosFileSystemHost as NativeFileSystemHost,
    MacosHostRuntimeEventHost as NativeHostRuntimeEventHost,
    MacosHostRuntimeEventSchedulerHost as NativeHostRuntimeEventSchedulerHost,
    MacosHostRuntimeTaskSchedulerHost as NativeHostRuntimeTaskSchedulerHost,
    MacosHttpHost as NativeHttpHost, MacosManagedRuntimeHost as NativeManagedRuntimeHost,
    MacosPluginSdkIpcHost as NativePluginSdkIpcHost,
    MacosRuntimeStorageHost as NativeRuntimeStorageHost,
    MacosServiceDiscoveryHost as NativeServiceDiscoveryHost,
    MacosSystemOperationHost as NativeSystemOperationHost, MacosTerminalHost as NativeTerminalHost,
};
use operit_host_native_common::{NativeHostJavaScriptRuntimeHost, NativeHttpWebVisitHost};
#[cfg(windows)]
use operit_host_windows_native::{
    WindowsAudioPlaybackHost as NativeAudioPlaybackHost,
    WindowsBluetoothHost as NativeBluetoothHost,
    WindowsBrowserAutomationHost as NativeBrowserAutomationHost,
    WindowsFileSystemHost as NativeFileSystemHost,
    WindowsHostRuntimeEventHost as NativeHostRuntimeEventHost,
    WindowsHostRuntimeEventSchedulerHost as NativeHostRuntimeEventSchedulerHost,
    WindowsHostRuntimeTaskSchedulerHost as NativeHostRuntimeTaskSchedulerHost,
    WindowsHttpHost as NativeHttpHost, WindowsManagedRuntimeHost as NativeManagedRuntimeHost,
    WindowsPluginSdkIpcHost as NativePluginSdkIpcHost,
    WindowsRuntimeStorageHost as NativeRuntimeStorageHost,
    WindowsServiceDiscoveryHost as NativeServiceDiscoveryHost,
    WindowsSystemOperationHost as NativeSystemOperationHost,
    WindowsTerminalHost as NativeTerminalHost,
};
use operit_proxy_local::LocalCoreProxy;
use operit_runtime::core::application::OperitApplication::OperitApplication;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
compile_error!("operit2 CLI host is implemented for Windows, Linux, and macOS.");

/// Creates the CLI host manager with the configured runtime and workspace roots.
pub(crate) fn create_cli_host_manager() -> HostManager {
    let (_, runtimeRoot, workspaceRoot) = active_cli_identity();
    create_cli_host_manager_for_roots_with_toast_host(runtimeRoot, workspaceRoot, Arc::new(console_toast))
        .withClipboardHost(Arc::new(console_clipboard))
}

/// Creates the CLI host manager for one explicit identity's storage roots.
///
/// The gateway uses this to assemble additional identities in one process;
/// each identity owns a fully independent host tree.
#[allow(non_snake_case)]
pub(crate) fn create_cli_host_manager_for_identity(identityId: &str) -> Result<HostManager, String> {
    let (_, runtimeRoot, workspaceRoot) = resolve_cli_identity(identityId)?;
    Ok(
        create_cli_host_manager_for_roots_with_toast_host(runtimeRoot, workspaceRoot, Arc::new(console_toast))
            .withClipboardHost(Arc::new(console_clipboard)),
    )
}

/// Installs the Host scheduler used by generated clients without starting a Core.
pub(crate) fn install_cli_client_scheduler() {
    operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(
        NativeHostRuntimeTaskSchedulerHost::new(),
    ));
}

/// Returns the OS host name so CLI Cores on different machines stay distinguishable.
#[allow(non_snake_case)]
fn cliHostName() -> Option<String> {
    gethostname::gethostname().into_string().ok()
}

/// Builds the CLI presentation identity used by pairing and the device space.
#[allow(non_snake_case)]
fn cliDeviceInfo(role: &str) -> LinkDeviceInfo {
    LinkDeviceInfo::nativeCliOnHost(role, cliHostName().as_deref())
}

/// Writes one non-TUI toast into the active CLI terminal.
fn console_toast(message: &str) -> HostResult<()> {
    eprintln!("{message}");
    Ok(())
}

/// Writes one non-TUI clipboard text request to the desktop clipboard.
fn console_clipboard(text: &str) -> HostResult<String> {
    let mut clipboard =
        arboard::Clipboard::new().map_err(|error| HostError::new(error.to_string()))?;
    clipboard
        .set_text(text.to_string())
        .map_err(|error| HostError::new(error.to_string()))?;
    Ok(text.to_string())
}

/// Isolates explicit CLI profiles across all native IPC carriers, and gives
/// short-lived Cores their own instance so they can run next to the gateway/TUI
/// without fighting over the same D-Bus service name.
fn create_cli_plugin_sdk_ipc_host(
    runtimeRoot: &std::path::Path,
) -> Arc<dyn operit_host_api::PluginSdkIpcHost> {
    if env::var_os("OPERIT_PLUGIN_SDK_INSTANCE").is_some_and(|value| !value.is_empty()) {
        return Arc::new(NativePluginSdkIpcHost::new());
    }
    use sha2::{Digest, Sha256};
    let key = format!("{:x}", Sha256::digest(runtimeRoot.as_os_str().as_encoded_bytes()));
    let stableInstance = key[..16].to_string();
    let instance = cli_plugin_sdk_instance_name(&stableInstance, crate::gateway::process_is_owner());
    Arc::new(NativePluginSdkIpcHost::withInstance(&instance))
}

/// The owner keeps the profile-stable service name; every short-lived Core
/// gets a process-unique suffix so concurrent CLI commands never collide.
fn cli_plugin_sdk_instance_name(stable: &str, ownerProcess: bool) -> String {
    if ownerProcess {
        return stable.to_string();
    }
    let pid = std::process::id();
    if stable.is_empty() {
        format!("pid-{pid}")
    } else {
        format!("{stable}-pid-{pid}")
    }
}

/// Creates the CLI host manager with frontend-owned toast presentation.
fn create_cli_host_manager_with_toast_host(toastHost: Arc<dyn ToastHost>) -> HostManager {
    let (_, runtimeRoot, workspaceRoot) = active_cli_identity();
    create_cli_host_manager_for_roots_with_toast_host(runtimeRoot, workspaceRoot, toastHost)
}

/// Creates the CLI host manager for explicit storage roots; every caller that
/// resolves roots through the active identity funnels through here.
fn create_cli_host_manager_for_roots_with_toast_host(
    runtimeRoot: PathBuf,
    workspaceRoot: PathBuf,
    toastHost: Arc<dyn ToastHost>,
) -> HostManager {
    static LEASE: std::sync::OnceLock<operit_host_data_rescue::StorageLease> = std::sync::OnceLock::new();
    LEASE.get_or_init(|| operit_host_data_rescue::StorageLease::acquire(&NativeRuntimeStorageHost::defaultRuntimeRoot(), false)
        .unwrap_or_else(|error| panic!("Storage access denied: {error}")));
    let pluginSdkIpcHost = create_cli_plugin_sdk_ipc_host(&runtimeRoot);
    let archiveStagingHost = Arc::new(operit_host_native_common::NativeArchiveStagingHost::new(
        runtimeRoot.clone(),
    ));
    let runtimeStorageHost = Arc::new(NativeRuntimeStorageHost::new(
        runtimeRoot.clone(),
        workspaceRoot,
    ));
    let runtimeStorageWriteHost = runtimeStorageHost.clone();
    let runtimeSqliteHost = runtimeStorageHost.clone();
    let hostSecretStore: Arc<dyn operit_host_api::HostSecretStore> =
        if env::var("OPERIT_CLI_SECRET_STORE").as_deref() == Ok("file") {
            Arc::new(operit_host_native_common::NativeFileSecretStore(
                runtimeRoot.join("secrets"),
            ))
        } else {
            runtimeStorageHost.clone()
        };
    let mut context = HostManager::withFileSystemWebVisitSystemOperationAndManagedRuntimeHosts(
        Arc::new(NativeFileSystemHost::new()),
        Arc::new(NativeHttpWebVisitHost::new()),
        Arc::new(NativeHttpHost::new()),
        Arc::new(NativeSystemOperationHost::new()),
        Arc::new(NativeManagedRuntimeHost::new()),
        runtimeStorageHost,
        runtimeSqliteHost,
    )
    .withLocalInferenceHost(Arc::new(operit_host_local_inference::NativeLocalInferenceHost::new()))
    .withToastHost(toastHost)
    .withHostSecretStore(hostSecretStore)
    .withTcpHost(Arc::new(operit_host_native_common::NativeTcpHost))
    .withIceHost(Arc::new(operit_host_native_common::NativeIceHost))
    .withHttpServerHost(Arc::new(operit_host_native_common::NativeHttpServerHost))
    .withWebSocketHost(Arc::new(NativeHttpHost::new()))
    .withSerialPortHost(Arc::new(operit_host_native_common::NativeSerialPortHost))
    .withArchiveStagingHost(archiveStagingHost)
    .withRuntimeStorageWriteHost(runtimeStorageWriteHost)
    .withServiceDiscoveryHost(Arc::new(
        NativeServiceDiscoveryHost::default(),
    ));
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        context = context.withTerminalHost(Arc::new(NativeTerminalHost::new()));
    }
    #[cfg(windows)]
    {
        let terminal = if crate::desktop_app_root().is_some() {
            NativeTerminalHost::with_on_demand_powershell(&runtimeRoot)
        } else {
            NativeTerminalHost::new()
        };
        context = context.withTerminalHost(Arc::new(terminal));
    }
    #[cfg(any(target_os = "linux", windows))]
    {
        context = context.withAudioPlaybackHost(Arc::new(NativeAudioPlaybackHost::new()));
        context = context.withBluetoothHost(Arc::new(NativeBluetoothHost::new()));
    }
    #[cfg(target_os = "linux")]
    { context = context.withHostRuntimeEventHost(Arc::new(NativeHostRuntimeEventHost::headless())); }
    #[cfg(not(target_os = "linux"))]
    { context = context.withHostRuntimeEventHost(Arc::new(NativeHostRuntimeEventHost::new())); }
    context = context
        .withHostRuntimeEventSchedulerHost(Arc::new(NativeHostRuntimeEventSchedulerHost::new()));
    context = context
        .withHostRuntimeTaskSchedulerHost(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
    context =
        context.withHostJavaScriptRuntimeHost(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
    context.ownerInteractionScope = runtimeRoot.display().to_string();
    use operit_runtime::services::OwnerBrowserHosts::{OwnerBrowserAutomationHost, OwnerBrowserSessionHost};
    let browserSession = OwnerBrowserSessionHost::withContext(&context);
    context = context.withBrowserSessionHost(Arc::new(browserSession));
    if env::var_os("OPERIT_GATEWAY_PROFILE").is_some() {
        let browser = OwnerBrowserAutomationHost::new(&context)
            .expect("App gateway browser owner requires runtime VFS and storage");
        context = context.withBrowserAutomationHost(Arc::new(browser));
    } else {
        context = context.withBrowserAutomationHost(Arc::new(NativeBrowserAutomationHost::new()));
    }
    context = context.withPluginSdkIpcHost(pluginSdkIpcHost);
    let commandContext = context.clone();
    context.withCoreCommandExecutor(Arc::new(move |args: Vec<String>| {
        let commandContext = commandContext.clone();
        // JS/plugin command futures stay on their owning local runtime; the host boundary awaits a Send receipt.
        let executionContext = operit_tools::ToolExecutionManager::ToolExecutionManager::currentToolRuntimeContext();
        let (mut sender, receiver) = tokio::sync::oneshot::channel();
        let scheduler = commandContext.hostRuntimeTaskSchedulerHost.clone()
            .expect("CLI requires its configured host runtime task scheduler");
        let scheduled = scheduler.scheduleHostRuntimeAsyncTask("cli-core-command", Box::new(move || {
                Box::pin(async move {
                    let command = async move {
                        let output = operit_command_core::run_core_command_with_context(commandContext, &args).await?;
                        persist_cli_storage_config(&output.stdout)?;
                        Ok(output.stdout)
                    };
                    let result = async { match executionContext {
                        Some(context) => operit_tools::ToolExecutionManager::ToolExecutionManager::scopeToolRuntimeContext(context, command).await,
                        None => command.await,
                    } };
                    tokio::select! {
                        biased;
                        _ = sender.closed() => {},
                        result = result => { let _ = sender.send(result); }
                    }
                })
            }));
        Box::pin(async move {
            scheduled.map_err(|error| format!("CLI command scheduling failed: {error}"))?;
            receiver.await.map_err(|error| format!("CLI command ended without a result: {error}"))?
        })
    }))
}

/// Creates the CLI application with the configured runtime and workspace roots.
pub(crate) fn create_cli_application() -> OperitApplication {
    OperitApplication::newWithContext(create_cli_host_manager())
}

/// Starts the unified Core application tree for CLI commands.
pub(crate) async fn create_cli_core_application(
    deviceName: &str,
) -> Result<CoreApplication, String> {
    let mut config = CoreApplicationConfig::new(
        create_cli_host_manager(),
        cliDeviceInfo(deviceName),
    );
    // A short-lived CLI Core running next to the gateway/TUI must not claim
    // the persistent Space sync worker as well.
    if !crate::gateway::process_is_owner() && crate::gateway::owner_is_running() {
        config = config.withSpaceSync(false);
    }
    CoreApplication::start(config).await
}

/// Starts a short-lived CLI Core tree without claiming the persistent sync worker.
pub(crate) async fn create_cli_core_application_without_space_sync(
    deviceName: &str,
) -> Result<CoreApplication, String> {
    create_cli_core_application_with_node_services(deviceName, None).await
}

/// 外围装配可注入核心或测试替身；不在 CLI 中创建另一份配对状态。
pub(crate) async fn create_cli_core_application_with_node_services(
    deviceName: &str,
    services: Option<operit_node_runtime::NodeServices::NodeServices>,
) -> Result<CoreApplication, String> {
    let mut config = CoreApplicationConfig::new(
        create_cli_host_manager(), cliDeviceInfo(deviceName),
    ).withSpaceSync(false);
    if let Some(services) = services { config = config.withNodeServices(services); }
    CoreApplication::start(config).await
}

/// Starts the CLI Core tree after configuring its local client.
pub(crate) async fn create_cli_core_application_configured(
    deviceName: &str,
    configurator: impl FnOnce(&mut LocalCoreProxy) -> Result<(), String> + Send + 'static,
) -> Result<CoreApplication, String> {
    CoreApplication::start(
        CoreApplicationConfig::new(
            create_cli_host_manager(),
            cliDeviceInfo(deviceName),
        )
        .withLocalClientConfigurator(configurator),
    )
    .await
}

/// Starts one explicit identity's Core tree. The gateway calls this lazily
/// when the first request for an identity arrives; each identity owns a fully
/// independent host and storage tree inside the same process.
#[allow(non_snake_case)]
pub(crate) async fn create_cli_core_application_for_identity(
    identityId: &str,
    configurator: impl FnOnce(&mut LocalCoreProxy) -> Result<(), String> + Send + 'static,
) -> Result<CoreApplication, String> {
    CoreApplication::start(
        CoreApplicationConfig::new(
            create_cli_host_manager_for_identity(identityId)?,
            cliDeviceInfo("client"),
        )
        .withLocalClientConfigurator(configurator),
    )
    .await
}

/// Starts the CLI Core tree with a frontend toast host and local-client configuration.
pub(crate) async fn create_cli_core_application_configured_with_toast_host(
    deviceName: &str,
    toastHost: Arc<dyn ToastHost>,
    configurator: impl FnOnce(&mut LocalCoreProxy) -> Result<(), String> + Send + 'static,
) -> Result<CoreApplication, String> {
    CoreApplication::start(
        CoreApplicationConfig::new(
            create_cli_host_manager_with_toast_host(toastHost),
            cliDeviceInfo(deviceName),
        )
        .withLocalClientConfigurator(configurator),
    )
    .await
}

/// Describes one isolated CLI identity stored outside the active runtime root.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct CliIdentity {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) createdAt: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct CliStorageConfig {
    runtimeRoot: PathBuf,
    workspaceRoot: PathBuf,
    activeIdentityId: String,
    identities: Vec<CliIdentity>,
}

impl CliStorageConfig {
    /// Reads the CLI storage configuration used for local runtime startup.
    fn read() -> Self {
        if let Some(profile) = env::var_os("OPERIT_GATEWAY_PROFILE") {
            let config: Self = serde_json::from_str(&profile.into_string()
                .expect("Gateway profile must be UTF-8"))
                .expect("Gateway profile must contain explicit identity and storage roots");
            assert!(config.identities.iter().any(|identity| identity.id == config.activeIdentityId),
                "Gateway profile must name its configured identity");
            return config;
        }
        let path = cli_storage_config_path();
        let content = match fs::read_to_string(&path) {
            Ok(content) => content,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let config = Self::current();
                write_cli_storage_config(&config).unwrap_or_else(|writeError| {
                    panic!(
                        "write initial CLI storage config failed at {}: {writeError}",
                        path.display()
                    )
                });
                return config;
            }
            Err(error) => {
                panic!(
                    "read CLI storage config failed at {}: {error}",
                    path.display()
                )
            }
        };
        serde_json::from_str(&content).unwrap_or_else(|error| {
            panic!(
                "parse CLI storage config failed at {}: {error}",
                path.display()
            )
        })
    }

    /// Builds the current platform storage root configuration.
    fn current() -> Self {
        let runtimeRoot = NativeRuntimeStorageHost::defaultRuntimeRoot();
        let workspaceRoot = NativeRuntimeStorageHost::defaultWorkspaceRoot();
        let dataRoot = runtimeRoot
            .parent()
            .expect("default runtime root must have a parent")
            .to_path_buf();
        assert_eq!(
            workspaceRoot.parent(),
            Some(dataRoot.as_path()),
            "default runtime and workspace roots must share one data root"
        );
        let identity =
            newCliIdentity("Operit".to_string()).expect("initial CLI identity name must be valid");
        Self {
            runtimeRoot,
            workspaceRoot,
            activeIdentityId: identity.id.clone(),
            identities: vec![identity],
        }
    }

    /// Returns the active identity after validating the persisted selection.
    #[allow(non_snake_case)]
    fn activeIdentity(&self) -> &CliIdentity {
        let identityId = self.activeIdentityId.clone();
        self.identities
            .iter()
            .find(|identity| identity.id == identityId)
            .unwrap_or_else(|| panic!("active CLI identity does not exist: {identityId}"))
    }

    /// Resolves runtime and workspace roots owned by the active identity.
    #[allow(non_snake_case)]
    fn activeRoots(&self) -> (PathBuf, PathBuf) {
        let identityId = &self.activeIdentity().id;
        (
            identityRoot(&self.runtimeRoot, identityId),
            identityRoot(&self.workspaceRoot, identityId),
        )
    }
}

/// Returns every configured CLI identity and the active identity id.
pub(crate) fn cli_identities() -> (Vec<CliIdentity>, String) {
    let config = CliStorageConfig::read();
    (config.identities, config.activeIdentityId)
}

/// Returns the explicit base roots that define one gateway storage profile.
pub(crate) fn cli_storage_base_roots() -> (PathBuf, PathBuf) {
    let config = CliStorageConfig::read();
    (config.runtimeRoot, config.workspaceRoot)
}

/// Installs process-owned gateway logs outside every hosted identity's storage.
pub(crate) fn configure_gateway_logging(root: PathBuf) -> Result<(), String> {
    let filesystem = operit_vfs::VisualFileSystem::VisualFileSystem::builtinOnly(
        Arc::new(NativeFileSystemHost::new()), root.clone(), root.join("workspace"));
    operit_util::AppLogger::AppLogger::configure_log_files(Arc::new(filesystem),
        "/operitapp/data/logs/gateway.log".into(), "/operitapp/data/logs/toolpkg.log".into())
}

/// Resolves one identity by id with the storage roots it owns, for the
/// gateway's lazy per-identity assembly.
///
/// Identities created by other frontends (for example the Flutter app) may not
/// be registered in the CLI configuration; any existing identity directory
/// under the configured runtime root is accepted so one gateway can host every
/// identity on the device. A canonical identity id that has no directory yet
/// is also accepted: creating a new identity must assemble its Core before
/// anything exists on disk, and the Core's first bootstrap materializes the
/// storage (the fresh-initialization flow).
#[allow(non_snake_case)]
pub(crate) fn resolve_cli_identity(identityId: &str) -> Result<(CliIdentity, PathBuf, PathBuf), String> {
    if identityId.is_empty() || identityId == "." || identityId == ".."
        || identityId.chars().any(|ch| !ch.is_ascii_alphanumeric() && ch != '-' && ch != '_') {
        return Err("Identity id must be one safe storage component".into());
    }
    let config = CliStorageConfig::read();
    let runtimeRoot = identityRoot(&config.runtimeRoot, identityId);
    let workspaceRoot = identityRoot(&config.workspaceRoot, identityId);
    let identity = CliIdentity {
        id: identityId.to_string(),
        name: identityId.to_string(),
        createdAt: 0,
    };
    if let Some(configured) = config.identities.iter().find(|identity| identity.id == identityId) {
        return Ok((configured.clone(), runtimeRoot, workspaceRoot));
    }
    if runtimeRoot.is_dir() {
        return Ok((identity, runtimeRoot, workspaceRoot));
    }
    if identityId.starts_with("identity-") && identityId.len() > "identity-".len() {
        return Ok((identity, runtimeRoot, workspaceRoot));
    }
    Err(format!("identity does not exist on this device: {identityId}"))
}

/// Returns the selected identity and the runtime/workspace roots it owns.
pub(crate) fn active_cli_identity() -> (CliIdentity, PathBuf, PathBuf) {
    let config = CliStorageConfig::read();
    let identity = config.activeIdentity().clone();
    let (runtimeRoot, workspaceRoot) = config.activeRoots();
    (identity, runtimeRoot, workspaceRoot)
}

/// Creates one isolated CLI identity without changing the active process identity.
pub(crate) fn create_cli_identity(name: String) -> Result<CliIdentity, String> {
    let identity = newCliIdentity(name)?;
    let mut config = CliStorageConfig::read();
    config.identities.push(identity.clone());
    write_cli_storage_config(&config)?;
    Ok(identity)
}

/// Renames one CLI identity while preserving its storage directory id.
pub(crate) fn rename_cli_identity(identityId: &str, name: String) -> Result<(), String> {
    validateIdentityName(&name)?;
    let mut config = CliStorageConfig::read();
    let identity = config
        .identities
        .iter_mut()
        .find(|identity| identity.id == identityId)
        .ok_or_else(|| format!("CLI identity does not exist: {identityId}"))?;
    identity.name = name.trim().to_string();
    write_cli_storage_config(&config)
}

/// Selects the CLI identity used by subsequent commands.
pub(crate) fn select_cli_identity(identityId: &str) -> Result<(), String> {
    let mut config = CliStorageConfig::read();
    if !config
        .identities
        .iter()
        .any(|identity| identity.id == identityId)
    {
        return Err(format!("CLI identity does not exist: {identityId}"));
    }
    config.activeIdentityId = identityId.to_string();
    write_cli_storage_config(&config)
}

/// Returns the physical runtime root owned by the active CLI identity.
pub(crate) fn active_cli_runtime_root() -> PathBuf {
    CliStorageConfig::read().activeRoots().0
}

/// Rewrites local storage migration targets into the active identity directories.
pub(crate) fn scope_cli_storage_command_args(args: &[String]) -> Result<Vec<String>, String> {
    if args.first().map(String::as_str) != Some("storage")
        || args.get(1).map(String::as_str) != Some("migrate")
    {
        return Ok(args.to_vec());
    }
    let identityId = CliStorageConfig::read().activeIdentity().id.clone();
    let mut scoped = args.to_vec();
    let mut index = 2usize;
    while index < scoped.len() {
        match scoped[index].as_str() {
            "--json" => {}
            "--runtime" | "--workspace" => {
                index += 1;
                let root = scoped
                    .get_mut(index)
                    .ok_or_else(|| "storage migrate root is missing".to_string())?;
                let directory = operit_vfs::VfsPath::normalizeWorkspaceBindingPath(&std::env::current_dir().map_err(|error| error.to_string())?.to_string_lossy())?;
                let absolute = operit_vfs::VfsPath::resolveFileToolPath(Some(&directory), root)?;
                let location = operit_vfs::VfsPath::storageLocationPath(&absolute)?;
                *root = operit_vfs::VfsPath::joinVfsPath(&location, &format!("identities/{identityId}"))?;
            }
            argument => {
                return Err(format!("unknown storage migrate argument: {argument}"));
            }
        }
        index += 1;
    }
    Ok(scoped)
}

/// Persists storage roots emitted by the core storage migrate command.
pub(crate) fn persist_cli_storage_config(stdout: &str) -> Result<(), String> {
    let Some(config) = parse_storage_migration_output(stdout)? else {
        return Ok(());
    };
    write_cli_storage_config(&config)
}

/// Persists storage roots returned by structured JSON migration output.
pub(crate) fn persist_cli_storage_config_json(stdout: &str) -> Result<(), String> {
    let value = serde_json::from_str::<serde_json::Value>(stdout.trim())
        .map_err(|error| format!("storage migrate JSON output is invalid: {error}"))?;
    let object = value
        .as_object()
        .ok_or_else(|| "storage migrate JSON output must be an object".to_string())?;
    if object
        .get("storageConfig")
        .and_then(serde_json::Value::as_str)
        != Some("updated")
    {
        return Ok(());
    }
    let runtimeRoot = object
        .get("runtimeRoot")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "storage migrate JSON output missed runtimeRoot".to_string())?;
    let workspaceRoot = object
        .get("workspaceRoot")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "storage migrate JSON output missed workspaceRoot".to_string())?;
    let mut config = CliStorageConfig::read();
    let identityId = config.activeIdentity().id.clone();
    config.runtimeRoot = identityBaseRoot(crate::cli::host_ops::storage_target_native_path(runtimeRoot)?, &identityId)?;
    config.workspaceRoot = identityBaseRoot(crate::cli::host_ops::storage_target_native_path(workspaceRoot)?, &identityId)?;
    write_cli_storage_config(&config)
}

/// Parses storage command output into a startup storage configuration.
fn parse_storage_migration_output(stdout: &str) -> Result<Option<CliStorageConfig>, String> {
    let mut runtimeRoot = None;
    let mut workspaceRoot = None;
    let mut changed = false;
    for line in stdout.lines() {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key {
            "runtimeRoot" => runtimeRoot = Some(value.to_string()),
            "workspaceRoot" => workspaceRoot = Some(value.to_string()),
            "storageConfig" if value == "updated" => changed = true,
            _ => {}
        }
    }
    if !changed {
        return Ok(None);
    }
    let current = CliStorageConfig::read();
    let identityId = current.activeIdentity().id.clone();
    let runtimeRoot = identityBaseRoot(
        crate::cli::host_ops::storage_target_native_path(&runtimeRoot.ok_or_else(|| "storage migrate output missed runtimeRoot".to_string())?)?,
        &identityId,
    )?;
    let workspaceRoot = identityBaseRoot(
        crate::cli::host_ops::storage_target_native_path(&workspaceRoot.ok_or_else(|| "storage migrate output missed workspaceRoot".to_string())?)?,
        &identityId,
    )?;
    Ok(Some(CliStorageConfig {
        runtimeRoot,
        workspaceRoot,
        activeIdentityId: current.activeIdentityId,
        identities: current.identities,
    }))
}

/// Creates one validated CLI identity record.
#[allow(non_snake_case)]
fn newCliIdentity(name: String) -> Result<CliIdentity, String> {
    validateIdentityName(&name)?;
    Ok(CliIdentity {
        id: format!("identity-{}", Uuid::new_v4().simple()),
        name: name.trim().to_string(),
        createdAt: operit_host_api::TimeUtils::currentTimeMillis(),
    })
}

/// Validates one user-visible CLI identity name.
#[allow(non_snake_case)]
fn validateIdentityName(name: &str) -> Result<(), String> {
    let normalized = name.trim();
    if normalized.is_empty() {
        return Err("CLI identity name must not be empty".to_string());
    }
    if normalized.chars().count() > 80 {
        return Err("CLI identity name must not exceed 80 characters".to_string());
    }
    if normalized.chars().any(char::is_control) {
        return Err("CLI identity name must not contain control characters".to_string());
    }
    Ok(())
}

/// Appends the canonical identity directory segments to one base root.
#[allow(non_snake_case)]
fn identityRoot(baseRoot: &std::path::Path, identityId: &str) -> PathBuf {
    baseRoot.join("identities").join(identityId)
}

/// Extracts the configured base root from one active identity root.
#[allow(non_snake_case)]
fn identityBaseRoot(identityPath: PathBuf, identityId: &str) -> Result<PathBuf, String> {
    let identityDirectory = identityPath
        .file_name()
        .and_then(std::ffi::OsStr::to_str)
        .ok_or_else(|| "identity storage path has no final directory".to_string())?;
    if identityDirectory != identityId {
        return Err(format!(
            "identity storage path must end with the active identity id: {identityId}"
        ));
    }
    let identitiesDirectory = identityPath
        .parent()
        .ok_or_else(|| "identity storage path has no identities directory".to_string())?;
    if identitiesDirectory.file_name() != Some(std::ffi::OsStr::new("identities")) {
        return Err("identity storage path must be inside an identities directory".to_string());
    }
    identitiesDirectory
        .parent()
        .map(std::path::Path::to_path_buf)
        .ok_or_else(|| "identity storage path has no base root".to_string())
}

/// Writes the CLI storage configuration file.
fn write_cli_storage_config(config: &CliStorageConfig) -> Result<(), String> {
    let path = cli_storage_config_path();
    let parent = path
        .parent()
        .expect("CLI storage config path must include parent directory");
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let content = serde_json::to_string_pretty(config).map_err(|error| error.to_string())?;
    fs::write(path, content).map_err(|error| error.to_string())
}

/// Returns the CLI storage configuration file path.
fn cli_storage_config_path() -> PathBuf {
    cli_config_dir().join("storage.json")
}

/// Returns the CLI configuration directory.
fn cli_config_dir() -> PathBuf {
    // Isolate CLI profiles without changing HOME (which also selects the
    // macOS login Keychain and unrelated platform credentials).
    if let Some(path) = env::var_os("OPERIT_CLI_CONFIG_DIR").filter(|path| !path.is_empty()) {
        return PathBuf::from(path);
    }
    #[cfg(windows)]
    {
        let appdata = env::var_os("APPDATA").expect("APPDATA is required for Operit2 CLI config");
        return PathBuf::from(appdata).join("Operit2").join("cli");
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(xdg_config_home) = env::var_os("XDG_CONFIG_HOME") {
            return PathBuf::from(xdg_config_home).join("operit2");
        }
        let home = env::var_os("HOME").expect("HOME is required for Operit2 CLI config");
        return PathBuf::from(home).join(".config").join("operit2");
    }
    #[cfg(target_os = "macos")]
    {
        let home = env::var_os("HOME").expect("HOME is required for Operit2 CLI config");
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("Operit2")
            .join("cli");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_tools::tools::AIToolHandler::AIToolHandler;
    use operit_tools::tools::ToolResultDataClasses::ToolResultData;
    use operit_tools::ToolExecutionManager::{AITool, ToolParameter};

    #[test]
    fn short_lived_cores_get_a_process_unique_plugin_sdk_instance() {
        assert_eq!(cli_plugin_sdk_instance_name("", true), "");
        assert_eq!(cli_plugin_sdk_instance_name("profile", true), "profile");
        let short_lived = cli_plugin_sdk_instance_name("profile", false);
        assert!(short_lived.starts_with("profile-pid-"));
        assert_ne!(short_lived, "profile");
        assert!(cli_plugin_sdk_instance_name("", false).starts_with("pid-"));
    }

    #[tokio::test(flavor = "current_thread")]
    async fn direct_terminal_tool_chain_executes_visible_terminal() {
        let application = create_cli_application();
        let mut handler = application.toolHandler.clone();
        handler.registerDefaultTools();

        #[cfg(windows)]
        let (sessionName, command, expectedOutput) = (
            "direct-tool-visible-powershell",
            "Write-Output direct-tool-ok",
            "direct-tool-ok",
        );
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        let (sessionName, command, expectedOutput) = (
            "direct-tool-visible-linux",
            "printf 'direct-tool-ok\\n'; [ -t 0 ] && echo tty=yes || echo tty=no",
            "direct-tool-ok\ntty=yes",
        );

        let createResult = handler
            .executeTool(AITool {
                name: "create_terminal_session".to_string(),
                parameters: vec![ToolParameter {
                    name: "session_name".to_string(),
                    value: sessionName.to_string(),
                }],
            })
            .await;
        assert!(createResult.success, "{:?}", createResult.error);
        let sessionId = match createResult.result {
            ToolResultData::TerminalSessionCreationResultData(data) => data.sessionId,
            data => panic!("create result data type mismatch: {}", data.toJson()),
        };

        let executeResult = handler
            .executeTool(AITool {
                name: "execute_in_terminal_session".to_string(),
                parameters: vec![
                    ToolParameter {
                        name: "session_id".to_string(),
                        value: sessionId.clone(),
                    },
                    ToolParameter {
                        name: "command".to_string(),
                        value: command.to_string(),
                    },
                    ToolParameter {
                        name: "timeout_ms".to_string(),
                        value: "3000".to_string(),
                    },
                ],
            })
            .await;
        assert!(executeResult.success, "{:?}", executeResult.error);
        match executeResult.result {
            ToolResultData::TerminalCommandResultData(data) => {
                assert_eq!(data.output, expectedOutput);
                assert_eq!(data.exitCode, 0);
                assert_eq!(data.timedOut, false);
            }
            data => panic!("execute result data type mismatch: {}", data.toJson()),
        }

        let screenResult = handler
            .executeTool(AITool {
                name: "get_terminal_session_screen".to_string(),
                parameters: vec![ToolParameter {
                    name: "session_id".to_string(),
                    value: sessionId,
                }],
            })
            .await;
        assert!(screenResult.success, "{:?}", screenResult.error);
        match screenResult.result {
            ToolResultData::TerminalSessionScreenResultData(data) => {
                assert_eq!(data.commandRunning, false);
                assert!(!data.content.is_empty());
            }
            data => panic!("screen result data type mismatch: {}", data.toJson()),
        }
    }
}

/// Returns native roots for offline rescue without constructing the CLI Host manager.
pub(crate) fn rescue_default_runtime() -> PathBuf { NativeRuntimeStorageHost::defaultRuntimeRoot() }

/// Reads explicit CLI storage roots without creating missing configuration or identities.
pub(crate) fn rescue_roots() -> Result<operit_host_data_rescue::RescueRoots, String> {
    let bytes = fs::read(cli_storage_config_path()).map_err(|error| error.to_string())?;
    let config: CliStorageConfig = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    Ok(operit_host_data_rescue::RescueRoots { runtime_root: config.runtimeRoot, workspace_root: config.workspaceRoot, cli_config_root: Some(cli_config_dir()) })
}

/// Returns the CLI configuration directory for an explicitly selected damaged-config rescue.
pub(crate) fn rescue_config_root() -> PathBuf { cli_config_dir() }

/// Opens maintenance with the same explicitly selected secret contract as normal CLI profiles.
pub(crate) fn rescue_session(default_runtime: PathBuf, root: &std::path::Path) -> Result<operit_host_data_rescue::NativeRescueSession, String> {
    if env::var("OPERIT_CLI_SECRET_STORE").as_deref() == Ok("file") {
        return operit_host_data_rescue::NativeRescueSession::open_file_secrets(default_runtime);
    }
    let secrets = Arc::new(NativeRuntimeStorageHost::new(root.to_path_buf(), root.with_file_name("workspaces")));
    operit_host_data_rescue::NativeRescueSession::open(default_runtime, Some(secrets))
}

