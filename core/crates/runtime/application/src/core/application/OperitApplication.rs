use crate::core::application::ApplicationUpdate::{
    ApplicationUpdatePlan, ApplicationUpdateInfo, ApplicationUpdateInstallResult, ApplicationUpdateProgress,
    ApplicationUpdateNetwork,
};
use crate::core::chat::AIMessageManager::AIMessageManager;
use crate::core::chat::ChatMessageSync::ChatMessageSync;
use crate::core::chat::ChatRuntimeHolder::ChatRuntimeHolder;
use crate::core::events::RuntimeEvent::RuntimeEvent;
use crate::data::preferences::ApiPreferences::ApiPreferences;
use crate::data::preferences::GitHubAuthPreferences::GitHubAuthPreferences;
use crate::data::preferences::PreferenceSpaceMerge;
use crate::data::preferences::ThemeConfigManager::ThemeConfigManager;
use crate::plugins::toolpkg::ToolPkgAiProviderRegistry::ToolPkgAiProviderRegistry;
use crate::plugins::toolpkg::ToolPkgAppLifecycleHookBridge::ToolPkgAppLifecycleHookBridge;
use crate::plugins::toolpkg::ToolPkgChatComposerSlotBridge::ToolPkgChatComposerSlotBridge;
use crate::plugins::toolpkg::ToolPkgHookBridgeSupport::ToolPkgBridgeRuntime;
use crate::plugins::toolpkg::ToolPkgInputMenuToggleBridge::ToolPkgInputMenuToggleBridge;
use crate::plugins::PluginRegistry::PluginRegistry;
use crate::services::ChatBackupDirectoryService::{ChatBackupDirectoryService, ChatBackupPreview};
use crate::services::ProviderCheckinService::ProviderCheckinService;
use crate::services::ProviderRuntimeSupportService::ProviderRuntimeSupportService;
use crate::services::ToolPkgProviderAuthService::ToolPkgProviderAuthService;
use crate::services::ToolRuntimeSupportService::ToolRuntimeSupportService;
use crate::core::application::ExtensionCatalogSupport::{
    ExtensionCatalogDiagnostic, ExtensionCatalogSnapshot, ExtensionCatalogUpdateCheck,
};
#[cfg(feature = "javascript")]
use operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost;
use operit_host_api::HostManager::{
    setDefaultHostRuntimeTaskSchedulerHost, setDefaultHttpHost, setDefaultSerialPortHost,
    setDefaultWebSocketHost, HostManager,
};
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_host_api::{HostRuntimeEventRegistration, HostRuntimeTaskSchedulerHost};
#[cfg(feature = "javascript")]
use operit_js_bridge::javascript::JsExecutionProvider::HostJsExecutionProvider;
use operit_providers::chat::llmprovider::ModelConfigConnectionTester::ModelConnectionTestReport;
use operit_providers::market::MarketStatsApiService::MarketStatsApiService;
use operit_providers::runtime_support::ProviderRuntimeContext;
use operit_store::sync::SqlChatSyncStore::{SqlChatSyncStore, CHAT_SYNC_DOMAIN};
use operit_store::CoreNodeBindingStore::{CoreNodeBindingStore, BINDING_SYNC_DOMAIN};
use operit_store::NetworkControlStore::{NetworkControlStore, NETWORK_CONTROL_SYNC_DOMAIN};
use operit_store::PluginStorage::{self, PLUGIN_STORAGE_SYNC_DOMAIN};
use operit_store::PreferencesDataStore::{Flow, StateFlow};
use operit_store::PreferenceMerge::applyIndependentOperations;
use operit_store::RuntimeFileSyncStore::{
    RuntimeFileSyncReference, RuntimeFileSyncStore, RUNTIME_FILE_SYNC_DOMAIN,
};
use operit_plugin_theme::ThemeValidationReceipt;
use operit_store::RuntimeStorageHost::{
    installDefaultHostSecretStoreIfAbsent,
    installDefaultRuntimeSqliteHostIfAbsent, installDefaultRuntimeStorageHostIfAbsent,
};
use operit_store::RuntimeStorePaths::RuntimeStorePaths;
use operit_store::SyncOperationStore::{
    compactSyncOperations, SyncOperation, SyncOperationKnowledge,
    SyncOperationSemantics, SyncOperationStore, SyncReceipt,
};
use sha2::{Digest, Sha256};
use crate::core::application::StorageUsage::{StorageUsage, StorageAction, StorageScanProgress, ScanMonitor};
use operit_vfs::VisualFileSystem::VisualFileSystem;
use operit_tools::runtime_support::ToolRuntimeDependencies;
use operit_tools::tools::mcp_runtime::plugins::MCPStarter::MCPStarter;
use operit_tools::tools::PackageLoadingProgress::{
    completePluginLoadingSession, observePluginLoadingProgress, showPluginLoading,
};

use operit_tools::tools::mcp_runtime::MCPRepository::MCPRepository;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use operit_tools::tools::skill_runtime::SkillRepository::SkillRepository;
use operit_tools::tools::AIToolHandler::AIToolHandler;
pub use operit_tools::tools::PackageLoadingProgress::{PluginLoadingItem, PluginLoadingProgress};
use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;

use std::collections::BTreeMap;
use std::sync::Arc;
use arc_swap::ArcSwap;
use tokio::sync::Mutex as AsyncMutex;

/// One in-memory asset handed to the preview surface. It is not a library
/// record and is never written by the preview API.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemePreviewAsset {
    pub path: String,
    /// Theme media crosses the CoreLink boundary as MessagePack bin data.
    /// Without this annotation serde treats `Vec<u8>` as an integer array,
    /// while the generated Dart proxy correctly expects `Uint8List`/bin.
    #[serde(with = "serde_bytes")]
    pub bytes: Vec<u8>,
}

/// Receipt for the preview phase. It deliberately carries no selection or
/// persistence result.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemePreviewReceipt {
    pub validation: ThemeValidationReceipt,
    pub theme_id: String,
    pub version: String,
    pub theme_json: String,
    pub assets: Vec<ThemePreviewAsset>,
}

use operit_util::AppLogger::AppLogger;
use operit_util::OperitPaths;


/// Owns process-wide runtime initialization and exposes host-facing application operations.
pub struct OperitApplication {
    pub appStartupTimeMs: i64,
    pub hostManager: HostManager,
    pub chatRuntimeHolder: Arc<AsyncMutex<ChatRuntimeHolder>>,
    chatMessageSync: Arc<ChatMessageSync>,
    pub toolRuntimeDependencies: ToolRuntimeDependencies,
    pub toolHandler: AIToolHandler,
    pub toolPkgBridgeRuntime: ToolPkgBridgeRuntime,
    pub providerRuntimeContext: ProviderRuntimeContext,
    toolPkgProviderAuthService: ToolPkgProviderAuthService,
    pub initialized: bool,
    pub(super) applicationUpdate: super::ApplicationUpdate::ApplicationUpdateManager,
    storageScan: ScanMonitor,
    extensionChanges: Option<operit_store::SyncAppliedChanges::SyncAppliedSubscription>,
    scheduledChatDelivery: Arc<crate::services::ToolRuntimeSupportService::RuntimeToolSupport>,
    hostRuntimeEventRegistration: Option<Arc<dyn HostRuntimeEventRegistration>>,
}

impl OperitApplication {
    /// Creates a marketplace client that retains this application's credentials and HTTP owner.
    pub fn marketStatsApiService(&self) -> MarketStatsApiService {
        MarketStatsApiService::new(
            Arc::new(GitHubAuthPreferences::withStorage(self.hostManager.runtimeStorageHost.clone().expect("Marketplace requires runtime storage"))),
            self.hostManager.httpHost.clone().expect("Marketplace requires HTTP"),
        )
    }

    /// Creates an application around a supplied host manager and installs shared host defaults.
    #[allow(non_snake_case)]
    pub fn newWithContext(mut hostManager: HostManager) -> Self {
        operit_util::performance::core_started();
        if let (Some(terminal), Some(storage)) = (hostManager.terminalHost.clone(), hostManager.runtimeStorageHost.clone()) {
            let registry = Arc::new(operit_host_api::ProfileTerminalHost::ProfileTerminalHost::new(terminal, storage));
            hostManager.terminalHost = Some(Arc::new(crate::services::PublishingTerminalHost::RuntimeSessionPublishingTerminalHost::new(registry)));
        }
        if let Some(runtimeStorageHost) = hostManager.runtimeStorageHost.clone() {
            let filesystem = Arc::new(hostManager.vfs().expect("Runtime VFS must be configured for logging"));
            AppLogger::install_log_files_if_absent(
                filesystem,
                "/operitapp/data/logs/operit.log".into(),
                "/operitapp/data/logs/toolpkg.log".into(),
            );
            if !installDefaultRuntimeStorageHostIfAbsent(runtimeStorageHost) {
                AppLogger::w(
                    "OperitApplication",
                    "another application already owns the process-default runtime storage host; this instance relies on its own explicit hosts",
                );
            }
        }
        if let Some(runtimeSqliteHost) = hostManager.runtimeSqliteHost.clone() {
            if !installDefaultRuntimeSqliteHostIfAbsent(runtimeSqliteHost) {
                AppLogger::w(
                    "OperitApplication",
                    "another application already owns the process-default runtime sqlite host; this instance relies on its own explicit hosts",
                );
            }
        }
        if let Some(hostSecretStore) = hostManager.hostSecretStore.clone() {
            if !installDefaultHostSecretStoreIfAbsent(hostSecretStore) {
                AppLogger::w(
                    "OperitApplication",
                    "another application already owns the process-default host secret store; this instance relies on its own explicit hosts",
                );
            }
        }
        if let Some(httpHost) = hostManager.httpHost.clone() {
            setDefaultHttpHost(httpHost);
        }
        if let Some(webSocketHost) = hostManager.webSocketHost.clone() {
            setDefaultWebSocketHost(webSocketHost);
        }
        if let Some(discoveryHost) = hostManager.serviceDiscoveryHost.clone() {
            operit_host_api::HostManager::setDefaultServiceDiscoveryHost(discoveryHost);
        }
        if let Some(host) = hostManager.httpServerHost.clone() {
            operit_host_api::HostManager::setDefaultHttpServerHost(host);
        }
        if let Some(host) = hostManager.tcpHost.clone() {
            operit_host_api::HostManager::setDefaultTcpHost(host);
        }
        if let Some(serialPortHost) = hostManager.serialPortHost.clone() {
            setDefaultSerialPortHost(serialPortHost);
        }
        if let Some(taskSchedulerHost) = hostManager.hostRuntimeTaskSchedulerHost.clone() {
            setDefaultHostRuntimeTaskSchedulerHost(taskSchedulerHost);
        }
        #[cfg(feature = "javascript")]
        setDefaultHostJavaScriptRuntimeHost(
            hostManager
                .hostJavaScriptRuntimeHost
                .clone()
                .expect("JavaScript runtime requires a HostJavaScriptRuntimeHost"),
        );
        let chatFilesystem = Arc::new(hostManager.vfs().expect("Chat runtime requires VFS"));
        let chatRuntimeHolder = Arc::new(AsyncMutex::new(ChatRuntimeHolder::new(
            chatFilesystem.clone(),
            hostManager.runtimeStorageHost.clone().expect("Chat runtime requires storage"),
            hostManager.runtimeSqliteHost.clone().expect("Chat runtime requires SQLite"),
        )));
        let runtimeToolSupport =
            ToolRuntimeSupportService::create(hostManager.clone(), chatRuntimeHolder.clone());
        #[cfg(feature = "javascript")]
        let toolRuntimeDependencies = ToolRuntimeDependencies::new(
            runtimeToolSupport.clone(),
            Arc::new(HostJsExecutionProvider::new()),
        );
        let toolHandler = AIToolHandler::new(hostManager.clone(), toolRuntimeDependencies.clone());
        let toolPkgBridgeRuntime =
            ToolPkgBridgeRuntime::new(toolHandler.clone(), hostManager.clone());
        let packageManager = toolHandler.getOrCreatePackageManager();
        let storage = hostManager.runtimeStorageHost.clone()
            .expect("Provider runtime requires runtime storage");
        ToolPkgAiProviderRegistry::bind(&storage, &packageManager);
        let toolPkgProviderAuthService = ToolPkgProviderAuthService::new(packageManager, storage.clone());
        ToolPkgProviderAuthService::registerShared(&toolPkgProviderAuthService);
        let providerRuntimeContext = ProviderRuntimeSupportService::create(
            toolHandler.clone(),
            toolPkgProviderAuthService.clone(),
            storage.clone(),
        );
        runtimeToolSupport
            .bindRuntimeServices(toolHandler.clone(), providerRuntimeContext.clone())
            .expect("tool runtime services must bind exactly once");
        let mut initializedChatRuntimeHolder = ChatRuntimeHolder::newWithRuntimeDependencies(
            Arc::downgrade(&chatRuntimeHolder),
            chatFilesystem,
            toolHandler.clone(),
            providerRuntimeContext.clone(),
        );
        initializedChatRuntimeHolder.bindMossWorkers(runtimeToolSupport.mossWorkers.clone());
        runtimeToolSupport
            .bindChatProcessingState(initializedChatRuntimeHolder.processingState())
            .expect("tool runtime must bind live chat processing state exactly once");
        runtimeToolSupport
            .bindChatHistoryManager(
                initializedChatRuntimeHolder
                    .chatHistoryManager()
                    .expect("initialized chat runtime must expose its actual main record manager")
                    .clone(),
            )
            .expect("tool runtime must bind the canonical chat record manager exactly once");
        *chatRuntimeHolder
            .try_lock()
            .expect("new chat runtime holder must be unlocked") = initializedChatRuntimeHolder;
        Self {
            applicationUpdate: super::ApplicationUpdate::ApplicationUpdateManager::new(),
            storageScan: ScanMonitor::new(),
            appStartupTimeMs: 0,
            hostManager,
            chatRuntimeHolder,
            chatMessageSync: Arc::default(),
            toolRuntimeDependencies,
            toolHandler,
            toolPkgBridgeRuntime,
            providerRuntimeContext,
            toolPkgProviderAuthService,
            initialized: false,
            hostRuntimeEventRegistration: None,
            extensionChanges: None,
            scheduledChatDelivery: runtimeToolSupport,
        }
    }

    /// Shares live services for a command without creating a second runtime or lifecycle.
    /// Each invocation owns its dispatch view so nested tool calls need no application lock.
    #[allow(non_snake_case)]
    pub fn sharedCoreCommandRuntime(&self) -> Self {
        Self {
            applicationUpdate: self.applicationUpdate.clone(),
            storageScan: self.storageScan.clone(),
            appStartupTimeMs: self.appStartupTimeMs,
            hostManager: self.hostManager.clone(),
            chatRuntimeHolder: self.chatRuntimeHolder.clone(),
            chatMessageSync: self.chatMessageSync.clone(),
            toolRuntimeDependencies: self.toolRuntimeDependencies.clone(),
            toolHandler: self.toolHandler.clone(),
            toolPkgBridgeRuntime: self.toolPkgBridgeRuntime.clone(),
            providerRuntimeContext: self.providerRuntimeContext.clone(),
            toolPkgProviderAuthService: self.toolPkgProviderAuthService.clone(),
            initialized: self.initialized,
            // The original application remains the sole lifecycle/subscription owner.
            extensionChanges: None,
            scheduledChatDelivery: self.scheduledChatDelivery.clone(),
            hostRuntimeEventRegistration: None,
        }
    }

    /// Builds the virtual file system backed by the configured runtime hosts.
    fn runtimeFileSystem(&self) -> Result<VisualFileSystem, String> {
        self.hostManager.vfs()
    }

    /// Ensures a mapped directory exists through the configured file-system host.
    fn ensureHostDirectory(&self, path: &std::path::Path) -> Result<(), String> {
        self.runtimeFileSystem()?.makeDirectory(&path.to_string_lossy(), true)
    }

    /// Initializes persistent stores, prompt managers, tool handlers, plugins, and runtime events.
    #[allow(non_snake_case)]
    pub fn onCreate(&mut self) -> Result<(), String> {
        super::NodeIdentityReplacement::complete(self.hostManager.runtimeStorageHost.clone()
            .ok_or("Runtime storage is required for node identity initialization")?)?;
        self.appStartupTimeMs = currentTimeMillis();
        AppLogger::v("OperitApplication", "runtime initialization start");
        if let Some(storage) = self.hostManager.runtimeStorageHost.clone() {
            if let Err(error) = PreferenceSpaceMerge::prepareLayout(storage) {
                AppLogger::e(
                    "PreferenceLayout",
                    &format!("Preference layout migration incomplete: {error}"),
                );
            }
        }
        self.configureOpenMpEnvironment();
        self.cleanOnExitPath()?;
        let cacheStorage = self.hostManager.runtimeStorageHost.clone().ok_or("Missing runtime storage")?;
        if let Err(error) = operit_vfs::FileCache::FileCache::new(cacheStorage).and_then(|cache| cache.onStartup()) {
            AppLogger::w("OperitApplication", &format!("Startup cache cleanup failed: {error}"));
        }
        let databaseStartedAt = currentTimeMillis();
        self.ensureWorkManagerInitialized();
        AIMessageManager::initialize(&self.aiToolHandler());
        self.initializeJsonSerializer();
        self.initializeAppLanguage();
        self.initAndroidPermissionPreferences();
        operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(
            self.hostManager
                .runtimeSqliteHost
                .clone()
                .ok_or("Application runtime SQLite is unavailable")?,
            RuntimeStorePaths::default(),
        )
        .map_err(|error| error.to_string())?;
        crate::data::preferences::ThemeAppearanceMigration::migrate(
            self.hostManager.runtimeStorageHost.clone().ok_or("Application runtime storage is unavailable")?,
        )
        .map_err(|error| error.to_string())?;
        self.preloadDatabase();
        AppLogger::v(
            "OperitApplication",
            &format!(
                "database preload done elapsedMs={}",
                currentTimeMillis() - databaseStartedAt
            ),
        );
        let mut toolHandler = self.toolHandler.clone();
        let toolRegistrationStartedAt = currentTimeMillis();
        AppLogger::v("OperitApplication", "default tool registration start");
        toolHandler.registerDefaultTools();
        AppLogger::v(
            "OperitApplication",
            &format!(
                "default tool registration done elapsedMs={}",
                currentTimeMillis() - toolRegistrationStartedAt
            ),
        );
        let pluginInitializationStartedAt = currentTimeMillis();
        AppLogger::v("OperitApplication", "built-in plugin initialization start");
        PluginRegistry::initializeBuiltins(self.toolPkgBridgeRuntime.clone());
        crate::plugins::toolpkg::ToolPkgPromptHookBridge::bindApplicationChatHookBridges(
            self.toolPkgBridgeRuntime.clone(),
            &self.providerRuntimeContext,
        );
        self.dispatchPluginLoading()?;
        self.scheduledChatDelivery.startScheduledChatDelivery()?;
        AppLogger::v(
            "OperitApplication",
            &format!(
                "built-in plugin initialization done elapsedMs={}",
                currentTimeMillis() - pluginInitializationStartedAt
            ),
        );
        ToolPkgAppLifecycleHookBridge::dispatchEvent(
            &self.toolPkgBridgeRuntime,
            operit_plugin_sdk::toolpkg::ToolPkgCommonPluginConstants::TOOLPKG_EVENT_APPLICATION_ON_CREATE,
            serde_json::json!({
                "extras": {
                    "startupTimeMs": self.appStartupTimeMs,
                    "elapsedMs": currentTimeMillis() - self.appStartupTimeMs,
                }
            }),
        );
        let runtimeEventRegistrationStartedAt = currentTimeMillis();
        AppLogger::v("OperitApplication", "host runtime event registration start");
        self.hostRuntimeEventRegistration =
            crate::services::RuntimeEventIngressService::RuntimeEventIngressService::startHostRuntimeEventSupport(
                self.hostManager.clone(),
                self.toolPkgBridgeRuntime.clone(),
            )?
            .map(Arc::from);
        AppLogger::v(
            "OperitApplication",
            &format!(
                "host runtime event registration done elapsedMs={}",
                currentTimeMillis() - runtimeEventRegistrationStartedAt
            ),
        );
        self.extensionChanges = crate::services::ExtensionRuntimeService::start(
            self.hostManager.clone(),
            self.toolHandler.clone(),
        );
        crate::services::ModelCatalogService::startKeepingFresh(
            self.hostManager
                .runtimeStorageHost
                .clone()
                .expect("Model catalog requires the runtime storage host"),
        );
        self.initialized = true;
        AppLogger::i(
            "OperitApplication",
            &format!(
                "runtime initialization done elapsedMs={}",
                currentTimeMillis() - self.appStartupTimeMs
            ),
        );
        Ok(())
    }

    /// Delivers one normalized host event to registered ToolPkg host-event hooks.
    #[allow(non_snake_case)]
    pub fn ingestRuntimeEvent(&self, event: RuntimeEvent) -> serde_json::Value {
        crate::services::RuntimeEventIngressService::RuntimeEventIngressService::getInstance(
            &self.hostManager,
            self.toolPkgBridgeRuntime.clone(),
        )
        .ingestEvent(event)
    }

    /// Applies host-specific OpenMP environment setup before runtime services start.
    #[allow(non_snake_case)]
    pub fn configureOpenMpEnvironment(&self) {}

    /// Ensures background work infrastructure is available for runtime tasks.
    #[allow(non_snake_case)]
    pub fn ensureWorkManagerInitialized(&self) {}

    /// Registers JSON serialization rules used by generated bridge payloads.
    #[allow(non_snake_case)]
    pub fn initializeJsonSerializer(&self) {}

    /// Initializes application language resources before user-facing services are created.
    #[allow(non_snake_case)]
    pub fn initializeAppLanguage(&self) {}

    /// Initializes platform permission preference state used by Android-facing tools.
    #[allow(non_snake_case)]
    pub fn initAndroidPermissionPreferences(&self) {}

    /// Touches database-backed services early so schema setup happens during startup.
    #[allow(non_snake_case)]
    pub fn preloadDatabase(&self) {}

    /// Schedules the single initial package and MCP load and returns its submission error.
    #[allow(non_snake_case)]
    pub fn initMcpPlugins(&self) -> Result<(), String> {
        self.dispatchPluginLoading()
    }

    /// Claims and schedules the owning initial load task that publishes canonical registry readiness.
    fn dispatchPluginLoading(&self) -> Result<(), String> {
        crate::data::preferences::BuiltinPluginPreferences::initialize(
            self.hostManager
                .runtimeStorageHost
                .clone()
                .ok_or("Plugin startup requires runtime storage")?,
        )?;
        let packageManager = self.toolHandler.getOrCreatePackageManager();
        let readiness = {
            let manager = packageManager.load_full();
            if !manager.claimInitialPackageRegistryLoad()? {
                return Ok(());
            }
            manager.packageRegistryReadiness()
        };
        let taskScheduler = self
            .hostManager
            .hostRuntimeTaskSchedulerHost
            .clone()
            .ok_or_else(|| {
                let error =
                    "runtime task scheduler host must be configured for plugin startup".to_string();
                readiness.fail(error.clone());
                error
            })?;
        let hostManager = self.hostManager.clone();
        let taskReadiness = readiness.clone();
        let startup = move || {
            Box::pin(async move {
                let loadingGeneration = showPluginLoading();
                AppLogger::trace("PluginStartup", &format!(
                    "event=registry_start generation={loadingGeneration}",
                ));
                let loadOutcome = RuntimePackageManager::reloadRegistry(packageManager).await;
                if let Err(error) = loadOutcome {
                    taskReadiness.fail(error.clone());
                    completePluginLoadingSession(loadingGeneration);
                    AppLogger::e("OperitApplication", &error);
                    return;
                }
                AppLogger::trace("PluginStartup", &format!(
                    "event=registry_ready generation={loadingGeneration}",
                ));
                let mcpStorage = hostManager
                    .runtimeStorageHost
                    .clone()
                    .expect("Plugin startup requires the runtime storage host");
                let starter = MCPStarter::new(hostManager.clone());
                let timeoutSeconds = ApiPreferences::withStorage(mcpStorage)
                    .getMcpStartupTimeoutSeconds()
                    .expect("api preferences must provide mcp startup timeout seconds");
                AppLogger::trace("PluginStartup", &format!(
                    "event=mcp_start generation={loadingGeneration} timeoutSeconds={timeoutSeconds}",
                ));
                let (started, total, status) = starter
                    .startAllDeployedPluginsWithTimeout(timeoutSeconds)
                    .await;
                AppLogger::trace("PluginStartup", &format!(
                    "event=mcp_complete generation={loadingGeneration} started={started} total={total} status={status:?}",
                ));
                completePluginLoadingSession(loadingGeneration);
                // Vendor check-ins (签到) need the plugin registry, so the loop starts once it is ready.
                if let Err(error) = ProviderCheckinService::getInstance(&hostManager).startAutoLoop(&hostManager) {
                    AppLogger::e("ProviderCheckin", &format!("auto check-in loop failed to start: {error}"));
                }
            }) as std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>
        };
        taskScheduler
            .scheduleHostRuntimeAsyncTask("operit-plugin-startup", Box::new(startup))
            .map_err(|error| {
                let error = error.to_string();
                readiness.fail(error.clone());
                error
            })
    }

    /// Observes package and plugin loading overlay progress.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn pluginLoadingProgressFlow(&self) -> StateFlow<PluginLoadingProgress> {
        observePluginLoadingProgress()
    }

    /// Hides the package and plugin loading overlay without stopping the load session.
    #[allow(non_snake_case)]
    pub fn skipPluginLoading(&self) {
        operit_tools::tools::PackageLoadingProgress::skipPluginLoading();
    }

    /// Returns the initialized tool handler owned by this runtime.
    #[allow(non_snake_case)]
    pub fn aiToolHandler(&self) -> AIToolHandler {
        self.toolHandler.clone()
    }

    /// Creates workspace access using this runtime's existing file-tool routing.
    pub fn workspaceService(&self) -> crate::services::WorkspaceService::WorkspaceService {
        crate::services::WorkspaceService::WorkspaceService::new(&self.hostManager, self.toolHandler.clone())
    }

    /// Creates an MCP repository with this runtime's host and tool support.
    #[allow(non_snake_case)]
    pub fn mcpRepository(&self) -> MCPRepository {
        MCPRepository::getInstance(&self.hostManager, self.toolHandler.runtimeSupport())
    }

    /// Imports portable A2A connection definitions into the extension/package registry.
    #[allow(non_snake_case)]
    pub fn importA2AConfig(&self, configJson: String) -> impl std::future::Future<Output = Result<Vec<String>, String>> + 'static {
        let manager = self.packageManager();
        let host = self.hostManager.clone();
        async move {
            let ids = operit_tools::tools::a2a::A2ARepository::A2ARepository::new(host)?.import(&configJson)?;
            RuntimePackageManager::edit(&manager, |owner| owner.reloadA2APackages()).await;
            Ok(ids)
        }
    }

    /// Reads the saved connection manifest for editing or export.
    #[allow(non_snake_case)]
    pub fn getA2AConfig(&self, id: String) -> Result<String, String> {
        let config = operit_tools::tools::a2a::A2ARepository::A2ARepository::new(self.hostManager.clone())?.config(&id)?;
        serde_json::to_string(&config).map_err(|e| e.to_string())
    }

    /// Fetches and validates an Agent Card before the user saves a connection.
    #[allow(non_snake_case)]
    pub fn discoverA2AAgent(
        &self,
        configJson: String,
    ) -> impl std::future::Future<Output = Result<String, String>> + 'static {
        let repository = operit_tools::tools::a2a::A2ARepository::A2ARepository::new(self.hostManager.clone());
        async move {
            let config = serde_json::from_str(&configJson).map_err(|e| e.to_string())?;
            let config = repository?.discover(config).await?;
            serde_json::to_string(&config).map_err(|e| e.to_string())
        }
    }

    /// Enables or disables an installed A2A package through its canonical owner record.
    #[allow(non_snake_case)]
    pub fn setA2AEnabled(&self, id: String, enabled: bool) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let manager = self.packageManager();
        let host = self.hostManager.clone();
        async move {
            operit_tools::tools::a2a::A2ARepository::A2ARepository::new(host)?.set_enabled(&id, enabled)?;
            RuntimePackageManager::edit(&manager, |owner| owner.reloadA2APackages()).await;
            Ok(())
        }
    }

    /// Deletes an A2A installation and removes its package tools.
    #[allow(non_snake_case)]
    pub fn deleteA2A(&self, id: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let manager = self.packageManager();
        let host = self.hostManager.clone();
        async move {
            operit_tools::tools::a2a::A2ARepository::A2ARepository::new(host)?.delete(&id)?;
            RuntimePackageManager::edit(&manager, |owner| owner.reloadA2APackages()).await;
            Ok(())
        }
    }

    /// Executes the same A2A operations used by the installed package's tools.
    #[allow(non_snake_case)]
    pub fn invokeA2A(
        &self,
        id: String,
        operation: String,
        argumentsJson: String,
    ) -> impl std::future::Future<Output = Result<String, String>> + 'static {
        let repository = operit_tools::tools::a2a::A2ARepository::A2ARepository::new(self.hostManager.clone());
        async move {
            let arguments = serde_json::from_str(&argumentsJson).map_err(|e| e.to_string())?;
            let result = repository?.invoke(&id, &operation, arguments).await?;
            serde_json::to_string(&result).map_err(|e| e.to_string())
        }
    }

    /// Creates a skill repository with this runtime's host and tool support.
    #[allow(non_snake_case)]
    pub fn skillRepository(&self) -> SkillRepository {
        SkillRepository::getInstance(&self.hostManager, self.toolHandler.runtimeSupport())
    }

    /// Observes extension catalog changes from both local operations and device-space synchronization.
    #[allow(non_snake_case)]
    pub fn extensionCatalogRevisionFlow(&self) -> StateFlow<i64> {
        operit_store::ExtensionStore::catalogRevisionFlow()
    }

    /// Returns one normalized local catalog for the redesigned package manager.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn getExtensionCatalogSnapshot(
        &self,
    ) -> impl std::future::Future<Output = Result<ExtensionCatalogSnapshot, String>> + 'static {
        super::ExtensionCatalogSupport::run(self.toolHandler.clone(), "operit-extension-catalog", super::ExtensionCatalogSupport::snapshot)
    }

    /// Checks installed marketplace entries against their latest published versions.
    #[allow(non_snake_case)]
    pub fn checkExtensionCatalogUpdates(
        &self,
    ) -> impl std::future::Future<Output = Result<Vec<ExtensionCatalogUpdateCheck>, String>> + 'static {
        let tools = self.toolHandler.clone();
        async move { super::ExtensionCatalogSupport::check_updates(&tools).await }
    }

    /// Deletes one package-manager diagnostic after the redesigned card confirms it.
    #[allow(non_snake_case)]
    pub fn deleteExtensionCatalogDiagnostic(
        &self,
        diagnostic: ExtensionCatalogDiagnostic,
    ) -> impl std::future::Future<Output = Result<bool, String>> + 'static {
        let manager = self.packageManager();
        async move {
            super::ExtensionCatalogSupport::delete_diagnostic(&manager, diagnostic).await
        }
    }

    /// Cleans up one inactive local copy without uninstalling the shared owner.
    #[allow(non_snake_case)]
    pub fn deleteShadowedExtension(&self, kind: String, id: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let store = self.extensionStore();
        let sqlite = self.hostManager.runtimeSqliteHost.clone();
        super::ExtensionCatalogSupport::run(self.toolHandler.clone(), "operit-delete-shadowed-extension", move |_| {
            store.deleteShadowedExtension(&kind, &id, sqlite.ok_or("Extension mutation requires runtime SQLite")?)
        })
    }

    /// Lists explicit installation scopes, including subpackages that inherit their container scope.
    #[allow(non_snake_case)]
    pub fn getExtensionScopes(&self, kind: String) -> Result<BTreeMap<String, String>, String> {
        super::ExtensionCatalogSupport::extension_scopes(&self.toolHandler, &kind)
    }

    /// Moves an existing extension; local MCP is rejected by the owning store before content changes.
    #[allow(non_snake_case)]
    pub fn setExtensionScope(&self, kind: String, id: String, scope: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let manager = self.packageManager();
        if kind == "skill" { self.skillRepository().getAvailableSkillPackages(); }
        let store = self.extensionStore();
        let sqlite = self.hostManager.runtimeSqliteHost.clone();
        async move {
            match kind.as_str() {
                "package" => RuntimePackageManager::edit(&manager, |owner| owner.setPackageScope(&id, &scope)).await,
                "skill" => {
                    store.moveScope(&kind, &id, &scope, sqlite.ok_or("Extension mutation requires runtime SQLite")?)
                }
                "mcp" | "a2a" => store.moveScope(&kind, &id, &scope, sqlite.ok_or("Extension mutation requires runtime SQLite")?),
                _ => Err(format!("Unknown extension kind: {kind}")),
            }
        }
    }

    /// Opens the extension store through this application's own runtime storage host.
    fn extensionStore(&self) -> operit_store::ExtensionStore::ExtensionStore {
        operit_store::ExtensionStore::ExtensionStore::new(
            self.hostManager
                .runtimeStorageHost
                .clone()
                .expect("Extension scopes require the runtime storage host"),
        )
    }

    /// Creates an input menu bridge backed by this application's tool package runtime.
    #[allow(non_snake_case)]
    pub fn inputMenuToggleBridge(&self) -> ToolPkgInputMenuToggleBridge {
        ToolPkgInputMenuToggleBridge::new(self.toolPkgBridgeRuntime.clone())
    }

    /// Creates a host-composed chat composer slot bridge.
    #[allow(non_snake_case)]
    pub fn chatComposerSlotBridge(&self) -> ToolPkgChatComposerSlotBridge {
        ToolPkgChatComposerSlotBridge::new(self.toolPkgBridgeRuntime.clone())
    }

    /// Creates an independent theme manager over this application's actual ordinary preference host.
    #[allow(non_snake_case)]
    pub fn themeConfigManager(&self) -> Result<ThemeConfigManager, String> {
        let storageHost = self.hostManager.runtimeStorageHost.clone().ok_or_else(|| {
            "RuntimeStorageHost is not registered for theme configuration".to_string()
        })?;
        Ok(ThemeConfigManager::new(storageHost))
    }

    /// Returns the shared package manager owned by the initialized tool handler.
    #[allow(non_snake_case)]
    pub fn packageManager(&self) -> Arc<ArcSwap<RuntimePackageManager>> {
        self.toolHandler.getOrCreatePackageManager()
    }

    /// Downloads and imports a market artifact entirely inside Core, not through UI byte buffers.
    #[allow(non_snake_case)]
    pub fn installMarketArtifact(
        &self,
        assetId: String,
        fileName: String,
        expectedSha256: String,
    ) -> impl std::future::Future<Output = Result<String, String>> + 'static {
        let tools = self.toolHandler.clone();
        let host = self.hostManager.clone();
        async move { super::MarketInstallSupport::install_artifact(&host, &tools, assetId, fileName, expectedSha256).await }
    }

    /// Returns marketplace entry/version markers for plugins that are still installed.
    #[allow(non_snake_case)]
    pub fn getInstalledMarketVersions(&self) -> Result<BTreeMap<String, String>, String> {
        super::MarketInstallSupport::installed_versions(self)
    }

    /// Installs a market entry and persists its successfully installed version in Core.
    #[allow(non_snake_case)]
    pub fn installMarketEntry(
        &self,
        entryId: String,
        versionId: Option<String>,
    ) -> impl std::future::Future<Output = Result<String, String>> + 'static {
        let tools = self.toolHandler.clone();
        let host = self.hostManager.clone();
        async move { super::MarketInstallSupport::install_entry(&host, &tools, &entryId, versionId.as_deref()).await }
    }

    /// Returns package names enabled in this application runtime.
    pub fn active_package_names(&self) -> Vec<String> {
        self.toolHandler
            .getOrCreatePackageManager().load_full()
            .getActivePackageNames()
    }

    /// Waits for the canonical package snapshot and reads providers for this Core.
    #[allow(non_snake_case)]
    pub fn getProviderCatalogEntries(
        &self,
    ) -> impl std::future::Future<Output = Result<Vec<operit_model::ModelConfigData::ProviderCatalogEntry>, String>> + 'static {
        let packageManager = self.packageManager();
        let models = self.toolPkgProviderAuthService.modelConfig();
        async move {
            let readiness = packageManager.load_full()
                .packageRegistryReadiness();
            readiness.wait_until_ready().await?;
            let mut providers = models.getProviderCatalogEntries().map_err(|error| error.to_string())?;
            let active = ToolPkgAiProviderRegistry::activeEntries(
                &*packageManager.load_full(),
            )?;
            providers.extend(active.into_iter().map(|entry| entry.intoCatalogEntry()));
            Ok(providers)
        }
    }

    /// Creates a provider profile atomically, including its selected plugin auth method and key.
    #[allow(non_snake_case)]
    pub fn createProviderProfile(
        &self,
        provider: operit_model::ModelConfigData::ProviderProfile,
    ) -> Result<operit_model::ModelConfigData::ProviderProfile, String> {
        self.toolPkgProviderAuthService.modelConfig()
            .createProviderProfile(provider)
            .map_err(|error| error.to_string())
    }

    /// Lists provider models through the active provider runtime. ToolPkg providers use
    /// their registered JavaScript service; built-in providers retain the existing route.
    #[allow(non_snake_case)]
    pub fn getAvailableProviderModels(
        &self,
        providerId: String,
    ) -> impl std::future::Future<Output = Result<Vec<operit_model::ModelConfigData::AvailableProviderModel>, String>> + 'static {
        let runtime = self.providerRuntimeContext.clone();
        let models = self.toolPkgProviderAuthService.modelConfig();
        async move {
            models.getAvailableProviderModelsWithRuntime(&providerId, runtime)
                .await
                .map_err(|error| error.to_string())
        }
    }

    /// Generation choices share the LLM provider identity, never a second credential.
    pub fn generationModels(&self) -> Result<serde_json::Value, String> {
        self.toolPkgProviderAuthService.modelConfig().generationChoices().map_err(|e| e.to_string())
    }

    pub fn selectGenerationModel(&self, kind: String, providerId: String, modelId: String) -> Result<(), String> {
        self.toolPkgProviderAuthService.modelConfig().selectGeneration(&kind, &providerId, &modelId)
            .map_err(|e| e.to_string())
    }

    /// Only the local editor can confirm a candidate. Chat tools only stage previews.
    pub fn mossAvatar(&self, command: serde_json::Value)
        -> impl std::future::Future<Output = Result<serde_json::Value, String>> + 'static {
        let models = self.toolPkgProviderAuthService.modelConfig();
        let runtime = self.toolHandler.runtimeSupport();
        let jobs = self.scheduledChatDelivery.avatarMotion.clone();
        async move { crate::services::MossAvatar::edit(models, command, runtime, jobs).await }
    }

    pub fn mossAvatarBytes(&self, asset: String) -> Result<Vec<u8>, String> {
        let models = self.toolPkgProviderAuthService.modelConfig();
        crate::services::MossAvatar::read(&models, &asset).map(|media| media.bytes)
    }

    pub fn importMossAvatar(&self, slot: String, bytes: Vec<u8>) -> Result<serde_json::Value, String> {
        let models = self.toolPkgProviderAuthService.modelConfig();
        crate::services::MossAvatar::import(&models, &slot, bytes)
    }

    /// Synchronizes provider models through the active provider runtime.
    #[allow(non_snake_case)]
    pub fn syncProviderModels(
        &self,
        providerId: String,
    ) -> impl std::future::Future<Output = Result<operit_model::ModelConfigData::ProviderModelSyncResult, String>> + 'static {
        let runtime = self.providerRuntimeContext.clone();
        let models = self.toolPkgProviderAuthService.modelConfig();
        async move {
            models.syncProviderModelsWithRuntime(&providerId, runtime)
                .await
                .map_err(|error| error.to_string())
        }
    }

    /// Tests one model connection using this application's provider runtime.
    pub fn test_model_connection(
        &self,
        provider_id: String,
        model_id: String,
    ) -> impl std::future::Future<Output = Result<ModelConnectionTestReport, String>> + 'static
    {
        let runtime = self.providerRuntimeContext.clone();
        let models = self.toolPkgProviderAuthService.modelConfig();
        async move {
            models
                .testModelConnection(&provider_id, &model_id, runtime)
                .await
                .map_err(|error| error.to_string())
        }
    }

    /// Tests one draft credential through this application's provider runtime without saving it.
    pub fn test_provider_api_key(
        &self,
        provider: operit_model::ModelConfigData::ProviderProfile,
        key_id: String,
    ) -> impl std::future::Future<Output = Result<operit_model::ApiKeyInfo::ApiKeyInfo, String>> + 'static {
        let runtime = self.providerRuntimeContext.clone();
        let models = self.toolPkgProviderAuthService.modelConfig();
        async move {
            models.testProviderApiKey(provider, &key_id, runtime)
                .await.map_err(|error| error.to_string())
        }
    }

    /// Returns public authorization state for one saved ToolPkg provider profile.
    #[allow(non_snake_case)]
    pub fn getToolPkgProviderAuthStatus(
        &self,
        providerId: String,
    ) -> impl std::future::Future<Output = Result<crate::services::ToolPkgProviderAuthService::ToolPkgProviderAuthStatus, String>> + 'static {
        let auth = self.toolPkgProviderAuthService.clone();
        async move { auth.getAuthStatus(&providerId).await }
    }

    /// Starts a Core-owned ToolPkg provider browser or device-code authorization session.
    #[allow(non_snake_case)]
    pub fn startToolPkgProviderAuth(
        &self,
        providerId: String,
    ) -> impl std::future::Future<Output = Result<crate::services::ToolPkgProviderAuthService::ToolPkgProviderAuthSession, String>> + 'static {
        let auth = self.toolPkgProviderAuthService.clone();
        async move { auth.startAuth(providerId).await }
    }

    /// Completes one browser callback or one Core-rate-limited device-code poll.
    #[allow(non_snake_case)]
    pub fn completeToolPkgProviderAuth(
        &self,
        sessionId: String,
        code: Option<String>,
    ) -> impl std::future::Future<Output = Result<crate::services::ToolPkgProviderAuthService::ToolPkgProviderAuthStatus, String>> + 'static {
        let auth = self.toolPkgProviderAuthService.clone();
        async move { auth.completeAuth(sessionId, code).await }
    }

    /// Cancels a pending ToolPkg provider authorization session.
    #[allow(non_snake_case)]
    pub fn cancelToolPkgProviderAuth(&self, sessionId: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let auth = self.toolPkgProviderAuthService.clone();
        async move { auth.cancelAuth(&sessionId).await }
    }

    /// Clears the selected ToolPkg provider's node-local credential and pending sessions.
    #[allow(non_snake_case)]
    pub fn clearToolPkgProviderAuth(&self, providerId: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let auth = self.toolPkgProviderAuthService.clone();
        async move { auth.clearAuth(&providerId).await }
    }

    /// Checks the installed client using shared Rust release/channel/target rules.
    pub fn checkApplicationUpdate(
        &self,
    ) -> impl std::future::Future<Output = Result<Option<ApplicationUpdateInfo>, String>> + 'static {
        let manager = self.applicationUpdate.clone();
        let context = self.hostManager.clone();
        async move { manager.check(context).await }
    }

    /// Observes host download progress without exposing URLs or native file paths.
    pub fn applicationUpdateProgressFlow(&self) -> StateFlow<ApplicationUpdateProgress> {
        self.applicationUpdate.progress()
    }

    /// Observes local connectivity and network cost without platform logic in clients.
    pub fn applicationUpdateNetworkFlow(&self) -> StateFlow<ApplicationUpdateNetwork> {
        crate::services::RuntimeEventIngressService::RuntimeEventIngressService::updateNetworkFlow()
    }

    /// Downloads the selected release and returns an opaque native receipt.
    pub fn downloadApplicationUpdate(
        &self,
        version: String,
    ) -> impl std::future::Future<Output = Result<String, String>> + 'static {
        let manager = self.applicationUpdate.clone();
        let context = self.hostManager.clone();
        async move { manager.download(version, context).await }
    }

    /// Lists supported manual transports, including the original GitHub source.
    pub fn applicationUpdateSources(&self) -> Vec<String> {
        operit_util::UpdateSources::downloadSources()
    }

    /// Applies an explicit source after the previous transfer has stopped.
    pub fn selectApplicationUpdateSource(&self, source: Option<String>) -> Result<(), String> {
        self.applicationUpdate.selectSource(source)
    }

    /// Returns a validated full-package URL for the installed client's target.
    pub fn applicationUpdateDownloadUrl(&self, version: String, source: Option<String>) -> Result<String, String> {
        self.applicationUpdate.downloadUrl(version, source)
    }

    /// Calculates full and incremental availability before starting a transfer.
    pub fn planApplicationUpdate(&self, version: String) -> impl std::future::Future<Output = Result<ApplicationUpdatePlan, String>> + 'static {
        let manager = self.applicationUpdate.clone();
        let context = self.hostManager.clone();
        async move { manager.plan(version, context).await }
    }

    /// Verifies a selected old original against the authenticated patch declaration.
    pub fn supplyApplicationUpdateBase(&self, version: String, sourcePath: String) -> impl std::future::Future<Output = Result<ApplicationUpdatePlan, String>> + 'static {
        let manager = self.applicationUpdate.clone();
        let context = self.hostManager.clone();
        async move { manager.supplyBase(version, sourcePath, context) }
    }

    /// Selects the available full package after the user declines to supply an original.
    pub fn selectApplicationUpdateFull(&self, version: String) -> Result<ApplicationUpdatePlan, String> {
        self.applicationUpdate.chooseFull(version)
    }

    /// Cancels the current package download or import operation.
    pub fn cancelApplicationUpdateDownload(&self) {
        self.applicationUpdate.cancel();
    }

    /// Resolves the receipt inside core and prepares installation through the local host.
    pub fn installApplicationUpdate(
        &self,
        receipt: String,
    ) -> impl std::future::Future<Output = Result<ApplicationUpdateInstallResult, String>> + 'static {
        let manager = self.applicationUpdate.clone();
        let context = self.hostManager.clone();
        async move { manager.install(receipt, context).await }
    }

    /// Returns the Cargo package version compiled into the runtime crate.
    #[allow(non_snake_case)]
    pub fn coreVersion(&self) -> String {
        crate::CORE_VERSION.to_string()
    }

    /// Returns structured in-memory application log entries.
    #[allow(non_snake_case)]
    pub fn logEntries(&self) -> serde_json::Value {
        AppLogger::entries_json()
    }

    /// Reads the application log file as text.
    #[allow(non_snake_case)]
    pub fn logText(&self) -> impl std::future::Future<Output = Result<String, String>> + 'static {
        AppLogger::text()
    }

    /// Reads the package-manager log file as text.
    #[allow(non_snake_case)]
    pub fn packageLogText(&self) -> impl std::future::Future<Output = Result<String, String>> + 'static {
        AppLogger::package_text()
    }

    /// Returns the active application log file path.
    #[allow(non_snake_case)]
    pub fn logFilePath(&self) -> Result<String, String> {
        AppLogger::get_log_file_path()
    }

    /// Returns the active package-manager log file path.
    #[allow(non_snake_case)]
    pub fn packageLogFilePath(&self) -> Result<String, String> {
        AppLogger::get_package_log_file_path()
    }

    /// Returns the user-visible Operit root directory path.
    #[allow(non_snake_case)]
    pub fn operitRootPath(&self) -> Result<String, String> {
        let path = OperitPaths::operitRootDir()?;
        self.ensureHostDirectory(&path)?;
        Ok(path.to_string_lossy().into_owned())
    }

    /// Returns the directory used for exported user artifacts.
    #[allow(non_snake_case)]
    pub fn exportsPath(&self) -> Result<String, String> {
        let path = OperitPaths::exportsDir()?;
        self.ensureHostDirectory(&path)?;
        Ok(path.to_string_lossy().into_owned())
    }

    /// Observes actual file counts and bytes as the latest storage scan advances.
    pub fn storageScanProgressFlow(&self) -> StateFlow<StorageScanProgress> {
        self.storageScan.progress.clone()
    }

    /// Scans the local runtime and owned workspaces only on demand.
    pub fn storageUsage(&self) -> impl std::future::Future<Output = Result<StorageUsage, String>> + 'static {
        StorageAction::Inspect.run(&self.hostManager, self.storageScan.clone())
    }

    /// Updates the budget for the next launch without removing current downloads.
    pub fn setFileCacheLimit(&self, limitMiB: i64) -> impl std::future::Future<Output = Result<StorageUsage, String>> + 'static {
        StorageAction::Resize(limitMiB).run(&self.hostManager, self.storageScan.clone())
    }

    /// Clears disposable files only and refreshes the storage overview.
    pub fn clearFileCache(&self) -> impl std::future::Future<Output = Result<StorageUsage, String>> + 'static {
        StorageAction::Clear.run(&self.hostManager, self.storageScan.clone())
    }

    /// Returns the persistent, capacity-managed temporary file directory.
    #[allow(non_snake_case)]
    pub fn cleanOnExitPath(&self) -> Result<String, String> {
        let path = OperitPaths::cleanOnExitDir()?;
        self.ensureHostDirectory(&path)?;
        Ok(path.to_string_lossy().into_owned())
    }

    /// Clears the current runtime log files.
    #[allow(non_snake_case)]
    pub fn resetLogs(&self) -> impl std::future::Future<Output = ()> + 'static {
        AppLogger::reset_log_file()
    }

    /// Advertises exact durable receipts and separately reports unapplied data.
    #[allow(non_snake_case)]
    pub fn syncClock(&self) -> impl std::future::Future<Output = Result<serde_json::Value, String>> + 'static {
        let app = self.sharedCoreCommandRuntime();
        async move {
            let started = currentTimeMillis();
            let storage = app
                .hostManager
                .runtimeStorageHost
                .clone()
                .ok_or("RuntimeStorageHost is not registered for persistent sync")?;
            let mut errors = PreferenceSpaceMerge::prepare(storage);
            let managedFiles = app.runtimeWorkspaceFileSyncStore()?;
            if let Err(error) = managedFiles.inventory().await.materializeDeferred() {
                errors.push(format!("workspace materialization: {error}"));
            }
            let store = app.runtimeSyncOperationStore()?;
            errors.extend(store.publishPreferenceOutboxes().map_err(|error| error.to_string())?);
            if errors.is_empty() {
                app.sealExpiredTransactions(started).await?;
            }
            let prepared = currentTimeMillis();
            let registry = app.transactionSourceRegistry()?;
            let summary = store.synchronizationSummary(app.chatSyncClock()).map_err(|e|e.to_string())?;
            let summarized = currentTimeMillis();
            let (receipt,failures) = registry.receipt()?;
            let received = currentTimeMillis();
            errors.extend(failures);
            let pending = store.applicationOperations().map_err(|e|e.to_string())?;
            let mut states = BTreeMap::<&str, &SyncOperation>::new();
            for operation in pending.iter().filter(|op|op.domain == RUNTIME_FILE_SYNC_DOMAIN) {
                if states.get(operation.entityId.as_str()).is_none_or(|current|
                    operit_store::Transaction::Revision::fromOperation(operation) > operit_store::Transaction::Revision::fromOperation(current)) {
                    states.insert(&operation.entityId, operation);
                }
            }
            let mut blobs = BTreeMap::new();
            for reference in managedFiles.deferredBlobs()? {
                blobs.insert(reference.contentHash.clone(), reference);
            }
            for operation in states.into_values() {
                if !store.shouldApplyOperation(operation).map_err(|e|e.to_string())? { continue; }
                if operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore::owns(operation) && !managedFiles.wantsBlob(operation)? { continue; }
                match RuntimeFileSyncStore::requiredBlob(operation) {
                    Ok(Some(reference)) => {
                        operit_util::AppLogger::AppLogger::trace("CoreSyncTrace", &format!(
                            "sync_clock.blob hash={} bytes={} source=pending-op op={} entity={}",
                            syncTraceHashPrefix(&reference.contentHash), reference.size, operation.opId, operation.entityId));
                        blobs.insert(reference.contentHash.clone(), reference);
                    }
                    Ok(None) => {}
                    Err(error) => errors.push(format!("pending blob op={}: {error}", operation.opId)),
                }
            }
            let planned = currentTimeMillis();
            let blobCount = blobs.len();
            let mut result = serde_json::to_value(&receipt).map_err(|error| error.to_string())?;
            app.chatMessageSync.advertise(&receipt, &mut result);
            result["stateSummary"] = serde_json::json!(format!("digest:{summary}"));
            result["pending"] = serde_json::json!(pending.len());
            result["pendingOperationIds"] = serde_json::json!(pending.into_iter().map(|op|op.opId).collect::<Vec<_>>());
            result["pendingBlobs"] = serde_json::to_value(blobs.into_values().collect::<Vec<_>>())
                .map_err(|error| error.to_string())?;
            result["errors"] = serde_json::json!(errors);
            let finished = currentTimeMillis();
            operit_util::AppLogger::AppLogger::trace("CoreSyncTrace", &format!(
                "sync_clock.done prepareMs={} summaryMs={} receiptMs={} pendingMs={} encodeMs={} blobs={blobCount} elapsedMs={}",
                prepared - started, summarized - prepared, received - summarized,
                planned - received, finished - planned, finished - started));
            Ok(result)
        }
    }

    /// Rebuilds local synchronization transactions from the current materialized business data.
    pub fn syncResetTransactions(&self) -> impl std::future::Future<Output = Result<serde_json::Value, String>> + 'static {
        let app = self.sharedCoreCommandRuntime();
        async move {
            let journal = app.runtimeSyncOperationStore()?;
            let reservation = app.runtimeWorkspaceFileSyncStore()?.reserveInventory().await;
            let _application = journal.lockApplication().await;
            let errors = journal.publishPreferenceOutboxes().map_err(|e|e.to_string())?;
            if !errors.is_empty() { return Err(errors.join("\n")); }
            let schema = PreferenceSpaceMerge::schema();
            let pending = journal.pendingOperations().map_err(|e|e.to_string())?;
            let owners = app.transactionRegistry(&schema,&pending)?.reset_transactions()?;
            let files = reservation.begin().resetTransactions()?;
            AppLogger::i("TransactionSync", &format!("sync_transactions.reset owners={owners} files={files}"));
            Ok(serde_json::json!({"owners":owners,"files":files}))
        }
    }

    /// Stages a fresh local node identity for activation by the next application startup.
    pub fn prepareNodeIdentityReplacement(&self) -> Result<String, String> {
        super::NodeIdentityReplacement::prepare(self.hostManager.runtimeStorageHost.clone()
            .ok_or("Runtime storage is required for node identity replacement")?)
    }

    /// Compares the materialized datasets after their ordinary transaction exchange.
    pub fn syncConsistency(&self) -> Result<serde_json::Value, String> {
        self.consistencyManifest()
    }

    /// Export a live or sealed snapshot relative to the receiver's verified coverage.
    pub fn syncReadSnapshot(&self, source: serde_json::Value, superseded: Option<serde_json::Value>) -> Result<serde_json::Value, String> {
        let base = superseded.map(serde_json::from_value).transpose().map_err(|e| e.to_string())?;
        self.exportConsistencySnapshot(serde_json::from_value(source).map_err(|e| e.to_string())?, false, base)
    }

    /// Advertise the receiver partitions for the same transport in both directions.
    pub fn syncReadCoverage(&self, source: serde_json::Value) -> Result<serde_json::Value, String> {
        self.exportConsistencySnapshot(serde_json::from_value(source).map_err(|e| e.to_string())?, true, None)
    }

    /// Stage the verified original without publishing a receipt or changing live SQL rows.
    pub fn syncStageInitialization(&self, operation: serde_json::Value, coverage: serde_json::Value,
        delta: serde_json::Value) -> Result<(), String> {
        self.runtimeFileSyncStore()?.stageInitialization(
            &serde_json::from_value(operation).map_err(|e|e.to_string())?,
            &serde_json::from_value(coverage).map_err(|e|e.to_string())?,
            &serde_json::from_value(delta).map_err(|e|e.to_string())?)
    }

    /// Apply the verified authority at the captured version.
    pub fn syncRepairSnapshot(&self, owner: serde_json::Value, expected: String, reference: serde_json::Value) -> impl std::future::Future<Output = Result<bool, String>> + 'static {
        let app = self.sharedCoreCommandRuntime();
        async move {
            app.repairConsistencySnapshot(serde_json::from_value(owner).map_err(|e| e.to_string())?, &expected,
                serde_json::from_value(reference).map_err(|e| e.to_string())?).await
        }
    }

    /// Reads the live SQL clock without repeating schema setup or compaction on every probe.
    fn chatSyncClock(&self) -> Result<operit_store::SyncOperationStore::SyncClock, String> {
        self.toolRuntimeDependencies.runtime_support().chatHistoryManager()?
            .syncClock().map_err(|error| error.to_string())
    }

    /// Returns the same change boundary carried by the ordinary synchronization receipt.
    #[allow(non_snake_case)]
    pub fn syncClockDigest(&self) -> Result<serde_json::Value, String> {
        let digest = self.runtimeSyncOperationStore()?.synchronizationSummary(self.chatSyncClock()).map_err(|e|e.to_string())?;
        Ok(serde_json::json!({"digest":digest}))
    }

    /// Explicit execution-device selection authorizes this chat's downloads.
    /// The pending count is diagnostic; the subscription outlives the handoff.
    #[allow(non_snake_case)]
    pub fn syncPrepareChatFiles(&self, chatId: String) -> impl std::future::Future<Output = Result<usize, String>> + 'static {
        let app = self.sharedCoreCommandRuntime();
        async move { app.workspaceService().prepareChatFileSync(chatId).await }
    }

    /// Capture the chat file receipt without borrowing the proxy receiver across admission.
    #[allow(non_snake_case)]
    pub fn syncChatFileBoundary(&self, chatId: String) -> impl std::future::Future<Output = Result<serde_json::Value, String>> + 'static {
        let app = self.sharedCoreCommandRuntime();
        async move { app.workspaceService().chatFileSyncBoundary(chatId).await }
    }

    /// Exports missing operations while reporting independently unavailable storage engines.
    #[allow(non_snake_case)]
    pub fn syncOperationsSince(
        &self, clock: serde_json::Value, domains: Vec<String>, limit: usize,
    ) -> Result<serde_json::Value,String> {
        let include_progress = clock.get("includeProgress").and_then(serde_json::Value::as_bool) == Some(true);
        let handoff = clock["handoff"] == true;
        let chatBases = self.chatMessageSync.peerBases(&clock);
        let receipt: SyncReceipt = serde_json::from_value(clock).map_err(|e|e.to_string())?;
        receipt.validate()?;
        let registry = self.transactionSourceRegistry()?;
        let mut inventory = include_progress.then(Default::default);
        let files = self.runtimeFileSyncStore()?;
        let mut owners = BTreeMap::new();
        let (operations,failures) = registry.export(&receipt,&domains,limit,inventory.as_mut(), |operation| {
            owners.insert(operation.opId.clone(), registry.target(&operation)?);
            let operation = match operation.domain.as_str() {
                CHAT_SYNC_DOMAIN => self.chatMessageSync.export(operation, &receipt, &chatBases)?,
                _ => operation,
            };
            files.prepareTransactionForTransport(operation)
        })?;
        let (mut ids, progress_errors) = inventory.unwrap_or_default();
        let remaining = (include_progress && progress_errors.is_empty() && failures.is_empty())
            .then_some(ids.len());
        // A page of the right size can still omit an original when writes race the export.
        // Compare identities here so the inventory never crosses the link.
        let covered = handoff && remaining.is_some() && ids.len() == operations.len()
            && operations.iter().all(|op| ids.remove(&op.opId)) && registry.skipped()?.is_empty();
        let operations = operations.into_iter().map(SyncOperation::intoValue)
            .collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
        let mut report = serde_json::json!({"remaining":remaining, "inventoryCovered":covered,
            "progressErrors":progress_errors,"errors":failures,"owners":owners});
        report["operations"] = serde_json::Value::Array(operations);
        Ok(report)
    }

    /// Durably receives originals and materializes independent owners without acknowledging failed application.
    #[allow(non_snake_case)]
    pub fn syncApplyOperations(&self, operations: serde_json::Value) -> impl std::future::Future<Output = Result<serde_json::Value,String>> + 'static {
        let app = self.sharedCoreCommandRuntime();
        async move {
            let operations: Vec<SyncOperation> = serde_json::from_value(operations).map_err(|e|e.to_string())?;
            let received = operations.len();
            let files = app.runtimeFileSyncStore()?;
            let (mut errors, mut failedOperationIds) = (Vec::new(), Vec::new());
            let operations = operations.into_iter().filter_map(|op| {
                let id = op.opId.clone();
                let restored = match op.domain.as_str() {
                    CHAT_SYNC_DOMAIN => SqlChatSyncStore::hydrateTransaction(&files, op).and_then(|op| app.chatMessageSync.restore(op)),
                    _ => files.hydrateTransaction(op),
                };
                match restored {
                    Ok(op) => Some(op),
                    Err(error) => { failedOperationIds.push(id); errors.push(error); None },
                }
            }).collect::<Vec<_>>();
            let journal = app.runtimeSyncOperationStore()?;
            let reservation = app.runtimeWorkspaceFileSyncStore()?.reserveInventory().await;
            let applied = journal.applyDeliveryPage(operations.len(), || {
                let inventory = reservation.begin();
                let pending = journal.receiveOperations(&operations).map_err(|e|e.to_string())?;
                if pending.is_empty() { return Ok(None); }
                journal.observeOperations(pending.iter().filter(|op| op.domain == "preferences")).map_err(|e|e.to_string())?;
                files.prepareSyncedOperations(&pending)?;
                // Observe once per batch before individual owners confirm application.
                if pending.iter().any(|operation| operation.domain == BINDING_SYNC_DOMAIN) {
                    app.runtimeBindingStore()?.prepareSyncedOperations(&pending)?;
                }
                let storage = app.hostManager.runtimeStorageHost.clone().ok_or("Runtime storage is unavailable")?;
                if let Err(error) = PreferenceSpaceMerge::prepareLayout(storage.clone()) { errors.push(format!("layout: {error}")); }
                let schema = PreferenceSpaceMerge::schema();
                let registry = app.transactionRegistryForPath(&schema,&pending,None,Some(&inventory))?;
                let pending_owners = pending.iter().map(|op| (op.opId.clone(), registry.target(op)))
                    .collect::<std::collections::BTreeMap<_,_>>();
                let mut report = registry.apply_pending_with(pending)?;
                errors.append(&mut report.errors);
                let pending_owners = report.pending.iter().filter_map(|id|pending_owners.get(id).cloned())
                    .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
                Ok(Some((report, pending_owners, storage)))
            }).await?;
            let Some((report, pending_owners, storage)) = applied else {
                return Ok(serde_json::json!({"received":received,"applied":0,"skipped":0,"pending":0,
                    "pendingOperationIds":[],"pendingOwners":[],"failedOperationIds":failedOperationIds,"errors":errors}));
            };
            app.chatMessageSync.committed(report.applied.iter().filter(|op| op.domain == CHAT_SYNC_DOMAIN));
            operit_store::SyncAppliedChanges::publish(&storage,&report.applied);
            let chats = report.applied.iter().filter_map(synchronizedChatId).collect();
            if let Err(error) = app.dispatchSynchronizedChatChanges(chats) {
                AppLogger::e("CoreSyncTrace", &format!("sync_apply.chat_refresh: {error}"));
            }
            failedOperationIds.extend(report.failed);
            Ok(serde_json::json!({"received":received,"applied":report.applied.len(),"skipped":report.skipped,"pending":report.pending.len(),
                "pendingOperationIds":report.pending,"pendingOwners":pending_owners,"failedOperationIds":failedOperationIds,"errors":errors}))
        }
    }

    /// Applies one route-transported Binding operation without moving persistent sync clocks.
    #[allow(non_snake_case)]
    pub fn syncApplyImmediateBindingOperation(
        &self,
        operation: SyncOperation,
    ) -> Result<serde_json::Value, String> {
        let bindingStore = self.runtimeBindingStore()?;
        bindingStore.applyImmediateOperation(&operation)?;
        AppLogger::trace(
            "CoreRouteTrace",
            &format!(
                "route_change.binding_installed chatId={} origin={} sequence={}",
                operation.entityId, operation.originDeviceId, operation.sequence
            ),
        );
        Ok(serde_json::json!({ "applied": true }))
    }

    /// Installs the inspected file and refreshes open chat windows belonging to this runtime.
    /// Captures services before waiting for the holder, then restores and reloads without async hooks.
    pub fn restoreChatDatabase(
        &self,
        path: String,
        preview: ChatBackupPreview,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let backup = ChatBackupDirectoryService::getInstance(&self.hostManager);
        let holder = self.chatRuntimeHolder.clone();
        async move {
            let backup = backup?;
            let mut holder = operit_host_api::tracked_lock!("chatRuntimeHolder", holder);
            backup.restoreSelectedFile(path, preview)?;
            for core in holder.cores.values_mut() {
                core.chatHistoryDelegate.reloadRestoredChats()?;
            }
            Ok(())
        }
    }

    /// Opens the database owned by this application, independent of process defaults.
    pub(super) fn runtimeDatabase(&self) -> Result<Arc<operit_store::db::AppDatabase::AppDatabase>, String> {
        operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(
            self.hostManager.runtimeSqliteHost.clone().ok_or("Application runtime SQLite is unavailable")?,
            RuntimeStorePaths::default(),
        ).map_err(|error| error.to_string())
    }

    /// Shares the initialized store across receipt, page and consistency requests.
    pub(super) fn runtimeChatSyncStore(&self) -> Result<SqlChatSyncStore, String> {
        let manager = self.toolRuntimeDependencies.runtime_support().chatHistoryManager()?;
        Ok(manager.into_sync_store())
    }

    /// Consumes committed chat changes through the runtime queue, independently of sync results.
    fn dispatchSynchronizedChatChanges(&self, chatIds: std::collections::BTreeSet<String>) -> Result<(), String> {
        if chatIds.is_empty() { return Ok(()); }
        let store = self.runtimeChatSyncStore()?;
        let changes = chatIds.into_iter().map(|id|store.chatIsDeleted(&id).map(|deleted|(id,deleted)))
            .collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
        let scheduler = self.hostManager.hostRuntimeTaskSchedulerHost.clone().ok_or("Runtime scheduler is required for synchronized chat changes")?;
        let holder = self.chatRuntimeHolder.clone();
        scheduler.scheduleHostRuntimeAsyncTask("operit-chat-sync-refresh", Box::new(move || {
            Box::pin(async move {
                let cleanups = {
                    let mut holder = operit_host_api::tracked_lock!("chatRuntimeHolder", holder);
                    let mut cleanups = Vec::new();
                    for core in holder.cores.values_mut() {
                        let active = core.activeStreamingChatIds();
                        for (chatId, deleted) in &changes {
                            if *deleted {
                                cleanups.push((chatId.clone(), core.applySynchronizedChatDeletion(chatId.clone())));
                            } else if !active.iter().any(|id| id == chatId) {
                                core.chatHistoryDelegate.refreshChatMessagesFromPersistence(chatId.clone());
                            }
                        }
                    }
                    cleanups
                };
                for (chatId, cleanup) in cleanups {
                    if let Err(error) = cleanup.await {
                        AppLogger::e("CoreSyncTrace", &format!("sync_apply.chat_deletion_cleanup chatId={chatId}: {error}"));
                    }
                }
            }) as std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>
        })).map_err(|error| error.to_string())
    }

    /// Checks local blob presence without reading contents, retaining independent failures.
    /// Keep the per-file Result envelopes in JSON: nested Results are not proxyable return types.
    #[allow(non_snake_case)]
    pub fn syncBlobExists(&self, references: serde_json::Value) -> Result<serde_json::Value, String> {
        let references: Vec<RuntimeFileSyncReference> = serde_json::from_value(references).map_err(|e|e.to_string())?;
        let store = self.runtimeFileSyncStore()?;
        let presence = store.blobPresence(&references)?;
        serde_json::to_value(presence).map_err(|error|error.to_string())
    }

    /// Return durable byte offsets in manifest order without advertising any partial object as present.
    pub fn syncBlobOffsets(&self, references: serde_json::Value) -> Result<serde_json::Value, String> {
        let references: Vec<RuntimeFileSyncReference> = serde_json::from_value(references).map_err(|e| e.to_string())?;
        let files = self.runtimeFileSyncStore()?;
        let offsets = references.iter().map(|reference| files.blobResumeOffset(reference)).collect::<Result<Vec<_>, _>>()?;
        serde_json::to_value(offsets).map_err(|e| e.to_string())
    }

    /// Reads one bounded synchronization blob chunk for transfer to another CoreNode.
    #[allow(non_snake_case)]
    pub fn syncReadBlobChunk(
        &self,
        contentHash: String,
        offset: i64,
        length: i64,
    ) -> Result<Vec<u8>, String> {
        self.runtimeFileSyncStore()?
            .readBlobChunk(&contentHash, offset, length)
    }

    /// Builds a validated creation payload without changing installed packages or appearance.
    #[allow(non_snake_case)]
    fn previewThemeArchive(
        &self,
        archiveBytes: Vec<u8>,
        themeId: String,
    ) -> Result<ThemePreviewReceipt, String> {
        let package = self.validateThemeArchive(&archiveBytes, &themeId)?;
        let themeJson = String::from_utf8(package.theme().canonical_bytes())
            .map_err(|error| error.to_string())?;
        let assets = package
            .receipt()
            .files
            .iter()
            .filter(|file| file.path == "preview.png" || file.path.starts_with("assets/"))
            .map(|file| {
                let bytes = package
                    .file_bytes(&file.path)
                    .ok_or_else(|| format!("validated preview asset disappeared: {}", file.path))?;
                Ok(ThemePreviewAsset {
                    path: file.path.clone(),
                    bytes: bytes.to_vec(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(ThemePreviewReceipt {
            validation: package.receipt().clone(),
            theme_id: package.metadata().theme_id.clone(),
            version: package.metadata().version.clone(),
            theme_json: themeJson,
            assets,
        })
    }

    /// Prepares a declared template from the current ToolPkg registry without persisting a selection.
    #[allow(non_snake_case)]
    pub fn previewToolPkgTheme(
        &self,
        packageName: String,
        templateId: String,
    ) -> Result<ThemePreviewReceipt, String> {
        let bytes = {
            let manager = self.packageManager();
            let manager = manager.load_full();
            let runtime = manager.getToolPkgContainerRuntime(&packageName)
                .ok_or("ToolPkg is not registered")?;
            if !runtime.themes.iter().any(|template| template.id == templateId) {
                return Err("Theme template is not declared by this ToolPkg".to_string());
            }
            manager.readToolPkgArchiveBytes(&packageName)?
        };
        self.previewThemeArchive(bytes, format!("{packageName}:{templateId}"))
    }

    /// Validates an explicitly declared template using the ordinary ToolPkg parser.
    #[allow(non_snake_case)]
    fn validateThemeArchive(
        &self,
        archiveBytes: &[u8],
        themeId: &str,
    ) -> Result<operit_plugin_theme::ValidatedThemeTemplate, String> {
        operit_plugin_sdk::toolpkg::ToolPkgParser::ToolPkgArchiveParser::readThemeTemplates(archiveBytes)?
            .into_iter().find(|template| template.metadata().theme_id == themeId)
            .ok_or_else(|| "Selected theme template is not declared by this ToolPkg".to_string())
    }

    /// Creates the persistent sync operation store owned by this application instance.
    #[allow(non_snake_case)]
    pub(super) fn runtimeSyncOperationStore(&self) -> Result<SyncOperationStore, String> {
        let storageHost = self.hostManager.runtimeStorageHost.clone().ok_or_else(|| {
            "RuntimeStorageHost is not registered for persistent sync".to_string()
        })?;
        Ok(SyncOperationStore::new(
            storageHost,
            RUNTIME_SYNC_DIR_PATH.to_string(),
        ))
    }

    /// Creates the opaque Binding store owned by this application instance.
    #[allow(non_snake_case)]
    pub(super) fn runtimeBindingStore(&self) -> Result<CoreNodeBindingStore, String> {
        let storageHost = self.hostManager.runtimeStorageHost.clone().ok_or_else(|| {
            "RuntimeStorageHost is not registered for persistent Binding storage".to_string()
        })?;
        CoreNodeBindingStore::new(storageHost)
    }

    /// Creates the synchronized Space authorization and control store owned by this application.
    #[allow(non_snake_case)]
    pub(super) fn runtimeNetworkControlStore(&self) -> Result<NetworkControlStore, String> {
        let storageHost = self.hostManager.runtimeStorageHost.clone().ok_or_else(|| {
            "RuntimeStorageHost is not registered for network control storage".to_string()
        })?;
        NetworkControlStore::new(storageHost)
    }

    pub(super) fn runtimeWorkspaceFileSyncStore(
        &self,
    ) -> Result<operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore, String> {
        let host = self.hostManager.runtimeStorageHost.clone().ok_or_else(|| {
            "RuntimeStorageHost is not registered for workspace synchronization".to_string()
        })?;
        Ok(
            operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(
                host,
                RUNTIME_SYNC_DIR_PATH,
            ),
        )
    }

    /// Creates the content-addressed runtime file store owned by this application instance.
    #[allow(non_snake_case)]
    pub(super) fn runtimeFileSyncStore(&self) -> Result<RuntimeFileSyncStore, String> {
        let storageHost = self.hostManager.runtimeStorageHost.clone().ok_or_else(|| {
            "RuntimeStorageHost is not registered for runtime file synchronization".to_string()
        })?;
        Ok(RuntimeFileSyncStore::new(
            storageHost,
            RUNTIME_SYNC_DIR_PATH.to_string(),
        ))
    }

    /// Requires the existing runtime SQLite Host for plugin storage synchronization.
    #[allow(non_snake_case)]
    pub(super) fn pluginSqliteHost(
        &self,
    ) -> Result<std::sync::Arc<dyn operit_host_api::RuntimeSqliteHost>, String> {
        self.hostManager
            .runtimeSqliteHost
            .clone()
            .ok_or_else(|| "RuntimeSqliteHost is not registered for plugin storage".to_string())
    }

    /// Applies one non-preferences persistent operation to its owning domain.
    #[allow(non_snake_case)]
    pub(super) fn applyNonPreferenceSyncOperation(&self, operation: &SyncOperation) -> Result<(), String> {
        match (
            operation.domain.as_str(),
            operation.entityType.as_str(),
            operation.operation.as_str(),
        ) {
            (RUNTIME_FILE_SYNC_DOMAIN, "file", "upsert" | "delete") => {
                let storageHost = self.hostManager.runtimeStorageHost.clone().ok_or_else(|| {
                    "RuntimeStorageHost is not registered for persistent sync".to_string()
                })?;
                RuntimeFileSyncStore::applyOrdinaryOperation(
                    storageHost,
                    RUNTIME_SYNC_DIR_PATH.to_string(),
                    &operation.entityId,
                    &operation.operation,
                    operation.payload.clone(),
                )
            }
            (domain, _, _)
                if domain == operit_store::repository::UsageStatisticsStore::USAGE_SYNC_DOMAIN =>
            {
                operit_store::repository::UsageStatisticsStore::applySyncedUsageReset(self.runtimeDatabase()?.as_ref(), operation)
            }
            (domain, entityType, operationName) => Err(format!(
                "unsupported sync operation: {domain}/{entityType}/{operationName}"
            )),
        }
    }
}

/// Resolves each owner's declared durable commit boundary for ordered failure isolation.
pub(super) fn synchronizationDataset(operation: &SyncOperation) -> Result<String, String> {
    match operation.domain.as_str() {
        CHAT_SYNC_DOMAIN => synchronizedChatId(operation).ok_or_else(|| "Chat transaction dataset is missing".into()),
        PLUGIN_STORAGE_SYNC_DOMAIN => PluginStorage::syncDatasetPath(operation).map_err(|error| error.to_string()),
        NETWORK_CONTROL_SYNC_DOMAIN => operation.payload.get("spaceId").and_then(serde_json::Value::as_str)
            .map(str::to_owned).ok_or_else(|| "Network control Space identity is missing".into()),
        _ => serde_json::to_string(&(&operation.entityType, &operation.entityId)).map_err(|error| error.to_string()),
    }
}

/// Extracts the chat id addressed by one SQL synchronization operation.
fn synchronizedChatId(operation: &SyncOperation) -> Option<String> {
    if operation.domain != CHAT_SYNC_DOMAIN {
        return None;
    }
    match operation.entityType.as_str() {
        "chat" | "messages" => Some(operation.entityId.clone()),
        "message" => operation
            .entityId
            .split_once(':')
            .map(|(chatId, _)| chatId.to_string()),
        _ => None,
    }
}

/// Returns a short log prefix without panicking on malformed or multibyte content hashes.
fn syncTraceHashPrefix(contentHash: &str) -> &str {
    contentHash.get(..12).unwrap_or(contentHash)
}

#[cfg(test)]
mod sync_trace_hash_prefix_tests {
    use super::syncTraceHashPrefix;

    #[test]
    fn long_hash_uses_first_twelve_bytes() {
        assert_eq!(syncTraceHashPrefix("0123456789abcdef0123"), "0123456789ab");
    }

    #[test]
    fn short_or_empty_hash_is_returned_whole() {
        assert_eq!(syncTraceHashPrefix("abc"), "abc");
        assert_eq!(syncTraceHashPrefix(""), "");
    }

    #[test]
    fn multibyte_hash_falls_back_to_whole_value() {
        let hash = "a".repeat(11) + "中";
        assert_eq!(syncTraceHashPrefix(&hash), hash);
    }
}

#[cfg(test)]
mod theme_preview_wire_tests {
    use super::ThemePreviewAsset;
    use operit_link::{toCoreValue, CoreValue};

    #[test]
    fn preview_asset_bytes_use_messagepack_binary() {
        let value = toCoreValue(&ThemePreviewAsset {
            path: "assets/images/example.png".to_string(),
            bytes: vec![0, 127, 255],
        })
        .expect("theme preview asset must convert to a CoreValue map");
        let CoreValue::Map(fields) = value else {
            panic!("theme preview asset must convert to a CoreValue map");
        };
        assert_eq!(fields.get("bytes"), Some(&CoreValue::Bytes(vec![0, 127, 255].into())));
    }
}
