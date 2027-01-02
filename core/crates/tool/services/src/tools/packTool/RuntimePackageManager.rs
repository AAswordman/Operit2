use operit_vfs::VisualFileSystem::VisualFileSystem;
#[path = "PackageRegistryReadiness.rs"]
mod package_registry_readiness;
pub use package_registry_readiness::{PackageRegistryLoadState, PackageRegistryReadiness};

#[path = "ToolPkgCoreCommandCatalog.rs"]
mod core_command_catalog;
pub use core_command_catalog::{
    ResolvedToolPkgCoreCommand, ToolPkgCoreCommandCatalog, ToolPkgCoreCommandRegistrationInfo,
};

#[path = "ToolPkgTextResourceCache.rs"]
mod text_resource_cache;
use text_resource_cache::ToolPkgTextResourceCache;
#[path = "ToolPkgResourceReader.rs"]
mod resource_reader;
#[path = "PackageRegistryScan.rs"]
mod registry_scan;
use registry_scan::{PackageRegistryScanner, PreparedPackageRegistry};

use crate::tools::packTool::ToolPkgPublicApiUiCatalog::{
    discover_public_api_owners, ToolPkgPublicApiOwner,
};

use crate::tools::packTool::ToolPkgComposeDslSession::ToolPkgComposeDslSession;
use crate::tools::packTool::ToolPkgDesktopWidgetService::ToolPkgDesktopWidgetSnapshot;
use operit_store::ExtensionStore::{ExtensionRecord, ExtensionStore};
use operit_store::PreferencesDataStore::CoreNodeStateStore;
use operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex;

use crate::runtime_support::{RuntimePluginAsset, ToolRuntimeSupport};
use crate::tools::condition::ConditionEvaluator::{ConditionEvaluator, ConditionValue};
use crate::tools::mcp::MCPManager::MCPManager;
use crate::tools::a2a::A2ARepository::{is_a2a_package, A2ARepository};
use crate::tools::mcp::MCPPackage::MCPPackage;
use crate::tools::mcp::MCPServerConfig::MCPServerConfig;
use crate::tools::mcp_runtime::MCPLocalServer::MCPLocalServer;
use crate::tools::skill::SkillManager::SkillManager;
use crate::tools::PackageLoadingProgress::{
    ensurePluginLoadingItem, markPluginLoadingItemFailed, markPluginLoadingItemLoading,
    markPluginLoadingItemSuccess, pluginLoadingSessionActive, setPluginLoadingItemKind,
    PLUGIN_LOAD_KIND_PACKAGE, PLUGIN_LOAD_KIND_PLUGIN,
};
use crate::tools::ToolJsRuntime::{JsExecutionEngine, JsExecutionProvider};
use crate::tools::ToolResultDataClasses::stringResultData;
use crate::ConversationMarkupManager::ToolResult;
use operit_host_api::{
    HostEnvironmentDescriptor, HostManager::HostManager, HostPlatform, RuntimeStorageHost,
    TimeUtils::{currentLocalDateTime, currentTimeMillis},
};
use operit_plugin_sdk::javascript::{
    JsToolPkgWasmRequest, JsToolPkgWasmResult, ToolPkgConfigScope, ToolPkgExecutionContext,
};
use operit_plugin_sdk::package::{LocalizedText, PublishablePackageSource, ToolPackage};
use operit_plugin_sdk::toolpkg::ToolPkgHooks::{ToolPkgHookDispatcher, ToolPkgHookInvocation};
use operit_plugin_sdk::toolpkg::ToolPkgLoader::IndexedToolPkg;
use operit_plugin_sdk::toolpkg::ToolPkgManager::{
    ToolPkgAssetSource, ToolPkgExecutionEngineFactory, ToolPkgManager, ToolPkgRuntimeChangeListener,
};
use operit_plugin_sdk::toolpkg::ToolPkgPackageModels::{
    ToolPkgChatMessageMenuItem, ToolPkgContainerDetails, ToolPkgDesktopWidget, ToolPkgLogoBytes,
    ToolPkgNavigationActionHook, ToolPkgNavigationEntry, ToolPkgSubpackageInfo,
    ToolPkgToolboxUiModule, ToolPkgUiRoute, ToolPkgWorkspaceTemplate,
    ToolPkgWorkspaceTemplateImportResult,
};
use operit_plugin_sdk::toolpkg::ToolPkgPackageService::{
    ToolPkgPackageHost, ToolPkgPackageService,
};
use operit_plugin_sdk::toolpkg::ToolPkgParser::{
    ToolPkgArchiveParser, ToolPkgContainerRuntime, ToolPkgLoadResult, ToolPkgManifestPreview,
    ToolPkgMarketOrigin, ToolPkgResourceRuntime, ToolPkgSourceType,
    ToolPkgSubpackageRuntime,
};
use operit_plugin_sdk::toolpkg::ToolPkgProtection;
use operit_plugin_sdk::JsPackageLoader::JsPackageLoader;
use operit_plugin_sdk::PackageManager::{PackageStateResolver, PluginPackageManager};
use operit_store::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStoreError};
use operit_store::RuntimeStorePaths::RuntimeStorePaths;
use operit_util::AppLogger::AppLogger;
use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

const MARKET_TOOLPKG_INSTALLATION_ID_KEY: &str = "toolpkg_market_installation_id";
const TOOLPKG_CACHE_SIGNATURE_FILE: &str = ".toolpkg-cache-signature";
const MARKET_TOOLPKG_FILE_PREFIX: &str = "market-";
const PACKAGE_MANAGER_LOG_TAG: &str = "ToolPkg";

/// Identifies duplicate imports consistently for CLI diagnostics and localized clients.
fn duplicate_package_error(package_name: &str) -> String {
    format!("PACKAGE_ALREADY_EXISTS: {package_name}")
}

/// Returns the default required value used by omitted command argument flags.
fn defaultTrue() -> bool {
    true
}

/// Describes one declared argument of a ToolPkg command for completion surfaces.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ToolPkgCommandArgInfo {
    pub name: String,
    #[serde(default = "defaultTrue")]
    pub required: bool,
    #[serde(default)]
    pub options: Vec<String>,
}

/// Describes one slash command contributed by an enabled ToolPkg package.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ToolPkgCoreCommandInfo {
    pub containerPackageName: String,
    pub commandId: String,
    pub name: String,
    pub title: String,
    pub description: String,
    pub usage: String,
    #[serde(default)]
    pub args: Vec<ToolPkgCommandArgInfo>,
}

/// Contains the text and structured output returned by a ToolPkg command.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgCoreCommandExecutionResult {
    #[serde(default)]
    pub stdout: String,
    #[serde(default)]
    pub stderr: String,
    #[serde(default)]
    pub json: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picker: Option<operit_plugin_sdk::js_sdk::toolpkg::ToolPkgCoreCommandPicker>,
}

/// Creates SDK-owned ToolPkg execution engines through the installed JavaScript bridge.
#[derive(Clone)]
struct RuntimeToolPkgExecutionEngineFactory {
    toolHandler: crate::tools::AIToolHandler::AIToolHandler,
    jsExecutionProvider: Arc<dyn JsExecutionProvider>,
}

impl ToolPkgExecutionEngineFactory for RuntimeToolPkgExecutionEngineFactory {
    /// Creates one JavaScript engine without a ToolPkg package environment.
    #[allow(non_snake_case)]
    fn createExecutionEngine(&self) -> operit_plugin_sdk::javascript::JsExecutionCompletion<Result<Arc<dyn JsExecutionEngine>, String>> {
        self.jsExecutionProvider
            .create_execution_engine(Arc::new(self.toolHandler.clone()))
    }

    /// Creates one ToolPkg engine bound to the current host context.
    #[allow(non_snake_case)]
    fn createToolPkgExecutionEngine(
        &self,
        context: ToolPkgExecutionContext,
    ) -> operit_plugin_sdk::javascript::JsExecutionCompletion<Result<Arc<dyn JsExecutionEngine>, String>> {
        self.jsExecutionProvider
            .create_toolpkg_execution_engine(Arc::new(self.toolHandler.clone()), context)
    }

    /// Acquires a prepared page engine through the shared execution provider.
    #[allow(non_snake_case)]
    fn acquireToolPkgExecutionEngine(
        &self,
        context: ToolPkgExecutionContext,
    ) -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<Arc<dyn JsExecutionEngine>, String>>
    {
        self.jsExecutionProvider
            .acquire_toolpkg_execution_engine(Arc::new(self.toolHandler.clone()), context)
    }
}

/// Exposes build-selected bundled plugin assets to the SDK package manager.
#[derive(Clone)]
struct RuntimeToolPkgAssetSource {
    runtimeSupport: Arc<dyn ToolRuntimeSupport>,
}

impl ToolPkgAssetSource for RuntimeToolPkgAssetSource {
    /// Reads one bundled ToolPkg archive and reports resource failures to diagnostics.
    #[allow(non_snake_case)]
    fn toolPkgAssetBytes(&self, assetName: &str) -> Option<Vec<u8>> {
        self.runtimeSupport
            .builtinPluginAssets()
            .iter()
            .chain(self.runtimeSupport.bundledExternalPluginAssets().iter())
            .find(|asset| asset.name == assetName)
            .and_then(|asset| match asset.readBytes() {
                Ok(bytes) => Some(bytes.into_owned()),
                Err(error) => {
                    AppLogger::e(PACKAGE_MANAGER_LOG_TAG, &error);
                    None
                }
            })
    }
}

/// Resolves package states from the runtime capability snapshot.
#[derive(Clone)]
struct RuntimePackageStateResolver {
    hostEnvironment: HostEnvironmentDescriptor,
}

impl PackageStateResolver for RuntimePackageStateResolver {
    /// Returns the first conditional state matching the current runtime capabilities.
    #[allow(non_snake_case)]
    fn resolvePackageStateId(&self, package: &ToolPackage) -> Option<String> {
        let capabilities = buildConditionCapabilitiesSnapshot(&self.hostEnvironment);
        package
            .states
            .iter()
            .find(|state| ConditionEvaluator::evaluate(&state.condition, &capabilities))
            .map(|state| state.id.clone())
    }
}

/// Cached MCP tool metadata imported into package manager state.
pub type CachedMcpToolInfo = crate::tools::mcp_runtime::MCPLocalServer::CachedToolInfo;

/// Built-in external package candidate bundled with the runtime assets.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct BundledExternalPackageCandidate {
    pub packageName: String,
    pub displayName: LocalizedText,
    pub description: LocalizedText,
    pub author: Vec<String>,
    pub packageKind: String,
    pub sourcePath: String,
    pub sourceFileName: String,
    pub isToolPkg: bool,
    pub version: String,
    pub category: String,
    pub toolCount: usize,
    pub subpackageCount: usize,
    #[serde(default)]
    pub supportedPlatforms: Vec<String>,
    /// Marks a plugin as deprecated without changing activation or dependencies.
    #[serde(default)]
    pub deprecated: bool,
    /// Identifies the recommended successor by its exact ToolPkg ID.
    #[serde(default)]
    pub replacement: Option<String>,
    #[serde(default)]
    pub apiVersion: String,
    /// Manifest-declared installation restriction; absent when users may choose a scope.
    pub requiredInstallationScope: Option<String>,
}

/// Structured result returned after importing one external package file.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ExternalPackageImportResult {
    pub packageName: String,
    pub packageFormat: String,
    pub storedPath: String,
    pub sourceNotice: Option<String>,
}

/// Keeps marketplace artifacts out of the local archive replacement path.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PackageFileImportSource {
    Local,
    MarketArtifact,
}

/// Captures the exact installation whose archive a local import may replace.
#[derive(Clone, Debug)]
struct LocalToolPkgUpdateTarget {
    record: ExtensionRecord,
    runtime: ToolPkgContainerRuntime,
    scope: ToolPkgConfigScope,
    archive: PathBuf,
    previous: ToolPkgLoadResult,
}

/// Carries verified declarations across the asynchronous registration and synchronous publication boundary.
struct PreparedToolPkgImport {
    archive: Arc<IndexedToolPkg<'static>>,
    scope: ToolPkgConfigScope,
    loaded: ToolPkgLoadResult,
    issues: Vec<ToolPkgLoadIssue>,
}

impl PreparedToolPkgImport {
    /// Relocates verified metadata only after checking the exact bytes and installation scope.
    fn atPath(&self, filesystem: &VisualFileSystem, file: &Path, scope: ToolPkgConfigScope) -> Result<(ToolPkgLoadResult, Vec<ToolPkgLoadIssue>), String> {
        if scope != self.scope || filesystem.readFileBytes(&vfsPathString(file))? != self.archive.bytes() {
            return Err("ToolPkg archive or installation scope changed during registration".into());
        }
        let mut loaded = self.loaded.clone();
        loaded.containerRuntime.sourcePath = vfsPathString(file);
        Ok((loaded, self.issues.clone()))
    }
}

/// Describes one package load or import failure shown by the package manager UI.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ToolPkgLoadIssue {
    pub sourcePath: String,
    pub packageName: Option<String>,
    pub displayName: String,
    pub code: String,
    pub message: String,
    pub packageKind: String,
}

struct FailedPackageDeletionTarget {
    owner: Option<String>,
    sourcePath: Option<String>,
}

#[derive(Clone, Default)]
struct PackageScanSnapshot {
    availablePackages: BTreeMap<String, ToolPackage>,
    toolPkgContainers: BTreeMap<String, ToolPkgContainerRuntime>,
    toolPkgSubpackages: BTreeMap<String, ToolPkgSubpackageRuntime>,
    toolPkgLoadIssues: Vec<ToolPkgLoadIssue>,
}

#[derive(Clone, Default)]
struct PackageScanCandidateResult {
    phase: String,
    toolPackage: Option<ToolPackage>,
    toolPkgLoadResult: Option<ToolPkgLoadResult>,
    sourcePath: String,
    issues: Vec<ToolPkgLoadIssue>,
    registrationEnabled: bool,
}

/// Captures activation from installation owners before any package code is evaluated.
#[derive(Default)]
struct PackageScanActivation {
    states: BTreeMap<String, (bool, bool)>,
    selection: operit_store::ExtensionStore::ExtensionSelection,
}

impl PackageScanActivation {
    /// Selects an installed built-in from the scan snapshot; absent owners still honor tombstones.
    async fn acceptsBuiltin(
        &self,
        id: &str,
        store: &ExtensionStore,
    ) -> Result<bool, String> {
        match self.selection.records.iter().find(|record| record.id == id) {
            Some(record) => Ok(record.sourceName.is_empty() && record.settings["builtin"] == true),
            None => store.acceptsBuiltinPackage(id).await,
        }
    }
    /// Reads activation flags once for an entire scan, including the initial cold start.
    async fn read(store: &ExtensionStore) -> Result<Self, String> {
        let mut states = BTreeMap::new();
        let selection = store.selection("package").await?;
        for record in &selection.records {
            let enabled: Vec<String> = serde_json::from_value(record.settings["enabledNames"].clone())
                .map_err(|error| format!("Invalid activation state for {}: {error}", record.id))?;
            let disabled: Vec<String> = serde_json::from_value(record.settings["disabledNames"].clone())
                .map_err(|error| format!("Invalid activation state for {}: {error}", record.id))?;
            states.insert(record.id.clone(), (
                enabled.iter().any(|name| name.trim() == record.id),
                disabled.iter().any(|name| name.trim() == record.id),
            ));
        }
        Ok(Self { states, selection })
    }

    /// Rejects a local candidate by identity before its registration code can execute.
    fn shadowedIssue(&self, id: &str, scope: &str, path: &str) -> Option<ToolPkgLoadIssue> {
        (scope == "device" && self.selection.records.iter()
            .any(|record| record.id == id && record.scope == "space"))
            .then(|| newToolPkgLoadIssue(path.into(), Some(id.into()), id.into(),
                "duplicate_scope", format!("重复安装：{id} 已使用 space 版本，local 版本已跳过，本地数据保留。"), "package"))
    }

    /// Applies the same owner and built-in defaults as the effective enabled-package projection.
    fn isEnabled(&self, package: &ToolPackage) -> bool {
        let (enabled, disabled) = self.states.get(&package.name).copied().unwrap_or((false, false));
        enabled || (package.is_built_in && package.enabled_by_default && !disabled)
    }

    /// Reuses parsed declarations only while their registration mode still matches activation.
    fn matches(&self, result: &PackageScanCandidateResult) -> bool {
        match &result.toolPkgLoadResult {
            Some(loaded) => self.isEnabled(&loaded.containerPackage) == result.registrationEnabled,
            None => result.toolPackage.as_ref().is_some_and(|package|
                self.isEnabled(package) == result.registrationEnabled),
        }
    }
}

#[derive(Clone, Default)]
struct ExternalPackageScanCacheEntry {
    signature: String,
    result: PackageScanCandidateResult,
}

/// Shares validated installation records with authenticated engines across registry reloads.
#[derive(Clone, Default)]
pub(crate) struct PackageScopes(Arc<arc_swap::ArcSwap<BTreeMap<String, ExtensionRecord>>>);

impl PackageScopes {
    /// Checks the current catalog without opening extension files or borrowing the registry.
    pub(crate) fn is_space(&self, owner: &str) -> Result<bool, String> {
        let records = self.0.load();
        let record = records.get(owner).ok_or_else(|| format!("Extension is not registered: package:{owner}"))?;
        match record.scope.as_str() {
            "space" => Ok(true),
            "device" => Ok(false),
            _ => Err(format!("Invalid package scope: {}", record.scope)),
        }
    }

    /// Publishes a single validated change without overwriting concurrent updates.
    fn insert(&self, record: ExtensionRecord) {
        self.0.rcu(|previous| {
            let mut next = (**previous).clone();
            next.insert(record.id.clone(), record.clone());
            next
        });
    }
}

/// Tracks disposal of an execution context across synchronous engine release.
#[derive(Clone)]
enum ComposeDslContextState {
    Open(ToolPkgComposeDslSession),
    Releasing(usize),
}

#[derive(Clone)]
/// Manages JavaScript packages, ToolPkg containers, MCP packages, and package UI resources.
pub struct RuntimePackageManager {
    pluginPackageManager: PluginPackageManager,
    cachedMcpTools: Arc<BTreeMap<String, Vec<CachedMcpToolInfo>>>,
    externalPackageScanCache: Arc<BTreeMap<String, ExternalPackageScanCacheEntry>>,
    builtInPackageScanCache: Arc<BTreeMap<String, ExternalPackageScanCacheEntry>>,
    bundledExternalPackageScanCache: Arc<BTreeMap<String, ExternalPackageScanCacheEntry>>,
    toolPkgLoadIssues: Arc<Vec<ToolPkgLoadIssue>>,
    manualToolPkgLoadIssues: Arc<Vec<ToolPkgLoadIssue>>,
    toolPkgArchiveCache: Arc<resource_reader::ToolPkgArchiveCache>,
    toolPkgTextResourceCache: Arc<ToolPkgTextResourceCache>,
    packageRegistryReadiness: PackageRegistryReadiness,
    registryScanSerial: Arc<tokio::sync::Mutex<()>>,
    registryWriter: Arc<tokio::sync::Mutex<()>>,
    pub(crate) scopeState: PackageScopes,
    toolPkgExecutionEngineFactory: Arc<dyn ToolPkgExecutionEngineFactory>,
    composeDslSessions: Arc<arc_swap::ArcSwap<BTreeMap<(String, String), ComposeDslContextState>>>,
    dataStore: CoreNodeStateStore,
    storePaths: RuntimeStorePaths,
    filesystem: Arc<VisualFileSystem>,
    context: Arc<HostManager>,
    toolHandler: crate::tools::AIToolHandler::AIToolHandler,
    mcpManager: MCPManager,
    storageHost: Arc<dyn RuntimeStorageHost>,
}

struct ToolPkgCodeBroadcaster {
    flow: operit_store::PreferencesDataStore::MutableStateFlow<String>,
    seq: std::sync::atomic::AtomicU64,
    bound: std::sync::Mutex<BTreeSet<u64>>,
}

static TOOL_PKG_CODE_BROADCASTER: std::sync::OnceLock<ToolPkgCodeBroadcaster> =
    std::sync::OnceLock::new();

fn code_update_broadcaster() -> &'static ToolPkgCodeBroadcaster {
    TOOL_PKG_CODE_BROADCASTER.get_or_init(|| ToolPkgCodeBroadcaster {
        flow: operit_store::PreferencesDataStore::mutableStateFlow("{}".to_string()),
        seq: std::sync::atomic::AtomicU64::new(1),
        bound: std::sync::Mutex::new(BTreeSet::new()),
    })
}


/// Formats a code-update event with a strictly increasing sequence number so
/// `StateFlow` (which suppresses equal consecutive values) never drops repeats.
fn format_tool_pkg_code_update(seq: u64, packages: &[String]) -> String {
    serde_json::json!({ "seq": seq, "packages": packages }).to_string()
}

impl ToolPkgCodeBroadcaster {
    fn publish(&self, packages: Vec<String>) {
        if packages.is_empty() {
            return;
        }
        let seq = self.seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.flow.set_value(format_tool_pkg_code_update(seq, &packages));
    }

    fn observe(
        &self,
        manager: &ToolPkgManager,
    ) -> operit_store::PreferencesDataStore::StateFlow<String> {
        let identity = manager.identityKey();
        let mut bound = self.bound.lock().expect("code broadcaster lock");
        if bound.insert(identity) {
            let subscription =
                manager.addCodeRevisionListener(Arc::new(|names| {
                    code_update_broadcaster().publish(names);
                }));
            // Retaining the handle matches the process-wide singleton flow (bound once per app process).
            std::mem::forget(subscription);
        }
        self.flow.asStateFlow()
    }
}

impl RuntimePackageManager {
    /// Queues writers asynchronously and publishes each completed edit exactly once.
    /// Readers keep using the previous registry while an edit is in progress.
    pub async fn edit<T>(manager: &arc_swap::ArcSwap<Self>, change: impl FnOnce(&mut Self) -> T) -> T {
        let writer = manager.load().registryWriter.clone();
        let _permit = writer.lock().await;
        let mut next = (**manager.load()).clone();
        let result = change(&mut next);
        manager.store(Arc::new(next));
        result
    }

    /// Serializes edits that await storage and publishes the completed registry in one step.
    pub async fn editAsync<T>(
        manager: &arc_swap::ArcSwap<Self>,
        change: impl for<'a> FnOnce(&'a mut Self) -> std::pin::Pin<Box<dyn Future<Output = T> + Send + 'a>>,
    ) -> T {
        let writer = manager.load().registryWriter.clone();
        let _permit = writer.lock().await;
        let mut next = (**manager.load()).clone();
        let result = change(&mut next).await;
        manager.store(Arc::new(next));
        result
    }

    /// Exposes the runtime storage host this package manager was built with.
    pub fn storageHost(&self) -> std::sync::Arc<dyn RuntimeStorageHost> {
        self.storageHost.clone()
    }

    /// Opens the extension store through this package manager's own storage host.
    fn extensionStore(&self) -> ExtensionStore {
        ExtensionStore::new(self.storageHost.clone())
    }

    /// Creates a package manager bound to one tool handler instance.
    pub fn new(
        paths: RuntimeStorePaths,
        toolHandler: crate::tools::AIToolHandler::AIToolHandler,
    ) -> Self {
        let context = toolHandler.getContext();
        let runtimeDependencies = toolHandler.runtimeDependencies();
        let toolPkgExecutionEngineFactory: Arc<dyn ToolPkgExecutionEngineFactory> =
            Arc::new(RuntimeToolPkgExecutionEngineFactory {
                toolHandler: toolHandler.clone(),
                jsExecutionProvider: runtimeDependencies.shared_js_execution_provider(),
            });
        let filesystem = Arc::new(context.vfs().expect("RuntimePackageManager requires VFS"));
        let storageHost = context
            .runtimeStorageHost
            .clone()
            .expect("RuntimePackageManager requires the runtime storage host");
        let mut manager = Self {
            pluginPackageManager: PluginPackageManager::new(
                toolPkgExecutionEngineFactory.clone(),
                Arc::new(RuntimeToolPkgAssetSource {
                    runtimeSupport: runtimeDependencies.shared_runtime_support(),
                }),
                filesystem.clone(),
                Arc::new(RuntimePackageStateResolver {
                    hostEnvironment: context.hostEnvironment.clone(),
                }),
            ),
            cachedMcpTools: Arc::new(BTreeMap::new()),
            externalPackageScanCache: Arc::new(BTreeMap::new()),
            builtInPackageScanCache: Arc::new(BTreeMap::new()),
            bundledExternalPackageScanCache: Arc::new(BTreeMap::new()),
            toolPkgLoadIssues: Arc::new(Vec::new()),
            manualToolPkgLoadIssues: Arc::new(Vec::new()),
            toolPkgArchiveCache: Default::default(),
            toolPkgTextResourceCache: Arc::new(ToolPkgTextResourceCache::default()),
            packageRegistryReadiness: PackageRegistryReadiness::new(),
            registryScanSerial: Arc::new(tokio::sync::Mutex::new(())),
            registryWriter: Arc::new(tokio::sync::Mutex::new(())),
            scopeState: PackageScopes::default(),
            toolPkgExecutionEngineFactory,
            composeDslSessions: Default::default(),
            dataStore: CoreNodeStateStore::newWithStorage(
                storageHost.clone(),
                "runtime/extensions/device/manager.preferences.json",
            )
            .withSchema(3, |version, preferences| match version {
                0 | 1 => Ok(()),
                2 => {
                    preferences.remove(&stringPreferencesKey("bundled_external_imports"));
                    Ok(())
                }
                from => Err(PreferencesDataStoreError::MissingMigration { from, to: from + 1 }),
            }),
            storePaths: paths,
            filesystem,
            mcpManager: MCPManager::getInstance(context.clone()),
            context: Arc::new(context),
            toolHandler,
            storageHost,
        };
        manager
    }

    /// Claims the single initial package load before the application submits its background task.
    #[allow(non_snake_case)]
    pub fn claimInitialPackageRegistryLoad(&self) -> Result<bool, String> {
        self.packageRegistryReadiness.claim_initial_load()
    }

    /// Records an original startup failure so commands waiting for the registry reject immediately.
    #[allow(non_snake_case)]
    pub fn failPackageRegistryLoad(&self, error: String) {
        self.packageRegistryReadiness.fail(error);
    }

    /// Returns the shared lifecycle handle without cloning an incomplete registration snapshot.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_internal]
    pub fn packageRegistryReadiness(&self) -> PackageRegistryReadiness {
        self.packageRegistryReadiness.clone()
    }

    /// Waits outside the manager lock and clones only a completed canonical registration snapshot.
    #[allow(non_snake_case)]
    pub async fn readySnapshot(manager: Arc<arc_swap::ArcSwap<Self>>) -> Result<Self, String> {
        Self::withReady(manager, |manager| Ok(manager.clone())).await
    }

    /// Captures only request-owned state after readiness without holding the owner across await.
    pub(crate) async fn withReady<T>(
        manager: Arc<arc_swap::ArcSwap<Self>>,
        capture: impl FnOnce(&Self) -> Result<T, String>,
    ) -> Result<T, String> {
        Self::withReadyObserved(manager, capture, |_| Ok(())).await
    }

    /// Observes readiness and lock boundaries without holding the registry across an await.
    #[allow(non_snake_case)]
    pub(crate) async fn withReadyObserved<T>(
        manager: Arc<arc_swap::ArcSwap<Self>>,
        capture: impl FnOnce(&Self) -> Result<T, String>,
        mut observe: impl FnMut(&'static str) -> Result<(), String>,
    ) -> Result<T, String> {
        let readiness = {
            let manager = manager.load_full();
            observe("registryProbeLockMs")?;
            manager.packageRegistryReadiness()
        };
        observe("registryProbeMs")?;
        readiness.wait_until_ready().await?;
        observe("registryReadyMs")?;
        let manager = manager.load_full();
        observe("registryOwnerLockMs")?;
        manager.packageRegistryReadiness.require_ready()?;
        let captured = capture(&manager)?;
        drop(manager);
        observe("registryCaptureMs")?;
        Ok(captured)
    }

    /// Waits for startup before finding exact registerApi owners in the canonical catalog.
    #[allow(non_snake_case)]
    pub fn getToolPkgPublicApiOwners(
        &self,
        apiName: &str,
    ) -> impl Future<Output = Result<Vec<ToolPkgPublicApiOwner>, String>> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        let apiName = apiName.to_string();
        async move {
            Self::withReady(manager, |manager| {
                let registered = manager.toolPkgManager().getToolPkgContainerRuntimes();
                let enabled = manager.getEnabledToolPkgContainerRuntimes();
                discover_public_api_owners(&apiName, &registered, &enabled)
            }).await
        }
    }

    /// Waits for startup before listing methods published by one enabled ToolPkg.
    #[allow(non_snake_case)]
    pub fn getToolPkgPublicApis(
        &self,
        packageName: &str,
    ) -> impl Future<Output = Result<Vec<String>, String>> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        let packageName = packageName.to_string();
        async move {
            Self::withReady(manager, |manager| {
                let runtime = manager.requireToolPkgPublicApiRuntime(&packageName)?;
                let mut names = BTreeSet::new();
                for declaration in runtime.publicApis {
                    if !names.insert(declaration.id.clone()) {
                        return Err(format!(
                            "Duplicate public API: {}/{}",
                            runtime.packageName, declaration.id
                        ));
                    }
                }
                Ok(names.into_iter().collect())
            }).await
        }
    }

    /// Calls one registerApi export in its owning main runtime without dispatching an AI tool.
    #[allow(non_snake_case)]
    pub fn invokeToolPkgPublicApi(
        &self,
        packageName: &str,
        methodName: &str,
        payload: serde_json::Value,
    ) -> impl Future<Output = Result<serde_json::Value, String>> + 'static {
        self.invokeToolPkgPublicApiWithDeadline(packageName, methodName, payload, None)
    }

    /// Calls a public API with an engine-enforced deadline covering synchronous and asynchronous script execution.
    #[allow(non_snake_case)]
    pub fn invokeToolPkgPublicApiWithTimeoutMillis(
        &self,
        packageName: &str,
        methodName: &str,
        payload: serde_json::Value,
        timeoutMillis: u64,
    ) -> impl Future<Output = Result<serde_json::Value, String>> + 'static {
        self.invokeToolPkgPublicApiWithDeadline(packageName, methodName, payload, Some(timeoutMillis))
    }

    /// Waits outside the registry lock before preparing an invocation from its published owner.
    #[allow(non_snake_case)]
    fn invokeToolPkgPublicApiWithDeadline(
        &self,
        packageName: &str,
        methodName: &str,
        payload: serde_json::Value,
        timeoutMillis: Option<u64>,
    ) -> impl Future<Output = Result<serde_json::Value, String>> + 'static {
        let startedAt = currentTimeMillis();
        let manager = self.toolHandler.getOrCreatePackageManager();
        let packageName = packageName.to_string();
        let methodName = methodName.to_string();
        async move {
            let pending = Self::withReady(manager, |manager| {
                Ok(manager.prepareToolPkgPublicApiInvocation(
                    &packageName, &methodName, payload, timeoutMillis, startedAt,
                ))
            }).await?;
            pending.await
        }
    }

    /// Captures one enabled publication after startup and executes it outside the registry lock.
    #[allow(non_snake_case)]
    fn prepareToolPkgPublicApiInvocation(
        &self,
        packageName: &str,
        methodName: &str,
        payload: serde_json::Value,
        timeoutMillis: Option<u64>,
        startedAt: i64,
    ) -> impl Future<Output = Result<serde_json::Value, String>> + 'static {
        let manager = self.toolPkgManager().clone();
        let reader = self.resourceReader();
        let apiName = format!("{packageName}/{methodName}");
        let prepared = (|| {
            let runtime = self.requireToolPkgPublicApiRuntime(packageName)?;
            let declaration = selectToolPkgPublicApi(&runtime, methodName)?.clone();
            Ok::<_, String>((runtime, declaration))
        })();
        async move {
            let (runtime, declaration) = prepared?;
            let contextKey = format!("toolpkg_main:{}", runtime.packageName);
            let (engine, _lease) = manager.leaseToolPkgMainExecutionEngine(&runtime.packageName).await?;
            let script = reader.mainScript(&runtime).await?;
            if !manager
                .findToolPkgExecutionEngine(&contextKey, &runtime.packageName)
                .is_some_and(|current| Arc::ptr_eq(&current, &engine))
            {
                return Err("ToolPkg execution context has been released or replaced".to_string());
            }
            let event = operit_plugin_sdk::js_sdk::toolpkg::ToolPkgPublicApiEvent {
                payload,
                callerPackage: "host".to_string(),
            };
            let serde_json::Value::Object(event) = serde_json::to_value(event).map_err(|error| error.to_string())?
            else {
                return Err("ToolPkg public API event must serialize to an object".to_string());
            };
            let mut params = event.into_iter().collect::<BTreeMap<_, _>>();
            params.insert(
                "__operit_ui_package_name".to_string(),
                serde_json::Value::String(runtime.packageName.clone()),
            );
            params.insert(
                "toolPkgId".to_string(),
                serde_json::Value::String(runtime.packageName.clone()),
            );
            params.insert(
                "containerPackageName".to_string(),
                serde_json::Value::String(runtime.packageName.clone()),
            );
            params.insert(
                "__operit_execution_context_key".to_string(),
                serde_json::Value::String(contextKey),
            );
            params.insert(
                "__operit_toolpkg_runtime_kind".to_string(),
                serde_json::Value::String("main".to_string()),
            );
            params.insert(
                "__operit_script_screen".to_string(),
                serde_json::Value::String(runtime.mainEntry),
            );
            params.insert(
                "__operit_toolpkg_api_version".to_string(),
                serde_json::Value::String(runtime.apiVersion),
            );
            if let Some(source) = declaration.functionSource {
                params.insert(
                    "__operit_inline_function_name".to_string(),
                    serde_json::Value::String(declaration.function.clone()),
                );
                params.insert(
                    "__operit_inline_function_source".to_string(),
                    serde_json::Value::String(source),
                );
            }
            let executeAt = currentTimeMillis();
            let result = match timeoutMillis {
                Some(timeout) => {
                    engine
                        .execute_script_function_with_timeout_millis(
                            &script,
                            &declaration.function,
                            &params,
                            &BTreeMap::new(),
                            None,
                            true,
                            timeout,
                        )
                        .await
                }
                None => {
                    engine
                        .execute_script_function_async(
                            script,
                            declaration.function.clone(),
                            params,
                            BTreeMap::new(),
                            None,
                            true,
                        )
                        .await
                }
            };
            let completedAt = currentTimeMillis();
            AppLogger::v_with_level(
                "ToolPkgTiming",
                &format!(
                    "kind=public_api package={} function={} api={} prepareMs={} executeMs={} totalMs={} success={}",
                    runtime.packageName,
                    declaration.function,
                    apiName,
                    executeAt.saturating_sub(startedAt),
                    completedAt.saturating_sub(executeAt),
                    completedAt.saturating_sub(startedAt),
                    result.is_ok(),
                ),
                operit_util::AppLogger::VERBOSE_LEVEL_3,
            );
            let raw = result
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("Public API returned no JSON result: {apiName}"))?;
            serde_json::from_str(&raw).map_err(|error| error.to_string())
        }
    }

    /// Requires a real enabled public API owner after the canonical registry has finished loading.
    #[allow(non_snake_case)]
    fn requireToolPkgPublicApiRuntime(
        &self,
        packageName: &str,
    ) -> Result<ToolPkgContainerRuntime, String> {
        self.packageRegistryReadiness.require_ready()?;
        let packageName = packageName.trim();
        if packageName.is_empty() {
            return Err("Public API package name is required".to_string());
        }
        let runtime = self
            .getToolPkgContainerRuntime(packageName)
            .ok_or_else(|| format!("ToolPkg container not found: {packageName}"))?;
        if !self
            .toolPkgManager()
            .isEnabledToolPkgContainer(&runtime.packageName, &self.enabledPackageNamesFromScopes().into_iter().collect::<Vec<_>>())
        {
            return Err(format!(
                "ToolPkg public API owner is disabled: {packageName}"
            ));
        }
        if runtime.publicApi.is_none() {
            return Err(format!("{packageName} does not publish public_api"));
        }
        Ok(runtime)
    }

    /// Marks a package as active for the current prompt session.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn activatePackage(&mut self, packageName: &str) -> bool {
        self.pluginPackageManager.activatePackage(packageName)
    }

    #[allow(non_snake_case)]
    /// Releases one explicitly owned ToolPkg execution engine.
    pub fn releaseToolPkgExecutionEngine(&self, contextKey: &str, containerPackageName: &str) {
        let key = (contextKey.to_string(), containerPackageName.to_string());
        let previous = self.composeDslSessions.rcu(|current| {
            let mut sessions = (**current).clone();
            let count = match sessions.get(&key) {
                Some(ComposeDslContextState::Releasing(count)) => count + 1,
                _ => 1,
            };
            sessions.insert(key.clone(), ComposeDslContextState::Releasing(count));
            sessions
        });
        if let Some(ComposeDslContextState::Open(session)) = previous.get(&key) {
            session.close();
        }
        self.toolPkgManager()
            .releaseToolPkgExecutionEngine(contextKey, containerPackageName);
        self.composeDslSessions.rcu(|current| {
            let mut sessions = (**current).clone();
            match sessions.get_mut(&key) {
                Some(ComposeDslContextState::Releasing(count)) if *count > 1 => *count -= 1,
                _ => { sessions.remove(&key); }
            }
            sessions
        });
    }

    #[allow(non_snake_case)]
    /// Acquires a lease outside the proxy's package-manager lock. Worker startup
    /// authenticates against that same manager, so synchronous proxy dispatch
    /// would deadlock while waiting for the worker to finish initialization.
    pub fn acquireToolPkgExecutionEngine(
        &self,
        contextKey: &str,
        containerPackageName: &str,
    ) -> impl Future<Output = Result<(), String>> + 'static {
        let manager = self.toolPkgManager().clone();
        let contextKey = contextKey.to_string();
        let containerPackageName = containerPackageName.to_string();
        async move {
            manager
                .acquireToolPkgExecutionEngineAsync(&contextKey, &containerPackageName)
                .await
        }
    }

    #[allow(non_snake_case)]
    /// Returns the ToolPkg execution engine for one explicitly owned context.
    pub async fn getToolPkgExecutionEngine(
        &self,
        contextKey: &str,
        containerPackageName: &str,
    ) -> Result<Arc<dyn JsExecutionEngine>, String> {
        self.toolPkgManager()
            .getToolPkgExecutionEngine(contextKey, containerPackageName).await
    }

    /// Captures session state and loads resources after releasing the package manager lock.
    pub fn openComposeDslSession(
        &self,
        contextKey: &str,
        containerPackageName: &str,
    ) -> impl Future<Output = Result<String, String>> + 'static {
        let key = (contextKey.to_string(), containerPackageName.to_string());
        let sessions = self.composeDslSessions.clone();
        let engines = self.toolPkgManager().clone();
        let resources = self.toolPkgTextResources(containerPackageName);
        let engine = engines.findToolPkgExecutionEngine(&key.0, &key.1);
        async move {
            let engine = engine
                .ok_or("Compose execution context has not been acquired or has been released")?;
            let require_owner = || {
                if engines
                    .findToolPkgExecutionEngine(&key.0, &key.1)
                    .is_some_and(|current| Arc::ptr_eq(&current, &engine))
                {
                    Ok(())
                } else {
                    Err("Compose execution context has been released or replaced".to_string())
                }
            };
            let find = |current: &BTreeMap<_, _>| match current.get(&key) {
                Some(ComposeDslContextState::Open(session)) if !session.isClosed() => Ok(Some(session.id())),
                Some(ComposeDslContextState::Releasing(_)) => Err("Compose execution context has been released or replaced".to_string()),
                _ => Ok(None),
            };
            require_owner()?;
            if let Some(id) = find(&sessions.load())? { return Ok(id); }
            let resources = resources.await?;
            let candidate = ToolPkgComposeDslSession::new(engine.clone(), resources);
            let mut result = Ok(None);
            sessions.rcu(|current| {
                result = require_owner().and_then(|_| find(current));
                if !matches!(result, Ok(None)) { return current.clone(); }
                let mut sessions = (**current).clone();
                sessions.insert(key.clone(), ComposeDslContextState::Open(candidate.clone()));
                Arc::new(sessions)
            });
            Ok(result?.unwrap_or_else(|| candidate.id()))
        }
    }

    #[allow(non_snake_case)]
    /// Finds an existing ToolPkg execution engine for a context key.
    pub fn findToolPkgExecutionEngine(
        &self,
        contextKey: &str,
        containerPackageName: &str,
    ) -> Option<Arc<dyn JsExecutionEngine>> {
        self.toolPkgManager()
            .findToolPkgExecutionEngine(contextKey, containerPackageName)
    }

    #[allow(non_snake_case)]
    pub(crate) fn contextInternal(&self) -> &HostManager {
        &self.context
    }

    /// Returns the file-system host required by package-adjacent services.
    pub fn filesystem(&self) -> Arc<VisualFileSystem> {
        self.filesystem.clone()
    }

    #[allow(non_snake_case)]
    pub(crate) fn ensureInitialized(&self) {}

    /// Returns the SDK-owned ToolPkg manager.
    #[allow(non_snake_case)]
    pub(crate) fn toolPkgManager(&self) -> &ToolPkgManager {
        self.pluginPackageManager.toolPkgManager()
    }

    /// Captures teardown independently of the package-manager lock: destroying a
    /// worker can complete host calls which consult that same manager.
    #[allow(non_snake_case)]
    pub fn executionEngineShutdown(&self) -> impl Fn() + Send + Sync + 'static {
        let manager = self.toolPkgManager().clone();
        move || manager.shutdownExecutionEngines()
    }

    /// Returns the SDK-owned ToolPkg manager for mutation.
    #[allow(non_snake_case)]
    fn toolPkgManagerMut(&mut self) -> &mut ToolPkgManager {
        self.pluginPackageManager.toolPkgManagerMut()
    }

    /// Returns the SDK-owned package definition map.
    #[allow(non_snake_case)]
    fn availablePackages(&self) -> &BTreeMap<String, ToolPackage> {
        self.pluginPackageManager.availablePackagesRef()
    }

    /// Returns the SDK-owned package definition map for mutation.
    #[allow(non_snake_case)]
    fn availablePackagesMut(&mut self) -> &mut BTreeMap<String, ToolPackage> {
        self.pluginPackageManager.availablePackagesMut()
    }

    /// Verifies installation seals at package mutation boundaries.
    async fn isInstalledMarketToolPkg(&self, file: &Path) -> Result<bool, String> {
        let root = self.storePaths.runtime_storage_key(file)?;
        let records = self.extensionStore().activeRecords("package").await?;
        let record = records.iter().find(|record| {
            ExtensionStore::root("package", &record.scope)
                .is_ok_and(|directory| format!("{directory}/{}", record.sourceName) == root)
        });
        let installationId = match record {
            Some(record) => decodeMarketToolPkgInstallationId(
                record.settings["installationId"]
                    .as_str()
                    .ok_or("Registered installation seal is missing")?,
            )?,
            None => marketToolPkgInstallationId(&self.dataStore).await?,
        };
        let bytes = self
            .filesystem
            .readFileBytes(&vfsPathString(file))
            .map_err(|e| e.to_string())?;
        Ok(matches!(
            ToolPkgProtection::verifyMarketInstallSeal(&bytes, &installationId),
            Ok(true)
        ))
    }

    /// Captures only the capabilities and shared caches needed for resource I/O.
    fn resourceReader(&self) -> resource_reader::ToolPkgResourceReader {
        resource_reader::ToolPkgResourceReader {
            scheduler: self.context.hostRuntimeTaskSchedulerHost.clone().expect("Package resources require a runtime scheduler"),
            storePaths: self.storePaths.clone(),
            filesystem: self.filesystem.clone(),
            runtimeSupport: self.toolHandler.runtimeSupport(),
            toolPkgArchiveCache: self.toolPkgArchiveCache.clone(),
            toolPkgTextResourceCache: self.toolPkgTextResourceCache.clone(),
        }
    }

    /// Invalidates the shared resources for one package.
    fn deleteToolPkgCacheDir(&self, packageName: &str) {
        let _ = self.resourceReader().deleteToolPkgCacheDir(packageName);
    }

    /// Ensures resources exist for synchronous package installation operations.
    fn ensureToolPkgCache(&self, runtime: &ToolPkgContainerRuntime) -> Option<PathBuf> {
        self.resourceReader().ensureToolPkgCache(runtime)
    }

    /// Captures the package revision before loading text resources outside the manager lock.
    pub fn toolPkgTextResources(
        &self,
        containerPackageName: &str,
    ) -> impl Future<Output = Result<Arc<BTreeMap<String, String>>, String>> + 'static {
        let packageName = self.normalizePackageName(containerPackageName);
        let runtime = self
            .toolPkgManager()
            .getToolPkgContainerRuntime(&packageName);
        let reader = self.resourceReader();
        async move {
            let runtime = runtime.ok_or_else(|| {
                format!("ToolPkg container package is not registered: {packageName}")
            })?;
            reader.toolPkgTextResources(&runtime).await
        }
    }

    /// Resolves a resource for synchronous export operations.
    pub(crate) fn resolveToolPkgResourceFile(
        &self,
        runtime: &ToolPkgContainerRuntime,
        resourcePath: &str,
    ) -> Option<PathBuf> {
        self.resourceReader()
            .resolveToolPkgResourceFile(runtime, resourcePath)
    }

    #[allow(non_snake_case)]
    pub(crate) fn exportToolPkgResource(
        &self,
        runtime: &ToolPkgContainerRuntime,
        resource: &ToolPkgResourceRuntime,
        destinationFile: &Path,
    ) -> bool {
        let Some(resourceFile) = self.resolveToolPkgResourceFile(runtime, &resource.path) else {
            return false;
        };
        if let Some(parent) = destinationFile.parent() {
            if self
                .filesystem
                .makeDirectory(&vfsPathString(parent), true)
                .is_err()
            {
                return false;
            }
        }
        if ToolPkgArchiveParser::isDirectoryResourceMime(Some(&resource.mime)) {
            if !self
                .filesystem
                .fileExists(&vfsPathString(&resourceFile))
                .map(|info| info.exists && info.isDirectory)
                .unwrap_or(false)
            {
                return false;
            }
            self.filesystem
                .zipFiles(&vfsPathString(&resourceFile), &vfsPathString(destinationFile))
                .is_ok()
        } else {
            if !self
                .filesystem
                .fileExists(&vfsPathString(&resourceFile))
                .map(|info| info.exists && !info.isDirectory)
                .unwrap_or(false)
            {
                return false;
            }
            self.filesystem
                .copyFile(&vfsPathString(&resourceFile), &vfsPathString(destinationFile), false)
                .is_ok()
        }
    }

    #[allow(non_snake_case)]
    pub(crate) fn toolPkgContainersInternal(&self) -> BTreeMap<String, ToolPkgContainerRuntime> {
        self.toolPkgManager().getToolPkgContainerRuntimeMap()
    }

    #[allow(non_snake_case)]
    pub(crate) fn toolPkgSubpackageByPackageNameInternal(
        &self,
    ) -> BTreeMap<String, ToolPkgSubpackageRuntime> {
        self.toolPkgManager().getToolPkgSubpackageRuntimeMap()
    }

    /// Returns whether a package has been activated for the current prompt session.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn isPackageActivated(&self, packageName: &str) -> bool {
        self.pluginPackageManager.isPackageActivated(packageName)
    }

    #[allow(non_snake_case)]
    /// Activates a package and returns its system prompt contribution.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn usePackage(&self, packageName: &str) -> impl Future<Output = String> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        let packageName = packageName.to_owned();
        async move {
            Self::editAsync(&manager, |owner| {
                Box::pin(async move { owner.usePackageInternal(&packageName).await })
            }).await
        }
    }

    /// Activates a package while the registry writer is held.
    pub(crate) async fn usePackageInternal(&mut self, packageName: &str) -> String {
        let normalizedPackageName = self.normalizePackageName(packageName);

        if self.isToolPkgContainer(&normalizedPackageName) {
            return format!(
                "ToolPkg container '{}' is not a package and cannot be activated.",
                normalizedPackageName
            );
        }

        if self.isPackageEnabledInternal(&normalizedPackageName).await {
            let Some(toolPackage) = self
                .availablePackages()
                .get(&normalizedPackageName)
                .cloned()
            else {
                return format!("Failed to load package data for: {}", normalizedPackageName);
            };
            let selectedPackage = self.selectToolPackageState(&toolPackage);
            self.activatePackage(&normalizedPackageName);
            return self.generatePackageSystemPrompt(&selectedPackage);
        }

        let skillManager =
            SkillManager::fromDefaultPaths(self.filesystem(), self.storageHost.clone());
        if skillManager
            .getAvailableSkills().await
            .contains_key(&normalizedPackageName)
            && !self
                .toolHandler
                .runtimeSupport()
                .isSkillVisibleToAi(&normalizedPackageName)
                .await
        {
            return format!("Skill '{}' is set to not show to AI", normalizedPackageName);
        }

        if let Some(skillPrompt) = skillManager.getSkillSystemPrompt(&normalizedPackageName).await {
            return skillPrompt;
        }

        if self.isRegisteredMCPServer(&normalizedPackageName).await {
            return self.useMCPServerInternal(&normalizedPackageName).await;
        }

        format!(
            "Package not found: {}. Please import it first or register it as an MCP server.",
            normalizedPackageName
        )
    }

    #[allow(non_snake_case)]
    /// Executes the built-in package activation tool.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn executeUsePackageTool(&mut self, toolName: &str, packageName: &str) -> impl Future<Output = ToolResult> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        let toolName = toolName.to_owned();
        let packageName = packageName.to_owned();
        async move {
            Self::editAsync(&manager, |owner| {
                Box::pin(async move { owner.executeUsePackageToolInternal(&toolName, &packageName).await })
            }).await
        }
    }

    /// Executes the activation tool while the registry writer is held.
    pub(crate) async fn executeUsePackageToolInternal(&mut self, toolName: &str, packageName: &str) -> ToolResult {
        if packageName.trim().is_empty() {
            return ToolResult {
                toolName: toolName.to_string(),
                success: false,
                result: stringResultData(""),
                error: Some("Missing required parameter: package_name".to_string()),
            };
        }

        let normalizedPackageName = self.normalizePackageName(packageName);
        if self.isToolPkgContainer(&normalizedPackageName) {
            return ToolResult {
                toolName: toolName.to_string(),
                success: false,
                result: stringResultData(""),
                error: Some(format!(
                    "ToolPkg container '{}' is not a package and cannot be activated.",
                    normalizedPackageName
                )),
            };
        }

        let skillManager =
            SkillManager::fromDefaultPaths(self.filesystem(), self.storageHost.clone());
        if skillManager
            .getAvailableSkills().await
            .contains_key(&normalizedPackageName)
            && !self
                .toolHandler
                .runtimeSupport()
                .isSkillVisibleToAi(&normalizedPackageName)
                .await
        {
            return ToolResult {
                toolName: toolName.to_string(),
                success: false,
                result: stringResultData(""),
                error: Some(format!(
                    "Skill '{}' is set to not show to AI",
                    normalizedPackageName
                )),
            };
        }

        ToolResult {
            toolName: toolName.to_string(),
            success: true,
            result: stringResultData(self.usePackageInternal(&normalizedPackageName).await),
            error: None,
        }
    }

    #[allow(non_snake_case)]
    /// Projects enabled packages from container activation and each child's declared state.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn getEnabledPackageNames(&self) -> impl Future<Output = Vec<String>> + 'static {
        let snapshot = self.clone();
        async move { snapshot.getEnabledPackageNamesInternal().await }
    }

    /// Reads the enabled projection from this registry snapshot and A2A settings.
    async fn getEnabledPackageNamesInternal(&self) -> Vec<String> {
        let mut enabledPackageNames = self.enabledPackageNamesFromScopes();
        self.includeEnabledAgents(&mut enabledPackageNames).await;
        enabledPackageNames.into_iter().collect()
    }

    /// Reads each published A2A installation once for a batch of package names.
    async fn includeEnabledAgents(&self, enabledPackageNames: &mut BTreeSet<String>) {
        let availablePackages = self.availablePackages();
        // A2A state can only affect packages already published by reloadA2APackages.
        if !availablePackages.values().any(is_a2a_package) {
            return;
        }
        if let Ok(repository) = A2ARepository::new(self.context.as_ref().clone()) {
            if let Ok(records) = repository.records().await {
                for record in records {
                    let name = crate::tools::a2a::A2ARepository::package_name(&record.id);
                    if availablePackages.get(&name).is_some_and(|package| is_a2a_package(package)) {
                        if A2ARepository::config_from_record(&record).is_ok_and(|config| !config.disabled) {
                            enabledPackageNames.insert(name);
                        } else {
                            enabledPackageNames.remove(&name);
                        }
                    }
                }
            }
        }
    }

    /// Provides prompt metadata without copying scripts or resolving each package separately.
    pub fn enabledPackageDescriptions(&self, useEnglish: bool) -> impl Future<Output = Vec<(String, String)>> + 'static {
        let snapshot = self.clone();
        async move {
            let mut enabled = snapshot.getEnabledPackageNameSetInternal();
            snapshot.includeEnabledAgents(&mut enabled).await;
            enabled.into_iter().filter_map(|name| {
                if snapshot.isToolPkgContainer(&name) { return None; }
                let package = snapshot.availablePackages().get(&name)?;
                Some((name, package.description.resolve(useEnglish)))
            }).collect()
        }
    }

    /// Lists SDK packages from the current registry without probing storage for each package.
    pub(crate) fn catalogPackageNames(&self) -> BTreeSet<String> {
        let mut enabled = self.getEnabledPackageNameSetInternal();
        for name in self.pluginPackageManager.enabledPackageNames() {
            if self.availablePackages().get(&name).is_some_and(is_a2a_package) {
                enabled.insert(name);
            }
        }
        enabled.extend(self.mcpManager.catalogServerNames().into_iter()
            .filter(|name| self.availablePackages().contains_key(name)));
        enabled
    }

    /// Selects tools for one enabled plugin using the owner's child settings.
    pub fn enabledSubpackageToolNames(&self, plugin: &ToolPkgContainerRuntime) -> Vec<String> {
        let states = self.getToolPkgSubpackageStatesInternal();
        plugin.subpackages.iter()
            .filter(|sub| states.get(&sub.packageName) == Some(&true))
            .filter_map(|sub| self.effectiveTools(&sub.packageName))
            .flat_map(|(_, tools)| tools.into_iter().map(|tool| tool.name.clone()))
            .collect()
    }

    /// Projects activation from one snapshot of the published ToolPkg ownership settings.
    fn enabledPackageNamesFromScopes(&self) -> BTreeSet<String> {
        let availablePackages = self.availablePackages();
        let subpackages = self.toolPkgSubpackageByPackageNameInternal();
        let scopes = self.scopeState.0.load();
        let mut enabledPackageNames = self.packageNamesFromScopes(&scopes, "enabledNames");
        enabledPackageNames.retain(|name| availablePackages.contains_key(name) && !subpackages.contains_key(name));
        let disabledPackageNames = self.packageNamesFromScopes(&scopes, "disabledNames");
        for package in availablePackages.values().filter(|package| !subpackages.contains_key(&package.name)) {
            if package.is_built_in && package.enabled_by_default && !disabledPackageNames.contains(&package.name) {
                enabledPackageNames.insert(package.name.clone());
            }
        }
        let states = self.subpackageStatesFromScopes(&scopes, &subpackages);
        for child in subpackages.values() {
            if enabledPackageNames.contains(&child.containerPackageName) && states[&child.packageName] {
                enabledPackageNames.insert(child.packageName.clone());
            }
        }
        enabledPackageNames
    }

    /// Excludes blocked owners and their children after resolving dependencies once.
    #[allow(non_snake_case)]
    pub(crate) fn getEnabledPackageNameSetInternal(&self) -> BTreeSet<String> {
        let requested = self.enabledPackageNamesFromScopes().into_iter().collect::<Vec<_>>();
        let active = self.toolPkgManager().getEnabledToolPkgContainerRuntimes(&requested)
            .into_iter().map(|runtime| runtime.packageName).collect::<BTreeSet<_>>();
        let children = self.toolPkgSubpackageByPackageNameInternal();
        requested.into_iter().filter(|name| {
            if let Some(child) = children.get(name) { return active.contains(&child.containerPackageName); }
            !self.toolPkgManager().isToolPkgContainer(name) || active.contains(name)
        }).collect()
    }

    /// Applies persisted child preferences to their manifest-declared initial states.
    #[allow(non_snake_case)]
    pub(crate) fn getToolPkgSubpackageStatesInternal(&self) -> BTreeMap<String, bool> {
        self.subpackageStatesFromScopes(&self.scopeState.0.load(), &self.toolPkgSubpackageByPackageNameInternal())
    }

    #[allow(non_snake_case)]
    /// Returns the package's effective state from the shared enabled-package projection.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn isPackageEnabled(&self, packageName: &str) -> impl Future<Output = bool> + 'static {
        let snapshot = self.clone();
        let packageName = packageName.to_owned();
        async move { snapshot.isPackageEnabledInternal(&packageName).await }
    }

    /// Evaluates package enablement against this registry snapshot.
    async fn isPackageEnabledInternal(&self, packageName: &str) -> bool {
        let name = self.normalizePackageName(packageName);
        if self.availablePackages().get(&name).is_some_and(is_a2a_package) {
            let id = name.strip_prefix(crate::tools::a2a::A2ARepository::PACKAGE_PREFIX).expect("A2A package prefix");
            let Ok(repository) = A2ARepository::new(self.context.as_ref().clone()) else { return false; };
            return repository.config(id).await.is_ok_and(|config| !config.disabled);
        }
        let requested = self.enabledPackageNamesFromScopes().into_iter().collect::<Vec<_>>();
        self.isPackageEnabledIn(&name, &requested)
    }

    /// Resolves effective activation given the requested package names.
    fn isPackageEnabledIn(&self, name: &str, requested: &[String]) -> bool {
        if !requested.iter().any(|requested| requested == name) { return false; }
        if let Some(child) = self.toolPkgManager().resolveToolPkgSubpackageRuntimeInternal(name) {
            return self.toolPkgManager().isEnabledToolPkgContainer(&child.containerPackageName, requested);
        }
        if self.isToolPkgContainer(name) {
            return self.toolPkgManager().isEnabledToolPkgContainer(&name, requested);
        }
        true
    }

    #[allow(non_snake_case)]
    /// Returns package names currently active in the prompt session.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn getActivePackageNames(&self) -> Vec<String> {
        self.pluginPackageManager.activePackageNames()
    }

    #[allow(non_snake_case)]
    /// Enables a package and loads its tools into available package state.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn enablePackage(&mut self, packageName: &str) -> impl Future<Output = String> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        let packageName = packageName.to_owned();
        async move {
            let prepared = Self::editAsync(&manager, |owner| Box::pin(owner.prepareEnablePackage(packageName))).await;
            let (message, container) = match prepared {
                Ok(prepared) => prepared,
                Err(message) => return message,
            };
            if let Err(error) = Self::reloadRegistry(Arc::clone(&manager)).await { return error; }
            if let Some(container) = container {
                if let Err(error) = Self::edit(&manager, |owner| owner.validateEnabledToolPkg(&container)).await { return error; }
            }
            message
        }
    }

    /// Updates enablement under the registry writer before scheduling a catalog reload.
    async fn prepareEnablePackage(&mut self, packageName: String) -> Result<(String, Option<String>), String> {
        let normalizedPackageName = self.normalizePackageName(&packageName);
        if normalizedPackageName.trim().is_empty() {
            return Err("Package name cannot be empty".to_string());
        }
        if self.availablePackages().get(&normalizedPackageName).is_some_and(|package| is_a2a_package(package)) {
            let id = normalizedPackageName.strip_prefix(crate::tools::a2a::A2ARepository::PACKAGE_PREFIX).expect("A2A package prefix");
            let saved = match crate::tools::a2a::A2ARepository::A2ARepository::new(self.context.as_ref().clone()) {
                Ok(repository) => repository.set_enabled(id, true).await,
                Err(error) => Err(error),
            };
            return Err(match saved {
                Ok(()) => {
                    self.pluginPackageManager.enablePackage(&normalizedPackageName);
                    format!("Enabled A2A package: {normalizedPackageName}")
                }
                Err(error) => error,
            });
        }

        if !self
            .availablePackages()
            .contains_key(&normalizedPackageName)
        {
            return Err(format!(
                "Package not found in available packages: {}",
                normalizedPackageName
            ));
        }

        let mut enabledPackageNames = BTreeSet::from_iter(self.getEnabledPackageNamesInternal().await);
        let mut subpackageStates = self.getToolPkgSubpackageStatesInternal();

        if self
            .toolPkgManager()
            .getToolPkgContainerRuntime(&normalizedPackageName)
            .is_some()
        {
            let containerAlreadyEnabled = enabledPackageNames.contains(&normalizedPackageName);
            enabledPackageNames.insert(normalizedPackageName.clone());
            let names = enabledPackageNames.into_iter().collect::<Vec<_>>();
            if let Err(error) = self.saveEnabledPackageNames(&names).await {
                return Err(format!(
                    "Failed to enable ToolPkg container '{}': {}",
                    normalizedPackageName, error
                ));
            }
            if let Err(error) = self.removeFromDisabledPackages(&normalizedPackageName).await {
                return Err(format!(
                    "Failed to enable ToolPkg container '{}': {}",
                    normalizedPackageName, error
                ));
            }
            if containerAlreadyEnabled {
                return Err(format!(
                    "ToolPkg container '{}' is already enabled",
                    normalizedPackageName
                ));
            }
            return Ok((format!("Successfully enabled toolpkg container: {}", normalizedPackageName), Some(normalizedPackageName)));
        }

        if let Some(subpackageRuntime) = self
            .toolPkgManager()
            .resolveToolPkgSubpackageRuntimeInternal(&normalizedPackageName)
        {
            enabledPackageNames.insert(subpackageRuntime.containerPackageName.clone());
            subpackageStates.insert(normalizedPackageName.clone(), true);
            let names = enabledPackageNames.into_iter().collect::<Vec<_>>();
            if let Err(error) = self.saveEnabledPackageNames(&names).await {
                return Err(format!(
                    "Failed to enable ToolPkg subpackage '{}': {}",
                    normalizedPackageName, error
                ));
            }
            if let Err(error) = self.saveToolPkgSubpackageStates(&subpackageStates).await {
                return Err(format!(
                    "Failed to save ToolPkg subpackage states '{}': {}",
                    normalizedPackageName, error
                ));
            }
            if let Err(error) =
                self.removeFromDisabledPackages(&subpackageRuntime.containerPackageName).await
            {
                return Err(format!(
                    "Failed to enable ToolPkg subpackage '{}': {}",
                    normalizedPackageName, error
                ));
            }
            return Ok((format!("Successfully enabled toolpkg subpackage: {}", normalizedPackageName), Some(subpackageRuntime.containerPackageName)));
        }

        if enabledPackageNames.contains(&normalizedPackageName) {
            return Err(format!("Package '{}' is already enabled", normalizedPackageName));
        }
        enabledPackageNames.insert(normalizedPackageName.clone());
        let names = enabledPackageNames.into_iter().collect::<Vec<_>>();
        if let Err(error) = self.saveEnabledPackageNames(&names).await {
            return Err(format!(
                "Failed to enable package '{}': {}",
                normalizedPackageName, error
            ));
        }
        if let Err(error) = self.removeFromDisabledPackages(&normalizedPackageName).await {
            return Err(format!(
                "Failed to enable package '{}': {}",
                normalizedPackageName, error
            ));
        }
        Ok((format!("Successfully enabled package: {}", normalizedPackageName), None))

    }

    #[allow(non_snake_case)]
    /// Disables a package and removes its tools from active package state.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn disablePackage(&self, packageName: &str) -> impl Future<Output = String> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        let packageName = packageName.to_owned();
        async move {
            Self::editAsync(&manager, |owner| {
                Box::pin(async move { owner.disablePackageInternal(&packageName).await })
            })
            .await
        }
    }

    /// Updates stored enablement and unregisters the disabled package tools.
    async fn disablePackageInternal(&mut self, packageName: &str) -> String {
        let normalizedPackageName = self.normalizePackageName(packageName);
        if self.availablePackages().get(&normalizedPackageName).is_some_and(|package| is_a2a_package(package)) {
            let id = normalizedPackageName.strip_prefix(crate::tools::a2a::A2ARepository::PACKAGE_PREFIX).expect("A2A package prefix");
            let saved = match crate::tools::a2a::A2ARepository::A2ARepository::new(self.context.as_ref().clone()) {
                Ok(repository) => repository.set_enabled(id, false).await,
                Err(error) => Err(error),
            };
            match saved {
                Ok(()) => {
                    self.pluginPackageManager.disablePackage(&normalizedPackageName);
                    self.unregisterPackageTools(&normalizedPackageName);
                    return format!("Disabled A2A package: {normalizedPackageName}");
                }
                Err(error) => return error,
            }
        }
        let mut enabledPackageNames = BTreeSet::from_iter(self.getEnabledPackageNamesInternal().await);
        let mut subpackageStates = self.getToolPkgSubpackageStatesInternal();
        self.pluginPackageManager
            .deactivatePackage(&normalizedPackageName);

        if let Some(containerRuntime) = self
            .toolPkgManager()
            .getToolPkgContainerRuntime(&normalizedPackageName)
        {
            let mut packageWasRemoved = enabledPackageNames.remove(&normalizedPackageName);
            self.unregisterPackageTools(&normalizedPackageName);
            for subpackage in containerRuntime.subpackages {
                packageWasRemoved =
                    enabledPackageNames.remove(&subpackage.packageName) || packageWasRemoved;
                self.unregisterPackageTools(&subpackage.packageName);
            }
            let names = enabledPackageNames.into_iter().collect::<Vec<_>>();
            if let Err(error) = self.saveEnabledPackageNames(&names).await {
                return format!(
                    "Failed to disable ToolPkg container '{}': {}",
                    normalizedPackageName, error
                );
            }
            if let Err(error) = self.addToDisabledIfDefaultEnabled(&normalizedPackageName).await {
                return format!(
                    "Failed to disable ToolPkg container '{}': {}",
                    normalizedPackageName, error
                );
            }
            self.deleteToolPkgCacheDir(&normalizedPackageName);
            self.toolPkgManager()
                .revokeContainerExecutionContexts(&normalizedPackageName);
            self.loadAvailablePackages();
            if packageWasRemoved {
                return format!(
                    "Successfully disabled toolpkg container: {}",
                    normalizedPackageName
                );
            }
            return format!(
                "ToolPkg container is already disabled: {}",
                normalizedPackageName
            );
        }

        if self
            .toolPkgManager()
            .resolveToolPkgSubpackageRuntimeInternal(&normalizedPackageName)
            .is_some()
        {
            let packageWasRemoved = enabledPackageNames.remove(&normalizedPackageName);
            subpackageStates.insert(normalizedPackageName.clone(), false);
            self.unregisterPackageTools(&normalizedPackageName);
            if let Err(error) = self.saveToolPkgSubpackageStates(&subpackageStates).await {
                return format!(
                    "Failed to save ToolPkg subpackage states '{}': {}",
                    normalizedPackageName, error
                );
            }
            self.notifyToolPkgRuntimeChangeListeners();
            if packageWasRemoved {
                return format!(
                    "Successfully disabled toolpkg subpackage: {}",
                    normalizedPackageName
                );
            }
            return format!(
                "ToolPkg subpackage is already disabled: {}",
                normalizedPackageName
            );
        }

        let packageWasRemoved = enabledPackageNames.remove(&normalizedPackageName);
        self.unregisterPackageTools(&normalizedPackageName);
        if let Err(error) = self.addToDisabledIfDefaultEnabled(&normalizedPackageName).await {
            return format!(
                "Failed to disable package '{}': {}",
                normalizedPackageName, error
            );
        }
        if packageWasRemoved {
            let names = enabledPackageNames.into_iter().collect::<Vec<_>>();
            if let Err(error) = self.saveEnabledPackageNames(&names).await {
                return format!(
                    "Failed to disable package '{}': {}",
                    normalizedPackageName, error
                );
            }
            self.loadAvailablePackages();
            return format!("Successfully disabled package: {}", normalizedPackageName);
        }
        format!("Package is already disabled: {}", normalizedPackageName)
    }

    #[allow(non_snake_case)]
    /// Removes custom code from built-in identities or deletes the selected package installation.
    pub fn deletePackage(&self, packageName: &str) -> impl Future<Output = bool> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        let packageName = packageName.to_owned();
        async move {
            Self::editAsync(&manager, |owner| {
                Box::pin(async move { owner.deletePackageInternal(&packageName).await })
            })
            .await
        }
    }

    /// Removes an installation or restores a built-in package from its default source.
    async fn deletePackageInternal(&mut self, packageName: &str) -> bool {
        if self.availablePackages().get(packageName).is_some_and(|package| is_a2a_package(package)) {
            let id = packageName.strip_prefix(crate::tools::a2a::A2ARepository::PACKAGE_PREFIX).expect("A2A package prefix");
            let deleted = match crate::tools::a2a::A2ARepository::A2ARepository::new(self.context.as_ref().clone()) {
                Ok(repository) => repository.delete(id).await,
                Err(error) => Err(error),
            };
            if deleted.is_err() { return false; }
            self.reloadA2APackagesInternal().await;
            return true;
        }
        let name = match self
            .toolPkgManager()
            .resolveToolPkgSubpackageRuntimeInternal(packageName)
        {
            Some(child) => child.containerPackageName,
            None => self.normalizePackageName(packageName),
        };
        let record = match self.extensionStore().record("package", &name).await {
            Ok(record) => record,
            Err(error) => {
                self.recordManualToolPkgLoadIssue(
                    &name,
                    Some(&name),
                    "delete_failed",
                    &error,
                    "package",
                );
                return false;
            }
        };
        if record.settings["customized"] == true {
            if let Err(error) = self.extensionStore().removePackageCustomization(&name).await {
                self.recordManualToolPkgLoadIssue(&name, Some(&name), "delete_failed", &error, "package");
                return false;
            }
            self.loadAvailablePackages();
            return true;
        }
        self.disablePackageInternal(&name).await;
        if let Err(error) = self.extensionStore().delete("package", &name, self.context.runtimeSqliteHost.clone().expect("Extension mutation requires runtime SQLite")).await {
            self.recordManualToolPkgLoadIssue(
                &name,
                Some(&name),
                "delete_failed",
                &error,
                "package",
            );
            return false;
        }
        self.loadAvailablePackages();
        true
    }

    /// Resolves installed records and files that a load failure can actually remove.
    #[allow(non_snake_case)]
    async fn failedPackageDeletionTarget(
        &self,
        issue: &ToolPkgLoadIssue,
    ) -> Result<FailedPackageDeletionTarget, String> {
        if issue.code == "duplicate_scope" { return Err("A skipped local installation is not a load failure".into()); }
        let source = Path::new(&issue.sourcePath);
        let installedScope = ["device", "space"].into_iter().find(|scope| {
            let root = ExtensionStore::root("package", scope).expect("valid package scope");
            source.parent() == Some(self.storePaths.runtime_storage_path(&root).as_path())
        });
        let records = self.extensionStore().activeRecords("package").await?;
        // Even an unreadable archive can still have a registered installation owner.
        let owner = if issue.packageName.is_none() {
            records
                .iter()
                .find(|record| {
                    Some(record.scope.as_str()) == installedScope
                        && source.file_name().and_then(|name| name.to_str())
                            == Some(record.sourceName.as_str())
                })
                .map(|record| record.id.clone())
        } else {
            issue.packageName.clone()
        };
        let sourceOnly = issue.code == "duplicate_package"
            && owner
                .as_ref()
                .is_some_and(|name| self.availablePackages().contains_key(name));
        let owner = owner.filter(|name| {
            !sourceOnly && records.iter().any(|record| record.id == *name)
        });
        // Parse failures may have no identity or installation record. Only remove a file
        // directly inside an installation directory, never an asset or a scan directory.
        let sourcePath = if installedScope.is_some() {
            let info = self
                .filesystem
                .fileExists(&issue.sourcePath)
                .map_err(|error| error.to_string())?;
            (info.exists && !info.isDirectory).then(|| issue.sourcePath.clone())
        } else {
            None
        };
        Ok(FailedPackageDeletionTarget { owner, sourcePath })
    }

    /// Identifies a failed import operation whose diagnostic can be cleared independently.
    #[allow(non_snake_case)]
    fn isManualImportFailure(&self, issue: &ToolPkgLoadIssue) -> bool {
        matches!(issue.code.as_str(), "import_failed" | "market_import_failed")
            && self.manualToolPkgLoadIssues.iter().any(|current| current == issue)
    }

    /// Reports whether a failed import record or installed failure source can be removed.
    #[allow(non_snake_case)]
    pub fn canDeleteToolPkgLoadIssue(&self, issue: &ToolPkgLoadIssue) -> impl Future<Output = Result<bool, String>> + 'static {
        let snapshot = self.clone();
        let issue = issue.clone();
        async move { snapshot.canDeleteToolPkgLoadIssueInternal(&issue).await }
    }

    /// Checks whether the issue has a deletable source in this snapshot.
    async fn canDeleteToolPkgLoadIssueInternal(&self, issue: &ToolPkgLoadIssue) -> Result<bool, String> {
        if issue.code == "duplicate_scope" { return Ok(false); }
        if self.isManualImportFailure(issue) { return Ok(true); }
        if issue.packageKind == "a2a" {
            return Ok(self.extensionStore().records("a2a").await?.iter().any(|record| Some(&record.id) == issue.packageName.as_ref()));
        }
        let target = self.failedPackageDeletionTarget(issue).await?;
        Ok(target.owner.is_some() || target.sourcePath.is_some())
    }

    /// Clears a failed import record or deletes the installed source of a current load failure.
    #[allow(non_snake_case)]
    pub fn deleteToolPkgLoadIssue(&self, issue: ToolPkgLoadIssue) -> impl Future<Output = Result<(), String>> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        async move {
            Self::editAsync(&manager, |owner| Box::pin(Self::deleteToolPkgLoadIssueInEdit(owner, issue))).await
        }
    }

    /// Removes a load issue selected within the caller's registry edit.
    pub async fn deleteToolPkgLoadIssueInEdit(
        owner: &mut Self,
        issue: ToolPkgLoadIssue,
    ) -> Result<(), String> {
        let issue = owner
            .getToolPkgLoadIssues()
            .into_iter()
            .find(|current| {
                current.sourcePath == issue.sourcePath
                    && current.packageName == issue.packageName
                    && current.code == issue.code
                    && current.packageKind == issue.packageKind
            })
            .ok_or("Package load issue is no longer present; refresh the package list")?;
        if owner.isManualImportFailure(&issue) {
            Arc::make_mut(&mut owner.manualToolPkgLoadIssues).retain(|current| current != &issue);
            operit_store::ExtensionStore::notifyCatalogChanged();
            return Ok(());
        }
        if issue.packageKind == "a2a" {
            let id = issue.packageName.as_deref().ok_or("A2A load issue has no installation identity")?;
            crate::tools::a2a::A2ARepository::A2ARepository::new(owner.context.as_ref().clone())?.delete(id).await?;
            owner.reloadA2APackagesInternal().await;
            return Ok(());
        }
        let target = owner.failedPackageDeletionTarget(&issue).await?;
        let mut removed = false;
        if let Some(name) = target.owner.as_deref() {
            owner.disablePackageInternal(name).await;
            removed = owner.extensionStore().deleteFailedPackageInstallations(name, owner.context.runtimeSqliteHost.clone().expect("Extension mutation requires runtime SQLite")).await?;
        }
        if let Some(sourcePath) = target.sourcePath {
            let info = owner
                .filesystem
                .fileExists(&sourcePath)
                .map_err(|error| error.to_string())?;
            if info.exists && !info.isDirectory {
                owner.filesystem
                    .deleteFile(&sourcePath, false)
                    .map_err(|error| error.to_string())?;
                removed = true;
            }
        }
        if !removed {
            return Err("No installed package source was found for this load issue".into());
        }
        owner.clearManualToolPkgLoadIssues(&issue.sourcePath, issue.packageName.as_deref());
        owner.loadAvailablePackages();
        operit_store::ExtensionStore::notifyCatalogChanged();
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Enables a ToolPkg container through the normal package enable flow.
    pub fn enableToolPkgContainer(&mut self, containerPackageName: &str) -> impl Future<Output = String> + 'static {
        self.enablePackage(containerPackageName)
    }

    #[allow(non_snake_case)]
    /// Disables a ToolPkg container through the normal package disable flow.
    pub fn disableToolPkgContainer(&self, containerPackageName: &str) -> impl Future<Output = String> + 'static {
        self.disablePackage(containerPackageName)
    }

    /// Materializes newly enabled declarations before publishing runtime changes to consumers.
    fn validateEnabledToolPkg(&mut self, packageName: &str) -> Result<(), String> {
        let runtime = self.toolPkgManager().getToolPkgContainerRuntime(packageName)
            .ok_or_else(|| {
                let messages = self.getToolPkgLoadIssues().iter()
                    .map(|issue| issue.message.as_str()).collect::<Vec<_>>().join("\n");
                format!("Failed to load enabled ToolPkg '{packageName}': {messages}")
            })?;
        self.ensureToolPkgCache(&runtime);
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Returns whether a package name belongs to a ToolPkg container runtime.
    pub fn isToolPkgContainer(&self, packageName: &str) -> bool {
        self.toolPkgManager().isToolPkgContainer(packageName)
    }

    #[allow(non_snake_case)]
    /// Returns whether a package name is a ToolPkg subpackage.
    pub fn isToolPkgSubpackage(&self, packageName: &str) -> bool {
        ToolPkgPackageService::new(self).isToolPkgSubpackage(packageName)
    }

    #[allow(non_snake_case)]
    /// Returns whether a package is visible as a top-level package.
    pub fn isTopLevelPackage(&self, packageName: &str) -> bool {
        self.ensureInitialized();
        self.resolveToolPkgSubpackageRuntimeInternal(packageName)
            .is_none()
    }

    #[allow(non_snake_case)]
    /// Returns available packages excluding ToolPkg subpackages.
    pub fn getTopLevelAvailablePackages(&self) -> BTreeMap<String, ToolPackage> {
        self.ensureInitialized();
        let toolPkgSubpackages = self.toolPkgSubpackageByPackageNameInternal();
        self.getAvailablePackages()
            .into_iter()
            .filter(|(packageName, _)| !toolPkgSubpackages.contains_key(packageName))
            .collect()
    }

    #[allow(non_snake_case)]
    /// Returns packages that can be executed directly as tools.
    pub fn getExecutableAvailablePackages(&self) -> BTreeMap<String, ToolPackage> {
        self.ensureInitialized();
        self.getAvailablePackages()
            .into_iter()
            .filter(|(packageName, _)| !self.isToolPkgContainer(packageName))
            .collect()
    }

    #[allow(non_snake_case)]
    /// Returns localized details for all registered ToolPkg containers.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn getToolPkgPluginContainerDetails(
        &self,
        useEnglish: bool,
    ) -> Vec<ToolPkgContainerDetails> {
        self.ensureInitialized();
        self.toolPkgContainersInternal()
            .keys()
            .filter_map(|packageName| self.getToolPkgContainerDetails(packageName, useEnglish))
            .collect()
    }

    /// Requires one registered active container without copying or ordering the active catalog.
    #[allow(non_snake_case)]
    pub(crate) fn requireEnabledToolPkgContainer(&self, packageName: &str) -> Result<(), String> {
        self.packageRegistryReadiness.require_ready()?;
        let manager = self.toolPkgManager();
        if !manager.isToolPkgContainer(packageName) {
            return Err(format!(
                "Plugin execution owner is not registered: {packageName}"
            ));
        }
        if !manager.isEnabledToolPkgContainer(packageName, &self.enabledPackageNamesFromScopes().into_iter().collect::<Vec<_>>()) {
            return Err(format!("Plugin execution owner is disabled: {packageName}"));
        }
        Ok(())
    }

    /// Observes ToolPkg source-code replacements as JSON `{ "seq": number, "packages": [names] }`.
    /// Pure enable/disable toggles and unchanged rescans never emit.
    #[allow(non_snake_case)]
    pub fn toolPkgCodeUpdatesFlow(&self) -> operit_store::PreferencesDataStore::StateFlow<String> {
        code_update_broadcaster().observe(self.toolPkgManager())
    }

    /// Returns executable ToolPkg containers in prerequisite order.
    pub fn getEnabledToolPkgContainerRuntimes(&self) -> Vec<ToolPkgContainerRuntime> {
        self.toolPkgManager().getEnabledToolPkgContainerRuntimes(&self.enabledPackageNamesFromScopes().into_iter().collect::<Vec<_>>())
    }

    #[allow(non_snake_case)]
    /// Returns the dependency-ordered catalog with diagnostics for blocked containers.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn getToolPkgContainerRuntimes(&self) -> Vec<ToolPkgContainerRuntime> {
        self.toolPkgManager().resolveToolPkgDependencies(&self.enabledPackageNamesFromScopes().into_iter().collect::<Vec<_>>())
    }

    #[allow(non_snake_case)]
    /// Returns localized details for a ToolPkg container.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn getToolPkgContainerDetails(
        &self,
        packageName: &str,
        useEnglish: bool,
    ) -> Option<ToolPkgContainerDetails> {
        ToolPkgPackageService::new(self).getToolPkgContainerDetails(packageName, useEnglish)
    }

    #[allow(non_snake_case)]
    /// Reads the manifest-declared logo bytes for one ToolPkg container once the canonical
    /// package snapshot is ready: a read before startup finished waits for it rather than
    /// answering that the package declares no logo.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn readToolPkgLogoBytes(
        &self,
        packageName: &str,
    ) -> impl Future<Output = Result<Option<ToolPkgLogoBytes>, String>> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        let normalizedPackageName = self.normalizePackageName(packageName);
        async move {
            Self::withReady(manager, |manager| {
                let runtime = manager
                    .toolPkgManager()
                    .getToolPkgContainerRuntime(&normalizedPackageName);
                let Some(runtime) = runtime else {
                    return Ok(None);
                };
                let Some(logoResource) = runtime.logoResource.clone() else {
                    return Ok(None);
                };
                let Some(file_name) = Path::new(&logoResource.path)
                    .file_name()
                    .and_then(|name| name.to_str())
                else {
                    return Ok(None);
                };
                let Some(bytes) =
                    manager.readToolPkgResourceBytes(&runtime, &logoResource.path)
                else {
                    return Ok(None);
                };
                Ok(Some(ToolPkgLogoBytes {
                    resourceKey: logoResource.key,
                    mimeType: logoResource.mime,
                    fileName: file_name.to_string(),
                    bytes,
                }))
            })
            .await
        }
    }

    #[allow(non_snake_case)]
    /// Returns enabled ToolPkg context-menu items applicable to one message sender.
    pub fn getToolPkgChatMessageMenuItems(
        &self,
        sender: &str,
        useEnglish: bool,
    ) -> Vec<ToolPkgChatMessageMenuItem> {
        let normalizedSender = sender.trim().to_ascii_lowercase();
        let mut items = self
            .getEnabledToolPkgContainerRuntimes()
            .into_iter()
            .flat_map(|runtime| {
                let normalizedSender = normalizedSender.clone();
                runtime
                    .chatMessageMenuItems
                    .into_iter()
                    .filter(move |item| {
                        item.senders.is_empty()
                            || item
                                .senders
                                .iter()
                                .any(|allowed| allowed == &normalizedSender)
                    })
                    .map(move |item| ToolPkgChatMessageMenuItem {
                        containerPackageName: runtime.packageName.clone(),
                        itemId: item.id,
                        title: item.title.resolve(useEnglish),
                        icon: item.icon,
                        order: item.order,
                        dialog: item.dialog.map(|dialog| {
                            operit_plugin_sdk::toolpkg::ToolPkgPackageModels::ToolPkgChatMessageMenuDialog {
                                screen: dialog.screen,
                                screenExport: dialog.screenExport,
                                title: dialog.title.resolve(useEnglish),
                            }
                        }),
                    })
            })
            .collect::<Vec<_>>();
        items.sort_by(|left, right| {
            left.order
                .cmp(&right.order)
                .then(left.title.cmp(&right.title))
                .then(left.containerPackageName.cmp(&right.containerPackageName))
                .then(left.itemId.cmp(&right.itemId))
        });
        items
    }

    #[allow(non_snake_case)]
    /// Executes one enabled ToolPkg chat message context-menu item.
    pub fn invokeToolPkgChatMessageMenuItem(
        &self,
        containerPackageName: &str,
        itemId: &str,
        chatId: &str,
        messageIndex: i32,
        message: serde_json::Value,
    ) -> impl Future<Output = Result<Option<String>, String>> + 'static {
        let manager = self.toolPkgManager().clone();
        let enabled = self.enabledPackageNamesFromScopes().into_iter().collect::<Vec<_>>();
        let prepared = (|| {
            let packageName = self.normalizePackageName(containerPackageName);
            let runtime = self
                .getEnabledToolPkgContainerRuntimes()
                .into_iter()
                .find(|runtime| runtime.packageName == packageName)
                .ok_or_else(|| format!("Enabled ToolPkg container not found: {packageName}"))?;
            let item = runtime
                .chatMessageMenuItems
                .iter()
                .find(|item| item.id == itemId.trim())
                .ok_or_else(|| {
                    format!(
                        "ToolPkg chat message menu item not found: {}:{}",
                        runtime.packageName,
                        itemId.trim()
                    )
                })?;
            Ok::<_, String>(ToolPkgHookInvocation {
                containerPackageName: runtime.packageName.clone(),
                functionName: item.function.clone(),
                event: operit_plugin_sdk::toolpkg::ToolPkgCommonPluginConstants::TOOLPKG_EVENT_CHAT_MESSAGE_MENU_ITEM.to_string(),
                eventName: Some("chat_message_menu_item_click".into()),
                pluginId: Some(item.id.clone()), inlineFunctionSource: item.functionSource.clone(),
                eventPayload: serde_json::json!({"action": "click", "chatId": chatId,
                    "messageIndex": messageIndex, "menuItemId": item.id, "message": message}),
                executionContextKey: None, runtimeKind: None, envOverrides: BTreeMap::new(),
                timestampMs: currentTimeMillis(), timeoutMillis: None,
                dispatchIntermediateOnMain: true, onIntermediateResult: None,
            })
        })();
        async move {
            manager
                .dispatchToolPkgHook(&enabled, prepared?)
                .await
                .map_err(|error| error.to_string())
        }
    }

    #[allow(non_snake_case)]
    /// Returns UI routes exposed by ToolPkg modules for one runtime target.
    pub fn getToolPkgUiRoutes(&self, runtime: &str, useEnglish: bool) -> Vec<ToolPkgUiRoute> {
        ToolPkgPackageService::new(self).getToolPkgUiRoutes(runtime, useEnglish)
    }

    #[allow(non_snake_case)]
    /// Returns desktop widgets exposed by enabled ToolPkg containers.
    pub fn getToolPkgDesktopWidgets(&self, useEnglish: bool) -> Vec<ToolPkgDesktopWidget> {
        ToolPkgPackageService::new(self).getToolPkgDesktopWidgets(useEnglish)
    }

    #[allow(non_snake_case)]
    /// Returns slash commands contributed by enabled ToolPkg packages.
    pub fn getToolPkgCoreCommands(
        &self,
        useEnglish: bool,
    ) -> Result<Vec<ToolPkgCoreCommandInfo>, String> {
        self.packageRegistryReadiness.require_ready()?;
        let mut owners = BTreeMap::new();
        let mut commands = Vec::new();
        for runtime in self.getEnabledToolPkgContainerRuntimes() {
            for command in runtime.coreCommands {
                let key = command.name.to_lowercase();
                if let Some(existingOwner) = owners.insert(key, runtime.packageName.clone()) {
                    return Err(format!(
                        "duplicate enabled plugin command /{}: {} and {}",
                        command.name, existingOwner, runtime.packageName
                    ));
                }
                commands.push(ToolPkgCoreCommandInfo {
                    containerPackageName: runtime.packageName.clone(),
                    commandId: command.id,
                    name: command.name,
                    title: command.title.resolve(useEnglish),
                    description: command.description.resolve(useEnglish),
                    usage: command.usage,
                    args: command
                        .args
                        .into_iter()
                        .map(|arg| ToolPkgCommandArgInfo {
                            name: arg.name,
                            required: arg.required,
                            options: arg.options,
                        })
                        .collect(),
                });
            }
        }
        commands.sort_by(|left, right| left.name.to_lowercase().cmp(&right.name.to_lowercase()));
        Ok(commands)
    }

    /// Builds a generic directory of all registered command declarations after canonical loading completes.
    #[allow(non_snake_case)]
    pub fn getToolPkgCoreCommandCatalog(
        &self,
        useEnglish: bool,
    ) -> Result<ToolPkgCoreCommandCatalog, String> {
        self.packageRegistryReadiness.require_ready()?;
        let enabled = self
            .getEnabledToolPkgContainerRuntimes()
            .into_iter()
            .map(|runtime| runtime.packageName)
            .collect::<BTreeSet<_>>();
        Ok(ToolPkgCoreCommandCatalog::new(
            self.toolPkgManager().getToolPkgContainerRuntimes(),
            enabled,
            useEnglish,
        ))
    }

    /// Resolves one plugin command from its directory and invokes only that selected declaration.
    #[allow(non_snake_case)]
    pub fn executeToolPkgCoreCommand(
        &self,
        commandName: &str,
        args: &[String],
        jsonMode: bool,
    ) -> impl Future<Output = Result<ToolPkgCoreCommandExecutionResult, String>> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        let readiness = self.packageRegistryReadiness.clone();
        let commandName = commandName.to_string();
        let args = args.to_vec();
        async move {
            readiness.wait_until_ready().await?;
            let pending = {
                let manager = manager.load_full();
                let resolved = manager
                    .getToolPkgCoreCommandCatalog(false)?
                    .resolve(&commandName, &[])?
                    .ok_or_else(|| format!("plugin command not found: /{commandName}"))?;
                manager.prepareResolvedToolPkgCoreCommand(&resolved, &args, jsonMode, None)
            };
            pending.await
        }
    }

    /// Executes an immutable resolved command token without performing another name lookup.
    #[allow(non_snake_case)]
    pub fn executeResolvedToolPkgCoreCommand(
        &self,
        resolved: &ResolvedToolPkgCoreCommand,
        args: &[String],
        jsonMode: bool,
        chatId: Option<&str>,
    ) -> impl Future<Output = Result<ToolPkgCoreCommandExecutionResult, String>> + 'static {
        let snapshot = self.clone();
        let resolved = resolved.clone();
        let args = args.to_vec();
        let chatId = chatId.map(str::to_owned);
        async move {
            snapshot.packageRegistryReadiness.wait_until_ready().await?;
            snapshot.prepareResolvedToolPkgCoreCommand(&resolved, &args, jsonMode, chatId.as_deref())
                .await
        }
    }

    /// Captures one resolved command after registry readiness has been established.
    #[allow(non_snake_case)]
    fn prepareResolvedToolPkgCoreCommand(
        &self,
        resolved: &ResolvedToolPkgCoreCommand,
        args: &[String],
        jsonMode: bool,
        chatId: Option<&str>,
    ) -> impl Future<Output = Result<ToolPkgCoreCommandExecutionResult, String>> + 'static {
        let manager = self.toolPkgManager().clone();
        let enabled = self.enabledPackageNamesFromScopes().into_iter().collect::<Vec<_>>();
        let info = resolved.info().clone();
        let command = resolved.declaration();
        let mut event_payload = serde_json::json!({"commandId": command.id, "commandName": command.name,
            "args": args, "json": jsonMode});
        if let Some(chat_id) = chatId {
            event_payload["chatId"] = serde_json::json!(chat_id);
        }
        let invocation = ToolPkgHookInvocation {
            containerPackageName: info.containerPackageName.clone(),
            functionName: command.function.clone(),
            event:
                operit_plugin_sdk::toolpkg::ToolPkgCommonPluginConstants::TOOLPKG_EVENT_CORE_COMMAND
                    .to_string(),
            eventName: Some("core_command".into()),
            pluginId: Some(command.id.clone()),
            inlineFunctionSource: command.functionSource.clone(),
            eventPayload: event_payload,
            executionContextKey: None,
            runtimeKind: None,
            envOverrides: BTreeMap::new(),
            timestampMs: currentTimeMillis(),
            timeoutMillis: None,
            dispatchIntermediateOnMain: true,
            onIntermediateResult: None,
        };
        async move {
            if !manager
                .getEnabledToolPkgContainerRuntimes(&enabled)
                .iter()
                .any(|runtime| runtime.packageName == info.containerPackageName)
            {
                return Err(format!(
                    "plugin command is disabled: /{} ({})",
                    info.name, info.containerPackageName
                ));
            }
            let raw = manager
                .dispatchToolPkgHook(&enabled, invocation)
                .await
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("plugin command /{} returned no result", info.name))?;
            serde_json::from_str::<ToolPkgCoreCommandExecutionResult>(&raw).map_err(|error| {
                format!(
                    "plugin command /{} returned an invalid result: {error}",
                    info.name
                )
            })
        }
    }

    /// Renders a registered desktop widget and settles its initial load action for any host.
    #[allow(non_snake_case)]
    pub fn renderToolPkgDesktopWidget(
        &self,
        containerPackageName: &str,
        widgetId: &str,
        instanceId: &str,
        useEnglish: bool,
    ) -> impl Future<Output = Result<ToolPkgDesktopWidgetSnapshot, String>> + 'static {
        super::ToolPkgDesktopWidgetService::render(
            self,
            containerPackageName,
            widgetId,
            instanceId,
            useEnglish,
        )
    }

    #[allow(non_snake_case)]
    /// Returns navigation entries exposed by enabled ToolPkg containers.
    pub fn getToolPkgNavigationEntries(&self, useEnglish: bool) -> Vec<ToolPkgNavigationEntry> {
        ToolPkgPackageService::new(self).getToolPkgNavigationEntries(useEnglish)
    }

    #[allow(non_snake_case)]
    /// Returns workspace templates exposed by enabled ToolPkg containers.
    pub fn getToolPkgWorkspaceTemplates(&self, useEnglish: bool) -> Vec<ToolPkgWorkspaceTemplate> {
        ToolPkgPackageService::new(self).getToolPkgWorkspaceTemplates(useEnglish)
    }

    #[allow(non_snake_case)]
    /// Imports a ToolPkg workspace template into a destination directory.
    pub fn importToolPkgWorkspaceTemplate(
        &self,
        containerPackageName: &str,
        templateId: &str,
        destinationDir: &str,
    ) -> Result<ToolPkgWorkspaceTemplateImportResult, String> {
        ToolPkgPackageService::new(self).importToolPkgWorkspaceTemplate(
            containerPackageName,
            templateId,
            Path::new(destinationDir),
        )
    }

    #[allow(non_snake_case)]
    /// Updates the enabled state for a ToolPkg subpackage.
    pub fn setToolPkgSubpackageEnabled(&self, subpackagePackageName: &str, enabled: bool) -> impl Future<Output = bool> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        let subpackagePackageName = subpackagePackageName.to_owned();
        async move {
            Self::editAsync(&manager, |owner| {
                Box::pin(async move { owner.setToolPkgSubpackageEnabledInternal(&subpackagePackageName, enabled).await })
            })
            .await
        }
    }

    /// Persists child enablement and refreshes the runtime tools.
    async fn setToolPkgSubpackageEnabledInternal(&mut self, subpackagePackageName: &str, enabled: bool) -> bool {
        let normalizedPackageName = self.normalizePackageName(subpackagePackageName);
        let success = ToolPkgPackageService::new(self)
            .setToolPkgSubpackageEnabled(&normalizedPackageName, enabled).await;
        if success && !enabled {
            self.unregisterPackageTools(&normalizedPackageName);
        }
        if success {
            self.notifyToolPkgRuntimeChangeListeners();
        }
        success
    }

    #[allow(non_snake_case)]
    /// Resolves the best package name for a ToolPkg subpackage id.
    pub fn findPreferredPackageNameForSubpackageId(
        &self,
        subpackageId: &str,
        preferEnabled: bool,
    ) -> Option<String> {
        ToolPkgPackageService::new(self)
            .findPreferredPackageNameForSubpackageId(subpackageId, preferEnabled)
    }

    #[allow(non_snake_case)]
    /// Runs a navigation hook asynchronously so proxy dispatch releases the package manager lock.
    pub fn runToolPkgNavigationEntryAction(
        &self,
        containerPackageName: &str,
        entryId: &str,
        functionName: &str,
        inlineFunctionSource: Option<&str>,
        eventPayload: serde_json::Value,
    ) -> impl Future<Output = Result<Option<String>, String>> + 'static {
        let actionContext =
            format!("package={containerPackageName}, entryId={entryId}, function={functionName}");
        let manager = self.toolPkgManager().clone();
        let enabled = self.enabledPackageNamesFromScopes().into_iter().collect::<Vec<_>>();
        let invocation = ToolPkgHookInvocation {
                    containerPackageName: self.normalizePackageName(containerPackageName),
                    functionName: functionName.to_string(),
                    event: operit_plugin_sdk::toolpkg::ToolPkgCommonPluginConstants::TOOLPKG_EVENT_NAVIGATION_ENTRY_ACTION.to_string(),
                    eventName: Some("navigation_entry_action".to_string()),
                    pluginId: Some(entryId.to_string()),
                    inlineFunctionSource: inlineFunctionSource.map(str::to_string),
                    eventPayload,
                    executionContextKey: None,
                    runtimeKind: None,
                    envOverrides: BTreeMap::new(),
                    timestampMs: currentTimeMillis(),
                    timeoutMillis: None,
                    dispatchIntermediateOnMain: true,
                    onIntermediateResult: None,
                };
        async move {
            AppLogger::v_with_level(
                PACKAGE_MANAGER_LOG_TAG,
                &format!("Navigation action started: {actionContext}"),
                operit_util::AppLogger::VERBOSE_LEVEL_2,
            );
            let result = manager
                .dispatchToolPkgHookAsync(&enabled, invocation)
                .await
                .map_err(|error| error.to_string());
            match &result {
                Ok(_) => AppLogger::v_with_level(
                    PACKAGE_MANAGER_LOG_TAG,
                    &format!("Navigation action completed: {actionContext}"),
                    operit_util::AppLogger::VERBOSE_LEVEL_2,
                ),
                Err(error) => AppLogger::e(
                    PACKAGE_MANAGER_LOG_TAG,
                    &format!("Navigation action failed: {actionContext}, error={error}"),
                ),
            };
            result
        }
    }

    #[allow(non_snake_case)]
    /// Lists bundled packages available for installation or an explicit source update.
    pub fn getBundledExternalPackageCandidates(&mut self) -> Vec<BundledExternalPackageCandidate> {
        let mut candidates = Vec::new();
        let support = self.toolHandler.runtimeSupport();
        for asset in support.bundledExternalPluginAssets().iter().chain(support.builtinPluginAssets()) {
            if !isPackageCandidateAssetName(asset.name) {
                continue;
            }
            // Catalog display must never create an engine or execute an uninstalled plugin.
            let candidate = if asset.name.to_ascii_lowercase().ends_with(".toolpkg") {
                match asset.readBytes().and_then(|bytes| bundledToolPkgCatalogCandidate(asset.name, &bytes)) {
                    Ok(candidate) => candidate,
                    Err(error) => {
                        self.recordAndReturnPackageError(asset.name, "toolpkg_manifest", &error, "toolpkg");
                        continue;
                    }
                }
            } else {
                let result = self.parseBundledExternalPackageAsset(asset);
                appendUniqueToolPkgLoadIssues(Arc::make_mut(&mut self.manualToolPkgLoadIssues), &result.issues);
                let Some(candidate) = Self::bundledExternalPackageCandidateFromScanResult(result) else {
                    continue;
                };
                candidate
            };
            match self.bundledCandidateNeedsInstallation(&candidate) {
                Ok(true) => candidates.push(candidate),
                Ok(false) => {}
                Err(error) => {
                    self.recordAndReturnPackageError(
                        &candidate.sourcePath,
                        "bundled_update_check_failed",
                        &error,
                        &candidate.packageKind,
                    );
                }
            }
        }
        candidates.sort_by(|left, right| {
            left.displayName
                .resolve(false)
                .cmp(&right.displayName.resolve(false))
                .then_with(|| left.packageName.cmp(&right.packageName))
        });
        candidates
    }

    /// Offers only a strictly newer bundled release, including after another device updates it.
    fn bundledCandidateNeedsInstallation(
        &self,
        candidate: &BundledExternalPackageCandidate,
    ) -> Result<bool, String> {
        let records = self.scopeState.0.load();
        let Some(record) = records.get(&candidate.packageName) else {
            return Ok(true);
        };
        if record.settings["builtin"] == true || record.settings["customized"] == true
            || record.sourceName != candidate.sourceFileName {
            return Ok(false);
        }
        Ok(self.getToolPkgContainerRuntime(&candidate.packageName).is_some_and(|installed| {
            operit_util::GithubReleaseUtil::GithubReleaseUtil::compareVersions(
                &candidate.version, &installed.version,
            ).is_ok_and(|order| order > 0)
        }))
    }

    #[allow(non_snake_case)]
    /// Lists bundled external ToolPkg containers that are not currently loaded.
    pub fn getBundledExternalToolPkgContainerRuntimes(&mut self) -> Vec<ToolPkgContainerRuntime> {
        let loadedContainerNames = self
            .toolPkgManager()
            .getToolPkgContainerRuntimes()
            .into_iter()
            .map(|runtime| runtime.packageName)
            .collect::<BTreeSet<_>>();
        let mut runtimes = self
            .scanBundledExternalToolPkgCandidates()
            .into_iter()
            .filter_map(|result| result.toolPkgLoadResult)
            .map(|loadResult| loadResult.containerRuntime)
            .filter(|runtime| !loadedContainerNames.contains(&runtime.packageName))
            .collect::<Vec<_>>();
        runtimes.sort_by(|left, right| left.packageName.cmp(&right.packageName));
        runtimes
    }

    #[allow(non_snake_case)]
    /// Imports a bundled external standalone package into local package storage.
    pub fn importBundledExternalPackage(&self, packageName: &str) -> impl Future<Output = String> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        let packageName = packageName.to_owned();
        async move {
            Self::editAsync(&manager, |owner| {
                Box::pin(async move { owner.importBundledExternalPackageInternal(&packageName).await })
            })
            .await
        }
    }

    /// Finds and installs the bundled standalone package.
    async fn importBundledExternalPackageInternal(&mut self, packageName: &str) -> String {
        let normalizedPackageName = self.normalizePackageName(packageName);
        for result in self.scanBundledExternalPackageCandidates() {
            if Self::packageNameFromScanResult(&result).as_deref()
                == Some(normalizedPackageName.as_str())
            {
                return self.importBundledExternalPackageCandidate(result, &normalizedPackageName).await;
            }
        }
        self.recordAndReturnPackageError(
            &normalizedPackageName,
            "bundled_import_failed",
            &format!(
                "Bundled external package not found: {}",
                normalizedPackageName
            ),
            "bundled_package",
        )
    }

    #[allow(non_snake_case)]
    /// Imports a bundled external ToolPkg container into local package storage.
    pub fn importBundledExternalToolPkgContainer(&self, containerPackageName: &str) -> impl Future<Output = String> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        let containerPackageName = containerPackageName.to_owned();
        async move {
            Self::editAsync(&manager, |owner| {
                Box::pin(async move { owner.importBundledExternalToolPkgContainerInternal(&containerPackageName).await })
            })
            .await
        }
    }

    /// Finds and installs the bundled ToolPkg container.
    async fn importBundledExternalToolPkgContainerInternal(&mut self, containerPackageName: &str) -> String {
        let normalizedContainerPackageName = self.normalizePackageName(containerPackageName);
        for result in self.scanBundledExternalToolPkgCandidates() {
            let Some(loadResult) = &result.toolPkgLoadResult else {
                continue;
            };
            if loadResult.containerPackage.name == normalizedContainerPackageName {
                return self.importBundledExternalPackageCandidate(
                    result,
                    &normalizedContainerPackageName,
                ).await;
            }
        }
        self.recordAndReturnPackageError(
            &normalizedContainerPackageName,
            "bundled_import_failed",
            &format!(
                "Bundled external ToolPkg container not found: {}",
                normalizedContainerPackageName
            ),
            "bundled_toolpkg",
        )
    }

    /// Updates an existing installation in its scope or installs into the manifest scope.
    #[allow(non_snake_case)]
    async fn importBundledExternalPackageCandidate(
        &mut self,
        result: PackageScanCandidateResult,
        packageName: &str,
    ) -> String {
        let sourcePath = result.sourcePath;
        let packageKind = if result.toolPkgLoadResult.is_some() {
            "bundled_toolpkg"
        } else {
            "bundled_package"
        };
        let Some(sourceAsset) = bundledExternalPluginAssetByName(
            self.toolHandler.runtimeSupport().as_ref(),
            &sourcePath,
        ) else {
            return self.recordAndReturnPackageError(
                &sourcePath,
                "bundled_import_failed",
                &format!("Bundled external package asset not found: {sourcePath}"),
                packageKind,
            );
        };
        let sourceFileName = packageSourceFileName(&sourcePath);
        let scope = match self.bundledInstallationScope(
            packageName,
            &sourceFileName,
            &result.toolPkgLoadResult,
        ) {
            Ok(scope) => scope,
            Err(error) => {
                return self.recordAndReturnPackageError(
                    &sourcePath,
                    "bundled_import_failed",
                    &error,
                    packageKind,
                )
            }
        };
        let packagesDir = self.storePaths.runtime_storage_path(
            &ExtensionStore::root("package", scope.as_str()).expect("Validated package scope"),
        );
        if let Err(error) = self
            .filesystem
            .makeDirectory(&vfsPathString(&packagesDir), true)
        {
            return self.recordAndReturnPackageError(
                &sourcePath,
                "bundled_import_failed",
                &format!("Error importing package: {error}"),
                packageKind,
            );
        }
        let destinationFile = packagesDir.join(&sourceFileName);
        if let Err(error) = sourceAsset.readBytes().and_then(|bytes| self
            .filesystem
            .writeFileBytes(&vfsPathString(&destinationFile), &bytes))
        {
            return self.recordAndReturnPackageError(
                &sourcePath,
                "bundled_import_failed",
                &format!("Error importing package: {error}"),
                packageKind,
            );
        }
        // Publish the concrete source owner before scanning scope-owned package files.
        let registration: Result<(), String> = async {
            let mut members = vec![packageName.to_string()];
            let requiredScope = if let Some(loaded) = &result.toolPkgLoadResult {
                members.extend(
                    loaded
                        .containerRuntime
                        .subpackages
                        .iter()
                        .map(|child| child.packageName.clone()),
                );
                Self::requiredInstallationScope(&loaded.containerRuntime)?
            } else {
                None
            };
            self.registerScope(
                packageName,
                &sourceFileName,
                false,
                members.clone(),
                scope,
                requiredScope,
            ).await?;
            self.extensionStore().installBundledPackageSource(
                packageName,
                &sourceFileName,
                members,
                scope.as_str(),
            ).await
        }.await;
        if let Err(error) = registration {
            return self.recordAndReturnPackageError(
                &sourcePath,
                "bundled_import_failed",
                &error,
                packageKind,
            );
        }
        Arc::make_mut(&mut self.externalPackageScanCache)
            .remove(&destinationFile.to_string_lossy().replace('\\', "/"));
        self.loadAvailablePackages();
        format!(
            "Successfully imported package: {}\nStored at: {}",
            packageName,
            destinationFile.to_string_lossy()
        )
    }

    #[allow(non_snake_case)]
    /// Returns the runtime metadata for a ToolPkg container.
    pub fn getToolPkgContainerRuntime(
        &self,
        containerPackageName: &str,
    ) -> Option<ToolPkgContainerRuntime> {
        let normalizedContainerPackageName = self.normalizePackageName(containerPackageName);
        self.toolPkgManager()
            .getToolPkgContainerRuntime(&normalizedContainerPackageName)
    }

    #[allow(non_snake_case)]
    /// Resolves ToolPkg subpackage runtime metadata by package name.
    pub fn resolveToolPkgSubpackageRuntimeInternal(
        &self,
        packageName: &str,
    ) -> Option<ToolPkgSubpackageRuntime> {
        let normalizedPackageName = self.normalizePackageName(packageName);
        self.toolPkgManager()
            .resolveToolPkgSubpackageRuntimeInternal(&normalizedPackageName)
    }

    #[allow(non_snake_case)]
    /// Returns effective tools using the owning extension type's enabled state.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn getEffectivePackageTools(&self, packageName: &str) -> impl Future<Output = Option<ToolPackage>> + 'static {
        let snapshot = self.clone();
        let packageName = packageName.to_owned();
        async move { snapshot.getEffectivePackageToolsInternal(&packageName).await }
    }

    /// Resolves effective tools from this snapshot after checking package enablement.
    async fn getEffectivePackageToolsInternal(&self, packageName: &str) -> Option<ToolPackage> {
        let enabled = if let Ok(record) = self.extensionStore().record("mcp", packageName).await {
            !MCPLocalServer::serverConfigFromRecord(&record).ok()?.disabled
        } else {
            self.isPackageEnabledInternal(packageName).await
        };
        if !enabled { return None; }
        self.pluginPackageManager.effectivePackage(packageName)
    }

    /// Borrows conditional tool definitions after the caller has checked activation.
    pub(crate) fn effectiveTools(&self, packageName: &str)
        -> Option<(&ToolPackage, Vec<&operit_plugin_sdk::package::PackageTool>)> {
        self.pluginPackageManager.effectiveTools(packageName)
    }

    #[allow(non_snake_case)]
    /// Resolves one executable without materializing the complete effective package.
    pub(crate) async fn selectPackageTool(&self, packageName: &str, functionName: &str)
        -> Result<operit_plugin_sdk::package::PackageTool, String> {
        if !self.isPackageEnabledInternal(packageName).await { return Err(format!("Package is disabled: {packageName}")); }
        self.pluginPackageManager.effectiveTool(packageName, functionName)
    }

    /// Reads the package contract without cloning its tool scripts.
    pub(crate) fn packageApiVersion(&self, packageName: &str) -> Option<&str> {
        self.availablePackages().get(&self.normalizePackageName(packageName))
            .map(|package| package.api_version.as_str())
    }

    /// Returns raw package tool metadata by package name.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn getPackageTools(&self, packageName: &str) -> Option<ToolPackage> {
        self.pluginPackageManager.package(packageName)
    }

    #[allow(non_snake_case)]
    /// Returns the first tool script associated with a package.
    pub fn getPackageScript(&self, packageName: &str) -> Option<String> {
        self.pluginPackageManager
            .package(packageName)
            .as_ref()
            .and_then(|toolPackage| toolPackage.tools.first())
            .map(|tool| tool.script.clone())
    }

    #[allow(non_snake_case)]
    /// Returns the active state id selected for a package.
    pub fn getActivePackageStateId(&self, packageName: &str) -> Option<String> {
        self.pluginPackageManager.activePackageStateId(packageName)
    }

    #[allow(non_snake_case)]
    /// Returns all package definitions currently available to the manager.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn getAvailablePackages(&self) -> BTreeMap<String, ToolPackage> {
        self.pluginPackageManager.availablePackages()
    }

    /// Returns every package load or import issue currently shown by the manager.
    #[operit_route_macros::operit_plugin_sdk_expose]
    pub fn getToolPkgLoadIssues(&self) -> Vec<ToolPkgLoadIssue> {
        let mut issues = self.toolPkgLoadIssues.as_ref().clone();
        for entry in self.bundledExternalPackageScanCache.values() {
            appendUniqueToolPkgLoadIssues(&mut issues, &entry.result.issues);
        }
        appendUniqueToolPkgLoadIssues(&mut issues, &self.manualToolPkgLoadIssues);
        issues
    }

    /// Records one failed package operation for the next package-manager snapshot.
    #[allow(non_snake_case)]
    fn recordManualToolPkgLoadIssue(
        &mut self,
        sourcePath: &str,
        packageName: Option<&str>,
        code: &str,
        message: &str,
        packageKind: &str,
    ) {
        let displayName = match packageName {
            Some(name) => name.to_string(),
            None => sourcePath.to_string(),
        };
        let issue = newToolPkgLoadIssue(
            sourcePath.to_string(),
            packageName.map(str::to_string),
            displayName,
            code,
            message.to_string(),
            packageKind,
        );
        appendUniqueToolPkgLoadIssues(Arc::make_mut(&mut self.manualToolPkgLoadIssues), &[issue]);
    }

    /// Removes manual import issues resolved by a successful package operation.
    #[allow(non_snake_case)]
    fn clearManualToolPkgLoadIssues(&mut self, sourcePath: &str, packageName: Option<&str>) {
        Arc::make_mut(&mut self.manualToolPkgLoadIssues).retain(|issue| {
            issue.sourcePath != sourcePath
                && packageName.is_none_or(|name| issue.packageName.as_deref() != Some(name))
        });
    }

    /// Records an operation error and returns its original text to string callers.
    #[allow(non_snake_case)]
    fn recordAndReturnPackageError(
        &mut self,
        sourcePath: &str,
        code: &str,
        message: &str,
        packageKind: &str,
    ) -> String {
        self.recordManualToolPkgLoadIssue(sourcePath, None, code, message, packageKind);
        message.to_string()
    }

    #[allow(non_snake_case)]
    /// Returns MCP server packages registered with the package manager.
    pub fn getAvailableServerPackages(&self) -> BTreeMap<String, MCPServerConfig> {
        self.mcpManager.getRegisteredServers()
    }

    #[allow(non_snake_case)]
    /// Removes an MCP server package from package manager state.
    pub fn unregisterMCPServerPackage(&mut self, serverName: &str) -> bool {
        let normalizedServerName = self.normalizePackageName(serverName);
        let removed = self
            .availablePackagesMut()
            .remove(&normalizedServerName)
            .is_some();
        self.pluginPackageManager
            .deactivatePackage(&normalizedServerName);
        self.pluginPackageManager
            .clearActivePackageState(&normalizedServerName);
        Arc::make_mut(&mut self.cachedMcpTools).remove(&normalizedServerName);
        removed
    }

    #[allow(non_snake_case)]
    /// Returns cached MCP tool descriptions for a registered server.
    pub fn getCachedMcpTools(&self, serverName: &str) -> impl Future<Output = Vec<CachedMcpToolInfo>> + 'static {
        let context = self.context.clone();
        let serverName = serverName.to_owned();
        async move {
            MCPLocalServer::getInstance(&context).await
                .getCachedTools(&serverName)
                .unwrap_or_default()
        }
    }

    #[allow(non_snake_case)]
    /// Registers or replaces an available package definition.
    pub fn setAvailablePackage(&mut self, packageName: String, toolPackage: ToolPackage) {
        let normalizedPackageName = self.normalizePackageName(&packageName);
        self.availablePackagesMut()
            .insert(normalizedPackageName, toolPackage);
    }

    #[allow(non_snake_case)]
    /// Registers a loaded ToolPkg container and its subpackages.
    pub fn registerToolPkg(&self, loadResult: ToolPkgLoadResult) -> impl Future<Output = bool> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        async move {
            Self::editAsync(&manager, |owner| Box::pin(owner.registerToolPkgInternal(loadResult))).await
        }
    }

    /// Registers the package scope before publishing the loaded ToolPkg.
    async fn registerToolPkgInternal(&mut self, loadResult: ToolPkgLoadResult) -> bool {
        let mut members = vec![loadResult.containerPackage.name.clone()];
        members.extend(
            loadResult
                .subpackagePackages
                .iter()
                .map(|child| child.name.clone()),
        );
        let source = Path::new(&loadResult.containerRuntime.sourcePath)
            .file_name()
            .expect("Validated package source must have a filename")
            .to_string_lossy();
        let registration: Result<(), String> = async {
            self.registerScope(
                &loadResult.containerPackage.name,
                &source,
                false,
                members,
                self.installedPackageConfigScope(Path::new(
                    &loadResult.containerRuntime.sourcePath,
                ))?,
                Self::requiredInstallationScope(&loadResult.containerRuntime)?,
            ).await
        }.await;
        if let Err(error) = registration {
            self.recordManualToolPkgLoadIssue(
                &loadResult.containerRuntime.sourcePath,
                Some(&loadResult.containerPackage.name),
                "scope_failed",
                &error,
                "toolpkg",
            );
            return false;
        }
        let packageName = loadResult.containerRuntime.packageName.clone();
        let registered = self.pluginPackageManager.registerToolPkg(loadResult);
        if !registered {
            return false;
        }
        self.toolPkgTextResourceCache.invalidate(&packageName);
        self.notifyToolPkgRuntimeChangeListeners();
        true
    }

    #[allow(non_snake_case)]
    /// Subscribes to ToolPkg runtime changes and immediately publishes current state.
    pub fn addToolPkgRuntimeChangeListener(&self, listener: ToolPkgRuntimeChangeListener) {
        self.toolPkgManager()
            .addToolPkgRuntimeChangeListener(listener, self.getEnabledToolPkgContainerRuntimes());
    }

    #[allow(non_snake_case)]
    /// Schedules ToolPkg runtime listener delivery after the package manager call returns.
    pub(crate) fn notifyToolPkgRuntimeChangeListeners(&self) {
        let toolPkgManager = self.toolPkgManager().clone();
        let activeContainers = self.getEnabledToolPkgContainerRuntimes();
        self.toolPkgTextResourceCache.retain_packages(
            &activeContainers
                .iter()
                .map(|runtime| runtime.packageName.clone())
                .collect(),
        );
        let scheduler = self
            .context
            .hostRuntimeTaskSchedulerHost
            .clone()
            .expect("HostRuntimeTaskSchedulerHost is required for ToolPkg runtime changes");
        scheduler
            .scheduleHostRuntimeTask(
                "operit-toolpkg-runtime-change",
                Box::new(move || {
                    toolPkgManager.notifyToolPkgRuntimeChangeListeners(activeContainers);
                }),
            )
            .expect("ToolPkg runtime change task must be scheduled");
    }

    #[allow(non_snake_case)]
    fn unregisterPackageTools(&mut self, packageName: &str) {
        self.pluginPackageManager.deactivatePackage(packageName);
    }

    #[allow(non_snake_case)]
    /// Returns the external package storage path as display text.
    pub fn getExternalPackagesPath(&self) -> String {
        self.storePaths.packages_dir().to_string_lossy().replace('\\', "/")
    }

    #[allow(non_snake_case)]
    /// Scans package sources while preserving execution engines leased by active owners.
    pub fn loadAvailablePackages(&self) {
        self.packageRegistryReadiness.begin_scan();
        let manager = self.toolHandler.getOrCreatePackageManager();
        self.context.hostRuntimeTaskSchedulerHost.as_ref()
            .expect("Package scanning requires a runtime scheduler")
            .scheduleHostRuntimeAsyncTask("operit-package-scan", Box::new(move || Box::pin(async move {
                if let Err(error) = Self::reloadRegistry(manager).await {
                    AppLogger::e("PackageRegistry", &error);
                }
            }))).expect("Package registration must be scheduled outside the manager lock");
    }

    /// Captures only scan capabilities and immutable parse caches from the canonical registry.
    fn registryScanner(&self) -> PackageRegistryScanner {
        PackageRegistryScanner {
            runtimeSupport: self.toolHandler.runtimeSupport(),
            registrationExecutor: self.toolHandler.runtimeDependencies().js_execution_provider().create_package_executor(
                Arc::new(crate::tools::ToolJsRuntime::PackageManagerJsRuntime::new(
                    self.toolHandler.getOrCreatePackageManager(), self.toolHandler.clone(),
                )), Arc::new(self.toolHandler.clone()),
            ),
            dataStore: self.dataStore.clone(),
            filesystem: self.filesystem.clone(), storePaths: self.storePaths.clone(),
            externalPackageScanCache: self.externalPackageScanCache.clone(),
            builtInPackageScanCache: self.builtInPackageScanCache.clone(),
            runtimes: self.toolPkgManager().clone(),
            extensionStore: self.extensionStore(),
        }
    }

    /// Publishes prepared declarations into the existing registry and retains its execution owner.
    async fn publishPackageRegistry(&mut self, prepared: PreparedPackageRegistry) -> Vec<Arc<dyn JsExecutionEngine>> {
        let PreparedPackageRegistry { snapshot, scopes, externalCache, builtinCache, runtimes } = prepared;
        self.externalPackageScanCache = externalCache;
        self.builtInPackageScanCache = builtinCache;
        self.pluginPackageManager.replaceAvailablePackages(snapshot.availablePackages);
        self.toolPkgLoadIssues = Arc::new(snapshot.toolPkgLoadIssues);
        self.reloadA2APackagesInternal().await;
        self.scopeState.0.store(Arc::new(scopes));
        self.toolPkgTextResourceCache.clear();
        self.pluginPackageManager.publishToolPkgRuntimes(runtimes)
    }

    /// Scans in the caller's background task while reads retain access to the published registry.
    pub async fn reloadRegistry(manager: Arc<arc_swap::ArcSwap<Self>>) -> Result<(), String> {
        let serial = manager.load().registryScanSerial.clone();
        let _loading = serial.lock().await;
        let current = manager.load_full();
        let readiness = current.packageRegistryReadiness();
        let initial = readiness.state() != PackageRegistryLoadState::Ready;
        readiness.begin_scan();
        let prepared = current.registryScanner().scan().await.map_err(|error| {
            readiness.fail(error.clone());
            error
        })?;
        let retired = Self::editAsync(&manager, |owner| Box::pin(owner.publishPackageRegistry(prepared))).await;
        manager.load_full().notifyToolPkgRuntimeChangeListeners();
        readiness.complete_scan();
        drop(_loading);
        if initial { current.resourceReader().scheduleRevisionCleanup(); }
        for engine in retired { engine.destroy(); }
        operit_store::ExtensionStore::notifyCatalogChanged();
        Ok(())
    }

    /// Projects A2A installations into the same package catalog used by activation and tool search.
    pub fn reloadA2APackages(&self) -> impl Future<Output = ()> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        async move {
            Self::editAsync(&manager, |owner| Box::pin(owner.reloadA2APackagesInternal())).await
        }
    }

    /// Replaces A2A packages and their diagnostics in the edited catalog.
    async fn reloadA2APackagesInternal(&mut self) {
        Arc::make_mut(&mut self.manualToolPkgLoadIssues).retain(|issue| issue.packageKind != "a2a");
        let removed = self.availablePackages().values().filter(|package| is_a2a_package(package))
            .map(|package| package.name.clone()).collect::<Vec<_>>();
        for name in removed {
            self.availablePackagesMut().remove(&name);
            self.pluginPackageManager.disablePackage(&name);
            self.unregisterPackageTools(&name);
        }
        let loaded: Result<(), String> = async {
            let repository = crate::tools::a2a::A2ARepository::A2ARepository::new(self.context.as_ref().clone())?;
            for record in repository.records().await? {
                let config = match A2ARepository::config_from_record(&record) {
                    Ok(config) => config,
                    Err(error) => {
                        self.recordManualToolPkgLoadIssue(&record.id, Some(&record.id), "a2a_load_failed", &error, "a2a");
                        continue;
                    }
                };
                let package = crate::tools::a2a::A2ARepository::tool_package(&record.id, &config);
                if self.availablePackages().contains_key(&package.name) || self.isRegisteredMCPServer(&package.name).await {
                    self.recordManualToolPkgLoadIssue(&record.id, Some(&record.id), "a2a_load_failed", "A2A package name conflicts with another installed package", "a2a");
                    continue;
                }
                if config.disabled {
                    self.pluginPackageManager.disablePackage(&package.name);
                } else {
                    self.pluginPackageManager.enablePackage(&package.name);
                }
                self.availablePackagesMut().insert(package.name.clone(), package);
            }
            Ok(())
        }.await;
        if let Err(error) = loaded {
            self.recordManualToolPkgLoadIssue("a2a", None, "a2a_load_failed", &error, "a2a");
        }
    }

    #[allow(non_snake_case)]
    /// Returns whether the ToolPkg protection secret is configured.
    pub fn isToolPkgProtectionSecretConfigured(&self) -> bool {
        operit_plugin_sdk::toolpkg::ToolPkgProtection::isSecretConfigured()
    }

    #[allow(non_snake_case)]
    /// Protects a local JS or ToolPkg artifact before marketplace upload.
    pub fn protectArtifactFile(
        &self,
        sourcePath: String,
        isToolPkg: bool,
        packageId: String,
        version: String,
        author: Vec<String>,
        minifyArtifact: bool,
    ) -> Result<Vec<u8>, String> {
        let (vfs, path) = self.resolveInputFile(&sourcePath)?;
        let sourceBytes = vfs.readFileBytes(&path)?;
        let marketOrigin = ToolPkgMarketOrigin {
            market: "Operit".to_string(),
            toolpkgId: packageId,
            version,
            author,
        };
        operit_plugin_sdk::toolpkg::ToolPkgProtection::processArtifactNamedBytesWithMarketOrigin(
            &sourceBytes,
            &sourcePath,
            isToolPkg,
            &marketOrigin,
            minifyArtifact,
        )
    }

    #[allow(non_snake_case)]
    /// Returns package sources that can be exported or published.
    pub fn getPublishablePackageSources(&self) -> impl Future<Output = Vec<PublishablePackageSource>> + 'static {
        let snapshot = self.clone();
        async move { snapshot.getPublishablePackageSourcesInternal().await }
    }

    /// Lists sources from this snapshot without modifying package registrations.
    async fn getPublishablePackageSourcesInternal(&self) -> Vec<PublishablePackageSource> {
        let mut sources = Vec::new();

        for (packageName, toolPackage) in self.pluginPackageManager.availablePackages() {
            if toolPackage.is_built_in
                || is_a2a_package(&toolPackage)
                || self.toolPkgManager().hasSubpackage(&packageName)
                || self.toolPkgManager().isToolPkgContainer(&packageName)
            {
                continue;
            }
            let Some(sourceFile) = self.findPackageFile(&packageName).await else {
                continue;
            };
            if !self
                .filesystem
                .fileExists(&vfsPathString(&sourceFile))
                .map(|info| info.exists && !info.isDirectory)
                .unwrap_or(false)
            {
                continue;
            }
            let displayName = {
                let resolved = toolPackage.display_name.resolve(false);
                if resolved.trim().is_empty() {
                    packageName.clone()
                } else {
                    resolved
                }
            };
            sources.push(PublishablePackageSource {
                packageName,
                displayName,
                description: toolPackage.description.resolve(false),
                author: toolPackage.author,
                sourcePath: sourceFile.to_string_lossy().replace('\\', "/"),
                sourceFileName: sourceFile
                    .file_name()
                    .map(|value| value.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default(),
                fileExtension: sourceFile
                    .extension()
                    .map(|value| value.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default(),
                isToolPkg: false,
                inferredVersion: None,
                apiVersion: Some(toolPackage.api_version),
                supportedPlatforms: toolPackage.supported_platforms.unwrap_or_default(),
            });
        }

        for runtime in self.toolPkgManager().getToolPkgContainerRuntimes() {
            if runtime.sourceType != ToolPkgSourceType::EXTERNAL {
                continue;
            }
            let sourceFile = PathBuf::from(&runtime.sourcePath);
            if !self
                .filesystem
                .fileExists(&vfsPathString(&sourceFile))
                .map(|info| info.exists && !info.isDirectory)
                .unwrap_or(false)
            {
                continue;
            }
            let displayName = {
                let resolved = runtime.displayName.resolve(false);
                if resolved.trim().is_empty() {
                    runtime.packageName.clone()
                } else {
                    resolved
                }
            };
            sources.push(PublishablePackageSource {
                packageName: runtime.packageName,
                displayName,
                description: runtime.description.resolve(false),
                author: runtime.author,
                sourcePath: sourceFile.to_string_lossy().replace('\\', "/"),
                sourceFileName: sourceFile
                    .file_name()
                    .map(|value| value.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default(),
                fileExtension: sourceFile
                    .extension()
                    .map(|value| value.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default(),
                isToolPkg: true,
                inferredVersion: if runtime.version.trim().is_empty() {
                    None
                } else {
                    Some(runtime.version)
                },
                apiVersion: Some(runtime.apiVersion),
                supportedPlatforms: runtime.supportedPlatforms.unwrap_or_default(),
            });
        }

        sources.sort_by(|left, right| {
            left.isToolPkg.cmp(&right.isToolPkg).then_with(|| {
                left.displayName
                    .to_lowercase()
                    .cmp(&right.displayName.to_lowercase())
            })
        });
        sources
    }

    #[allow(non_snake_case)]
    /// Lists bundled sources for explicit installation, including uninstalled built-in packages.
    fn scanBundledExternalPackageCandidates(&mut self) -> Vec<PackageScanCandidateResult> {
        let previousCache = self.bundledExternalPackageScanCache.clone();
        let mut nextCache = BTreeMap::new();
        let mut results = Vec::new();
        let support = self.toolHandler.runtimeSupport();
        for asset in support.bundledExternalPluginAssets().iter().chain(support.builtinPluginAssets()) {
            if !isPackageCandidateAssetName(asset.name) {
                continue;
            }
            let cacheKey = asset.name.to_string();
            let signature = buildBundledPluginAssetSignature(asset);
            let result = previousCache
                .get(&cacheKey)
                .filter(|entry| entry.signature == signature)
                .map(|entry| entry.result.clone())
                .unwrap_or_else(|| self.parseBundledExternalPackageAsset(asset));
            nextCache.insert(
                cacheKey,
                ExternalPackageScanCacheEntry {
                    signature,
                    result: result.clone(),
                },
            );
            results.push(result);
        }
        self.bundledExternalPackageScanCache = Arc::new(nextCache);
        results
    }

    /// Scans optional bundled archives for explicit installation.
    #[allow(non_snake_case)]
    fn scanBundledExternalToolPkgCandidates(&mut self) -> Vec<PackageScanCandidateResult> {
        self.scanBundledExternalPackageCandidates()
            .into_iter()
            .filter(|result| result.toolPkgLoadResult.is_some())
            .collect()
    }

    #[allow(non_snake_case)]
    fn bundledExternalPackageCandidateFromScanResult(
        result: PackageScanCandidateResult,
    ) -> Option<BundledExternalPackageCandidate> {
        if let Some(package) = result.toolPackage {
            let toolCount = package.tools.len();
            return Some(BundledExternalPackageCandidate {
                packageName: package.name,
                displayName: package.display_name,
                description: package.description,
                author: package.author,
                packageKind: "script".to_string(),
                sourceFileName: packageSourceFileName(&result.sourcePath),
                sourcePath: result.sourcePath,
                isToolPkg: false,
                version: String::new(),
                category: package.category,
                toolCount,
                subpackageCount: 0,
                deprecated: false,
                replacement: None,
                supportedPlatforms: package.supported_platforms.unwrap_or_default(),
                apiVersion: package.api_version,
                requiredInstallationScope: None,
            });
        }
        if let Some(loadResult) = result.toolPkgLoadResult {
            let runtime = loadResult.containerRuntime;
            let toolCount = loadResult.containerPackage.tools.len();
            let subpackageCount = runtime.subpackages.len();
            let requiredInstallationScope = runtime
                .manifestExtensions
                .get("installation_scope")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string);
            return Some(BundledExternalPackageCandidate {
                packageName: runtime.packageName,
                displayName: runtime.displayName,
                description: runtime.description,
                author: runtime.author,
                packageKind: "toolpkg".to_string(),
                sourceFileName: packageSourceFileName(&result.sourcePath),
                sourcePath: result.sourcePath,
                isToolPkg: true,
                version: runtime.version,
                category: "ToolPkg".to_string(),
                toolCount,
                subpackageCount,
                deprecated: runtime.deprecated,
                replacement: runtime.replacement,
                supportedPlatforms: runtime.supportedPlatforms.unwrap_or_default(),
                apiVersion: runtime.apiVersion,
                requiredInstallationScope,
            });
        }
        None
    }

    /// Parses bundled metadata without activating an installation.
    #[allow(non_snake_case)]
    fn parseBundledExternalPackageAsset(&self, asset: &RuntimePluginAsset) -> PackageScanCandidateResult {
        let bytes = asset.readBytes();
        self.registryScanner().parseCatalogCandidate(
            asset.name, bytes.as_deref().map_err(Clone::clone), ToolPkgSourceType::EXTERNAL,
            Ok(ToolPkgConfigScope::Device), None,
        )
    }

    /// Returns validated in-memory ownership state for the currently loaded catalog.
    fn scopeRecords(&self) -> Vec<ExtensionRecord> {
        self.scopeState.0.load()
            .values()
            .filter(|record| self.availablePackages().contains_key(&record.id))
            .cloned()
            .collect()
    }

    /// Persists scope-owned settings before updating the validated runtime snapshot.
    async fn writeScopeSettings(&self, id: &str, settings: serde_json::Value) -> Result<(), String> {
        let store = self.extensionStore();
        store.setSettings("package", id, settings).await?;
        let record = store.record("package", id).await?;
        self.scopeState.insert(record);
        Ok(())
    }

    /// Reads the parser-validated installation restriction retained in manifest metadata.
    fn requiredInstallationScope(
        runtime: &ToolPkgContainerRuntime,
    ) -> Result<Option<ToolPkgConfigScope>, String> {
        runtime
            .manifestExtensions
            .get("installation_scope")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(|error| format!("Invalid installation scope: {error}"))
    }

    /// Registers a concrete imported source without changing its plugin API version.
    async fn registerScope(
        &self,
        id: &str,
        source: &str,
        builtin: bool,
        members: Vec<String>,
        scope: ToolPkgConfigScope,
        requiredScope: Option<ToolPkgConfigScope>,
    ) -> Result<(), String> {
        let record = self.registryScanner().registerScope(id, source, builtin, members, scope, requiredScope).await?;
        self.scopeState.insert(record);
        Ok(())
    }

    /// Moves the parent installation and all child-package state to the selected scope.
    pub fn setPackageScope(&self, packageName: &str, scope: &str) -> impl Future<Output = Result<(), String>> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        let packageName = packageName.to_owned();
        let scope = scope.to_owned();
        async move {
            Self::editAsync(&manager, |owner| {
                Box::pin(async move { owner.setPackageScopeInternal(&packageName, &scope).await })
            })
            .await
        }
    }

    /// Moves the installation and updates the edited registry.
    async fn setPackageScopeInternal(&mut self, packageName: &str, scope: &str) -> Result<(), String> {
        if self.availablePackages().get(packageName).is_some_and(|package| is_a2a_package(package)) {
            let id = packageName.strip_prefix(crate::tools::a2a::A2ARepository::PACKAGE_PREFIX).expect("A2A package prefix");
            self.extensionStore().moveScope("a2a", id, scope, self.context.runtimeSqliteHost.clone().expect("Extension mutation requires runtime SQLite")).await?;
            self.reloadA2APackagesInternal().await;
            return Ok(());
        }
        let name = match self
            .toolPkgManager()
            .resolveToolPkgSubpackageRuntimeInternal(packageName)
        {
            Some(child) => child.containerPackageName,
            None => self.normalizePackageName(packageName),
        };
        if let Some(runtime) = self.getToolPkgContainerRuntime(&name) {
            if let Some(required) = Self::requiredInstallationScope(&runtime)? {
                if required.as_str() != scope {
                    return Err(format!(
                        "Package {name} only supports {} installation scope",
                        required.as_str()
                    ));
                }
            }
        }
        self.extensionStore().moveScope("package", &name, scope, self.context.runtimeSqliteHost.clone().expect("Extension mutation requires runtime SQLite")).await?;
        self.loadAvailablePackages();
        Ok(())
    }

    /// Registers scanned declarations after applying the canonical ownership checks.
    #[allow(non_snake_case)]
    fn registerToolPkgInto(
        loadResult: ToolPkgLoadResult,
        availablePackagesTarget: &mut BTreeMap<String, ToolPackage>,
        toolPkgContainersTarget: &mut BTreeMap<String, ToolPkgContainerRuntime>,
        toolPkgSubpackageByPackageNameTarget: &mut BTreeMap<String, ToolPkgSubpackageRuntime>,
    ) -> bool {
        if !ToolPkgManager::canRegisterToolPkgInRegistry(
            &loadResult, availablePackagesTarget, toolPkgContainersTarget,
            toolPkgSubpackageByPackageNameTarget, None,
        ) {
            return false;
        }
        let containerName = loadResult.containerPackage.name.clone();
        availablePackagesTarget.insert(containerName.clone(), loadResult.containerPackage);
        toolPkgContainersTarget.insert(containerName, loadResult.containerRuntime.clone());
        for subpackage in loadResult.subpackagePackages {
            availablePackagesTarget.insert(subpackage.name.clone(), subpackage);
        }
        for runtime in loadResult.containerRuntime.subpackages {
            toolPkgSubpackageByPackageNameTarget.insert(runtime.packageName.clone(), runtime);
        }
        true
    }

    #[allow(non_snake_case)]
    fn removeToolPkgContainerFromTargets(
        containerPackageName: &str,
        availablePackagesTarget: &mut BTreeMap<String, ToolPackage>,
        toolPkgContainersTarget: &mut BTreeMap<String, ToolPkgContainerRuntime>,
        toolPkgSubpackageByPackageNameTarget: &mut BTreeMap<String, ToolPkgSubpackageRuntime>,
    ) {
        let Some(runtime) = toolPkgContainersTarget.remove(containerPackageName) else {
            return;
        };
        availablePackagesTarget.remove(containerPackageName);
        for subpackage in runtime.subpackages {
            availablePackagesTarget.remove(&subpackage.packageName);
            toolPkgSubpackageByPackageNameTarget.remove(&subpackage.packageName);
        }
    }

    #[allow(non_snake_case)]
    fn prepareExternalStandalonePackageOverride(
        packageName: &str,
        availablePackagesTarget: &mut BTreeMap<String, ToolPackage>,
        toolPkgContainersTarget: &mut BTreeMap<String, ToolPkgContainerRuntime>,
        toolPkgSubpackageByPackageNameTarget: &mut BTreeMap<String, ToolPkgSubpackageRuntime>,
    ) -> bool {
        let owner = match toolPkgSubpackageByPackageNameTarget.get(packageName) {
            Some(child) => child.containerPackageName.as_str(),
            None => packageName,
        };
        if let Some(container) = toolPkgContainersTarget.get(owner).cloned() {
            if container.sourceType != ToolPkgSourceType::ASSET { return false; }
            Self::removeToolPkgContainerFromTargets(
                &container.packageName, availablePackagesTarget,
                toolPkgContainersTarget, toolPkgSubpackageByPackageNameTarget,
            );
        } else {
            if owner != packageName || availablePackagesTarget.get(packageName)
                .is_some_and(|package| !package.is_built_in) { return false; }
            availablePackagesTarget.remove(packageName);
        }
        true
    }

    /// Validates all external names before removing any replaced built-in registrations.
    #[allow(non_snake_case)]
    fn prepareExternalToolPkgOverride(
        loadResult: &ToolPkgLoadResult,
        availablePackagesTarget: &mut BTreeMap<String, ToolPackage>,
        toolPkgContainersTarget: &mut BTreeMap<String, ToolPkgContainerRuntime>,
        toolPkgSubpackageByPackageNameTarget: &mut BTreeMap<String, ToolPkgSubpackageRuntime>,
    ) -> Result<(), String> {
        let mut builtInContainersToRemove = BTreeSet::new();
        let mut builtInStandalonePackagesToRemove = BTreeSet::new();
        let mut conflictingNames = Vec::new();
        conflictingNames.push(loadResult.containerPackage.name.clone());
        conflictingNames.extend(
            loadResult
                .subpackagePackages
                .iter()
                .map(|subpackage| subpackage.name.clone()),
        );

        for packageName in conflictingNames {
            let owner = match toolPkgSubpackageByPackageNameTarget.get(&packageName) {
                Some(child) => {
                    if !toolPkgContainersTarget.contains_key(&child.containerPackageName) {
                        return Err(format!("ToolPkg member '{}' has an unregistered owner '{}'",
                            packageName, child.containerPackageName));
                    }
                    child.containerPackageName.as_str()
                }
                None => &packageName,
            };
            if let Some(container) = toolPkgContainersTarget.get(owner) {
                if container.sourceType != ToolPkgSourceType::ASSET {
                    return Err(format!("ToolPkg member '{}' is already registered by '{}' at '{}'",
                        packageName, container.packageName, container.sourcePath));
                }
                builtInContainersToRemove.insert(container.packageName.clone());
                continue;
            }
            if let Some(existingPackage) = availablePackagesTarget.get(&packageName) {
                if !existingPackage.is_built_in {
                    return Err(format!("ToolPkg member '{}' is already registered as an external standalone package", packageName));
                }
                builtInStandalonePackagesToRemove.insert(packageName);
            }
        }

        for containerPackageName in builtInContainersToRemove {
            Self::removeToolPkgContainerFromTargets(
                &containerPackageName,
                availablePackagesTarget,
                toolPkgContainersTarget,
                toolPkgSubpackageByPackageNameTarget,
            );
        }
        for packageName in builtInStandalonePackagesToRemove {
            availablePackagesTarget.remove(&packageName);
        }
        Ok(())
    }

    /// Validates source ownership and manifest restrictions before writing an installed update.
    fn bundledInstallationScope(
        &self,
        packageName: &str,
        sourceFileName: &str,
        loadResult: &Option<ToolPkgLoadResult>,
    ) -> Result<ToolPkgConfigScope, String> {
        let records = self.scopeState.0.load();
        let Some(record) = records.get(packageName) else {
            return Self::bundledCandidateScope(loadResult);
        };
        if record.settings["customized"] == true {
            return Err(format!(
                "Package has a custom implementation: {packageName}"
            ));
        }
        if record.settings["builtin"] == true {
            if !record.sourceName.is_empty() {
                return Err(format!(
                    "Built-in package has an unexpected source: {packageName}"
                ));
            }
        } else if record.sourceName != sourceFileName {
            return Err(format!(
                "Package source conflicts with installation: {packageName}"
            ));
        }
        let scope = serde_json::from_value::<ToolPkgConfigScope>(serde_json::Value::String(
            record.scope.clone(),
        ))
        .map_err(|error| error.to_string())?;
        let requiredScope = loadResult
            .as_ref()
            .map(|loaded| Self::requiredInstallationScope(&loaded.containerRuntime))
            .transpose()?
            .flatten();
        if requiredScope.is_some_and(|required| required != scope) {
            return Err(format!(
                "Package {packageName} cannot be updated in {} scope",
                scope.as_str()
            ));
        }
        Ok(scope)
    }

    /// Resolves the manifest restriction for a bundled asset before installation.
    fn bundledCandidateScope(
        loadResult: &Option<ToolPkgLoadResult>,
    ) -> Result<ToolPkgConfigScope, String> {
        match loadResult
            .as_ref()
            .map(|loaded| Self::requiredInstallationScope(&loaded.containerRuntime))
            .transpose()?
            .flatten()
        {
            Some(scope) => Ok(scope),
            None => Ok(ToolPkgConfigScope::Device),
        }
    }

    #[allow(non_snake_case)]
    fn packageNameFromScanResult(result: &PackageScanCandidateResult) -> Option<String> {
        if let Some(package) = &result.toolPackage {
            return Some(package.name.clone());
        }
        if let Some(loadResult) = &result.toolPkgLoadResult {
            return Some(loadResult.containerPackage.name.clone());
        }
        None
    }

    #[allow(non_snake_case)]
    fn filesHaveSameContent(&self, left: &Path, right: &Path) -> Result<bool, String> {
        let leftBytes = self
            .filesystem
            .readFileBytes(&vfsPathString(left))
            .map_err(|error| error.to_string())?;
        let rightBytes = self
            .filesystem
            .readFileBytes(&vfsPathString(right))
            .map_err(|error| error.to_string())?;
        Ok(leftBytes == rightBytes)
    }

    /// Resolves caller file paths through the runtime VFS, preserving compatibility inputs.
    #[allow(non_snake_case)]
    fn resolveInputFile(&self, path: &str) -> Result<(operit_vfs::VisualFileSystem::VisualFileSystem, String), String> {
        let storage = self.context.runtimeStorageHost.clone().ok_or("Package import requires runtime storage")?;
        let context = crate::ToolExecutionManager::ToolExecutionManager::currentToolRuntimeContext();
        let directory = context.as_ref().map(|context| context.fileDirectory(storage)).transpose()?.flatten();
        let vfs = (&self.context).vfs()?;
        let path = vfs.resolveResourcePath(directory.as_deref(), path)?;
        Ok((vfs, path))
    }

    /// Keeps imported archives in the virtual namespace without native staging.
    fn resolveImportFile(&self, path: &str) -> Result<PathBuf, String> {
        let (_, path) = self.resolveInputFile(path)?;
        Ok(path.into())
    }

    /// Imports a package file from external storage into package storage.
    #[allow(non_snake_case)]
    pub fn addPackageFileFromExternalStorage(&self, filePath: &str) -> impl Future<Output = String> + 'static {
        let result = self.addPackageFileFromExternalStorageResult(filePath);
        async move { match result.await {
            Ok(result) => formatExternalPackageImportResult(&result),
            Err(error) => error,
        } }
    }

    /// Imports a package file from external storage and returns structured metadata.
    #[allow(non_snake_case)]
    pub fn addPackageFileFromExternalStorageResult(
        &self,
        filePath: &str,
    ) -> impl Future<Output = Result<ExternalPackageImportResult, String>> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        let serial = Arc::clone(&self.registryScanSerial);
        let filePath = filePath.to_owned();
        async move {
            let _transaction = serial.lock().await;
            let prepared = manager.load_full().prepareToolPkgImport(&filePath, None).await;
            Self::editAsync(&manager, |owner| Box::pin(async move {
            let result = match prepared {
                Ok(prepared) => owner.addPackageFileFromExternalStorageResultInternal(
                    &filePath, PackageFileImportSource::Local, prepared.as_ref(),
                ).await,
                Err(error) => Err(error),
            };
            match &result {
                Ok(_) => owner.clearManualToolPkgLoadIssues(&filePath, None),
                Err(error) => owner.recordManualToolPkgLoadIssue(&filePath, None, "import_failed", error, "package"),
            }
            result
            })).await
        }
    }

    /// Performs package-file validation and registration without changing issue state.
    #[allow(non_snake_case)]
    async fn addPackageFileFromExternalStorageResultInternal(
        &mut self,
        filePath: &str,
        importSource: PackageFileImportSource,
        prepared: Option<&PreparedToolPkgImport>,
    ) -> Result<ExternalPackageImportResult, String> {
        let source = self.resolveImportFile(filePath)?;
        let filePath = source.to_str().ok_or("Package path is not UTF-8")?;
        let file = PathBuf::from(filePath);
        let downloadedFileExists = matches!(
            self.filesystem.fileExists(filePath),
            Ok(info) if info.exists && !info.isDirectory
        );
        if !downloadedFileExists {
            return Err(format!("Cannot access file at path: {filePath}"));
        }

        let lowerPath = filePath.to_ascii_lowercase();
        let isJsLike = lowerPath.ends_with(".js") || lowerPath.ends_with(".ts");
        let isHjson = lowerPath.ends_with(".hjson");
        let isToolPkg = lowerPath.ends_with(".toolpkg");
        if !isJsLike && !isHjson && !isToolPkg {
            return Err("Only HJSON, JavaScript (.js), TypeScript (.ts) and ToolPkg (.toolpkg) package files are supported"
                .to_string());
        }

        if isToolPkg {
            let prepared = prepared.ok_or("ToolPkg registration was not prepared")?;
            let preview = prepared.archive.preview();
            if importSource == PackageFileImportSource::Local {
                if let Some(target) = self.localToolPkgUpdateTarget(preview).await? {
                    prepared.atPath(self.filesystem.as_ref(), &file, target.scope)?;
                    return self.replaceLocalToolPkgFile(prepared.archive.bytes(), target, prepared).await;
                }
            }
            let scope = self.importedToolPkgScope(preview).await?;
            let (loadResult, loadIssues) = prepared
                .atPath(self.filesystem.as_ref(), &file, scope)
                .map_err(|error| format!("Error importing package: {error}"))?;
            appendUniqueToolPkgLoadIssues(Arc::make_mut(&mut self.manualToolPkgLoadIssues), &loadIssues);
            let packageName = loadResult.containerPackage.name.clone();
            let marketOrigin = loadResult.marketOrigin.clone();
            if !self.canImportToolPkg(&loadResult).await? {
                return Err(duplicate_package_error(&packageName));
            }
            let packageRoot = self
                .storePaths
                .runtime_storage_path(&ExtensionStore::root("package", scope.as_str())?);
            self.filesystem
                .makeDirectory(&vfsPathString(&packageRoot), true)
                .map_err(|error| error.to_string())?;
            let fileName = file
                .file_name()
                .ok_or_else(|| "Error importing package: invalid file name".to_string())?;
            let destinationFile = packageRoot.join(fileName);
            if file != destinationFile {
                self.filesystem
                    .copyFile(&vfsPathString(&file), &vfsPathString(&destinationFile), false)
                    .map_err(|error| format!("Error importing package: {error}"))?;
            }
            let (importedLoadResult, importedLoadIssues) = prepared
                .atPath(self.filesystem.as_ref(), &destinationFile, scope)
                .map_err(|error| format!("Error importing package: {error}"))?;
            appendUniqueToolPkgLoadIssues(Arc::make_mut(&mut self.manualToolPkgLoadIssues), &importedLoadIssues);
            if !self.registerImportedToolPkg(importedLoadResult).await? {
                return Err(duplicate_package_error(&packageName));
            }
            let sourceNotice = marketOrigin.map(|origin| {
                format!(
                    "this is the {} marketplace ToolPkg '{}' (version: {}, author: {}). Please support the original author and beware of resales.",
                    origin.market,
                    packageName,
                    origin.version,
                    origin.author.join(", ")
                )
            });
            return Ok(ExternalPackageImportResult {
                packageName,
                packageFormat: "toolpkg".to_string(),
                storedPath: destinationFile.to_string_lossy().replace('\\', "/"),
                sourceNotice,
            });
        }

        let packageFormat = if isHjson {
            "hjson"
        } else if lowerPath.ends_with(".ts") {
            "typescript"
        } else {
            "javascript"
        };
        let packageMetadata = if isHjson {
            let content = self
                .filesystem
                .readFile(&vfsPathString(&file))
                .map_err(|error| format!("Error importing package: {error}"))?;
            JsPackageLoader::parse_metadata(&content, "")
                .map_err(|error| format!("Error importing package: {error}"))?
        } else {
            self.loadPackageFromJsFileResult(&file)
                .map_err(|error| format!("Failed to parse {packageFormat} package file: {error}"))?
        };

        let customization = self.customizablePackage(&packageMetadata.name).await?;
        if customization.is_none()
            && (self.availablePackages().contains_key(&packageMetadata.name)
                || self.toolPkgManager().isToolPkgContainer(&packageMetadata.name)
                || self.toolPkgManager().hasSubpackage(&packageMetadata.name))
        {
            return Err(duplicate_package_error(&packageMetadata.name));
        }

        self.filesystem
            .makeDirectory(&vfsPathString(&self.storePaths.packages_dir()), true)
            .map_err(|error| format!("Error importing package: {error}"))?;
        let fileName = file
            .file_name()
            .ok_or_else(|| "Error importing package: invalid file name".to_string())?;
        let scope = match &customization {
            Some(record) => serde_json::from_value::<ToolPkgConfigScope>(serde_json::Value::String(record.scope.clone()))
                .map_err(|error| error.to_string())?,
            None => ToolPkgConfigScope::Device,
        };
        let packageRoot = self.storePaths.runtime_storage_path(&ExtensionStore::root("package", scope.as_str())?);
        self.filesystem.makeDirectory(&vfsPathString(&packageRoot), true).map_err(|error| error.to_string())?;
        let destinationFile = packageRoot.join(fileName);
        if file != destinationFile {
            self.filesystem
                .copyFile(&vfsPathString(&file), &vfsPathString(&destinationFile), false)
                .map_err(|error| format!("Error importing package: {error}"))?;
        }

        let scriptMarketOrigin = if isJsLike {
            let script = self
                .filesystem
                .readFile(&vfsPathString(&file))
                .map_err(|error| format!("Error importing package: {error}"))?;
            ToolPkgProtection::readScriptMarketOrigin(&script, &packageMetadata.name)
        } else {
            None
        };
        if customization.is_some() {
            let enabledNames = self.getEnabledPackageNamesInternal().await;
            self.saveEnabledPackageNames(&enabledNames).await.map_err(|error| error.to_string())?;
            self.extensionStore().customizePackage(
                &packageMetadata.name, &fileName.to_string_lossy(), vec![packageMetadata.name.clone()],
            ).await?;
            Arc::make_mut(&mut self.externalPackageScanCache).remove(&vfsPathString(&destinationFile));
            self.loadAvailablePackages();
        } else {
            self.registerScope(
                &packageMetadata.name, &fileName.to_string_lossy(), false,
                vec![packageMetadata.name.clone()], scope, None,
            ).await?;
            self.pluginPackageManager.registerPackage(ToolPackage {
                is_built_in: false,
                ..packageMetadata.clone()
            });
        }
        let sourceNotice = scriptMarketOrigin.map(|origin| {
            format!(
                "this is the {} marketplace script '{}' (version: {}, author: {}). Please support the original author and beware of resales.",
                origin.market,
                packageMetadata.name,
                origin.version,
                origin.author.join(", ")
            )
        });
        Ok(ExternalPackageImportResult {
            packageName: packageMetadata.name,
            packageFormat: packageFormat.to_string(),
            storedPath: destinationFile.to_string_lossy().replace('\\', "/"),
            sourceNotice,
        })
    }

    /// Lists built-in identities currently supplied by user-installed custom packages.
    #[allow(non_snake_case)]
    pub fn getCustomizedPackageNames(&self) -> impl Future<Output = Result<Vec<String>, String>> + 'static {
        let store = self.extensionStore();
        async move {
            Ok(store.activeRecords("package").await?
                .into_iter()
                .filter(|record| record.settings["customized"] == true)
                .map(|record| record.id)
                .collect())
        }
    }

    /// Resolves an installed built-in identity that accepts a custom implementation.
    async fn customizablePackage(&self, packageName: &str) -> Result<Option<ExtensionRecord>, String> {
        Ok(self.extensionStore()
            .activeRecords("package").await?
            .into_iter()
            .find(|record| {
                record.id == packageName
                    && (record.settings["builtin"] == true || record.settings["customized"] == true)
            }))
    }

    /// Reads import identity without creating a registration engine.
    fn readToolPkgImportManifest(bytes: &[u8]) -> Result<ToolPkgManifestPreview, String> {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes))
            .map_err(|error| error.to_string())?;
        let index = ToolPkgArchiveParser::buildZipEntryIndex(&mut archive);
        ToolPkgArchiveParser::readToolPkgManifestPreview(&mut archive, &index)
            .ok_or_else(|| "ToolPkg manifest is missing or invalid".to_string())
    }

    /// Selects only an ordinary local installation; existing customization keeps its own path.
    async fn localToolPkgUpdateTarget(
        &self,
        preview: &ToolPkgManifestPreview,
    ) -> Result<Option<LocalToolPkgUpdateTarget>, String> {
        let id = preview.manifest.toolpkgId.as_str();
        let store = self.extensionStore();
        let records = store.records("package").await?;
        let matching: Vec<_> = records.iter().filter(|record| record.id == id).collect();
        let Some(record) = matching.first().copied() else {
            if self.availablePackages().contains_key(id)
                || self.toolPkgManager().isToolPkgContainer(id)
                || self.toolPkgManager().hasSubpackage(id)
            {
                return Err(duplicate_package_error(id));
            }
            return Ok(None);
        };
        if record.settings["builtin"] == true || record.settings["customized"] == true {
            return Ok(None);
        }
        if matching.len() != 1 {
            return Err(format!("Extension ownership conflict: package:{id}"));
        }
        let record = record.clone();
        let runtime = self.getToolPkgContainerRuntime(id)
            .ok_or_else(|| format!("Installed ToolPkg container is unavailable: {id}"))?;
        if id.is_empty() || id != id.trim() || runtime.packageName != id
            || runtime.sourceType != ToolPkgSourceType::EXTERNAL
            || !self.availablePackages().get(id).is_some_and(|package| !package.is_built_in)
        {
            return Err(format!("ToolPkg cannot be replaced by a local import: {id}"));
        }
        let scope: ToolPkgConfigScope = serde_json::from_value(serde_json::Value::String(record.scope.clone()))
            .map_err(|error| error.to_string())?;
        if preview.manifest.installationScope.is_some_and(|required| required != scope) {
            return Err(format!("ToolPkg {id} cannot be updated in {} scope", scope.as_str()));
        }
        let root = ExtensionStore::root("package", &record.scope)?;
        let archive = self.storePaths.runtime_storage_path(&root).join(&record.sourceName);
        if record.sourceName.is_empty() || !hasToolPkgExtension(&record.sourceName)
            || self.storePaths.runtime_storage_key(Path::new(&runtime.sourcePath))?
                != format!("{root}/{}", record.sourceName)
            || records.iter().any(|other| other.id != id && other.scope == record.scope
                && other.sourceName == record.sourceName)
        {
            return Err(format!("ToolPkg source does not match its installation: {id}"));
        }
        let exists = self.filesystem.fileExists(&vfsPathString(&archive))?;
        if !exists.exists || exists.isDirectory {
            return Err(format!("Installed ToolPkg archive is missing: {id}"));
        }
        let previous = self.filesystem.readFileBytes(&vfsPathString(&archive))?;
        if ToolPkgProtection::isMarketArchive(&previous) || self.isInstalledMarketToolPkg(&archive).await? {
            return Err(format!("Marketplace ToolPkg cannot be replaced by a local import: {id}"));
        }
        let support = self.toolHandler.runtimeSupport();
        for asset in support.bundledExternalPluginAssets().iter().chain(support.builtinPluginAssets()) {
            if hasToolPkgExtension(asset.name) && packageSourceFileName(asset.name) == record.sourceName
                && Self::readToolPkgImportManifest(&asset.readBytes()?)?.manifest.toolpkgId == id
            {
                return Err(format!("Bundled ToolPkg cannot be replaced by a local import: {id}"));
            }
        }
        let previous = self.loadedToolPkgSnapshot(&runtime)?;
        Ok(Some(LocalToolPkgUpdateTarget { record, runtime, scope, archive, previous }))
    }

    /// Retains published declarations so a failed file transaction can restore its previous owner.
    fn loadedToolPkgSnapshot(&self, runtime: &ToolPkgContainerRuntime) -> Result<ToolPkgLoadResult, String> {
        Ok(ToolPkgLoadResult {
            containerPackage: self.availablePackages().get(&runtime.packageName).ok_or("Installed ToolPkg metadata is missing")?.clone(),
            subpackagePackages: runtime.subpackages.iter().map(|child| {
                self.availablePackages().get(&child.packageName).cloned()
                    .ok_or_else(|| format!("Installed ToolPkg member is missing: {}", child.packageName))
            }).collect::<Result<_, _>>()?,
            marketOrigin: runtime.marketOrigin.clone(),
            containerRuntime: runtime.clone(),
        })
    }

    /// Freezes retained child preferences and leaves every newly added child disabled.
    fn mergeLocalToolPkgUpdateSettings(
        record: &ExtensionRecord,
        oldRuntime: &ToolPkgContainerRuntime,
        newRuntime: &ToolPkgContainerRuntime,
    ) -> Result<serde_json::Value, String> {
        if record.id != oldRuntime.packageName || record.id != newRuntime.packageName {
            return Err("ToolPkg update must preserve its installation identity".into());
        }
        let mut oldMembers: BTreeSet<String> = serde_json::from_value(record.settings["members"].clone())
            .map_err(|error| error.to_string())?;
        oldMembers.retain(|name| name == &record.id
            || oldRuntime.subpackages.iter().any(|child| &child.packageName == name));
        oldMembers.insert(record.id.clone());
        let mut members = vec![record.id.clone()];
        let mut memberSet = BTreeSet::from([record.id.clone()]);
        for child in &newRuntime.subpackages {
            if child.packageName.is_empty() || child.packageName != child.packageName.trim()
                || child.packageName.chars().any(char::is_control)
                || child.containerPackageName != record.id
                || !memberSet.insert(child.packageName.clone())
            {
                return Err("ToolPkg update has inconsistent or duplicate members".into());
            }
            members.push(child.packageName.clone());
        }
        let oldStates: BTreeMap<String, bool> =
            serde_json::from_value(record.settings["subpackageStates"].clone())
                .map_err(|error| error.to_string())?;
        let retainedStates: BTreeMap<_, _> = oldRuntime.subpackages.iter().map(|child| {
            (child.packageName.clone(), oldStates.get(&child.packageName)
                .copied().unwrap_or(child.enabledByDefault))
        }).collect();
        let states: BTreeMap<_, _> = newRuntime.subpackages.iter().map(|child| {
            (child.packageName.clone(), retainedStates.get(&child.packageName).copied().unwrap_or(false))
        }).collect();
        let mut settings = record.settings.clone();
        for field in ["enabledNames", "disabledNames"] {
            let names: Vec<String> = serde_json::from_value(settings[field].clone())
                .map_err(|error| error.to_string())?;
            settings[field] = serde_json::json!(names.into_iter()
                .filter(|name| oldMembers.contains(name) && memberSet.contains(name))
                .collect::<Vec<_>>());
        }
        settings["members"] = serde_json::json!(members);
        settings["subpackageStates"] = serde_json::json!(states);
        let fields = settings.as_object_mut().ok_or("Package settings must be an object")?;
        match Self::requiredInstallationScope(newRuntime)? {
            Some(scope) => { fields.insert("installationScope".into(), serde_json::json!(scope)); }
            None => { fields.remove("installationScope"); }
        }
        Ok(settings)
    }

    /// Loads the complete candidate while the old owner remains registered for conflict checks.
    fn loadLocalToolPkgUpdate(
        &self,
        file: &Path,
        bytes: &[u8],
        target: &LocalToolPkgUpdateTarget,
        prepared: &PreparedToolPkgImport,
    ) -> Result<ToolPkgLoadResult, String> {
        if self.filesystem.readFileBytes(&vfsPathString(file))? != bytes {
            return Err("ToolPkg archive changed during its update".into());
        }
        let (loaded, issues) = prepared.atPath(self.filesystem.as_ref(), file, target.scope)?;
        if !issues.is_empty() {
            return Err(issues.into_iter().map(|issue| issue.message).collect::<Vec<_>>().join("; "));
        }
        if !self.toolPkgManager().canRegisterToolPkgReplacing(
            &target.record.id, &loaded, self.availablePackages(),
        ) {
            return Err(format!("ToolPkg update has a naming conflict: {}", target.record.id));
        }
        Ok(loaded)
    }

    /// Writes the archive through its existing scope, including shared file synchronization.
    async fn writeLocalToolPkgArchive(
        &self,
        target: &LocalToolPkgUpdateTarget,
        bytes: &[u8],
    ) -> Result<(), String> {
        if target.scope == ToolPkgConfigScope::Space {
            RuntimeFileSyncStore::new(self.storageHost.clone(), RUNTIME_SYNC_DIR_PATH)
                .writeOrdinaryBytes(&self.storePaths.runtime_storage_key(&target.archive)?, bytes).await
        } else {
            self.filesystem.writeFileBytes(&vfsPathString(&target.archive), bytes)
        }
    }

    /// Publishes already validated declarations and retires replaced realms after releasing the owner lock.
    fn publishImportedToolPkg(&mut self, loaded: ToolPkgLoadResult) -> Result<(), String> {
        let name = loaded.containerPackage.name.clone();
        let mut containers = self.toolPkgManager().getToolPkgContainerRuntimeMap();
        let mut children = self.toolPkgManager().getToolPkgSubpackageRuntimeMap();
        if !ToolPkgManager::canRegisterToolPkgInRegistry(
            &loaded, self.availablePackages(), &containers, &children, Some(&name),
        ) {
            return Err(format!("ToolPkg registration conflicts with an existing owner: {name}"));
        }
        self.resourceReader().deleteToolPkgCacheDir(&name)?;
        let mut packages = std::mem::take(self.availablePackagesMut());
        Self::removeToolPkgContainerFromTargets(&name, &mut packages, &mut containers, &mut children);
        packages.remove(&name);
        let sourcePath = loaded.containerRuntime.sourcePath.clone();
        assert!(Self::registerToolPkgInto(loaded, &mut packages, &mut containers, &mut children),
            "validated ToolPkg replacement must preserve registry ownership");
        let prepared = self.toolPkgManager().prepareRuntimeMaps(containers, children);
        self.pluginPackageManager.replaceAvailablePackages(packages);
        let retired = self.pluginPackageManager.publishToolPkgRuntimes(prepared);
        self.context.hostRuntimeTaskSchedulerHost.as_ref().ok_or("Package publication requires a runtime scheduler")?
            .scheduleHostRuntimeTask("operit-package-retire", Box::new(move || {
                for engine in retired { engine.destroy(); }
            })).map_err(|error| error.to_string())?;
        Arc::make_mut(&mut self.externalPackageScanCache).remove(&sourcePath);
        self.toolPkgTextResourceCache.clear();
        Ok(())
    }

    /// Requires a fresh registration, rather than trusting readiness retained from a failed refresh.
    async fn validateLocalToolPkgReload(
        &self,
        expected: &ToolPkgContainerRuntime,
        record: &ExtensionRecord,
        archive: &[u8],
    ) -> Result<(), String> {
        let actual = self.getToolPkgContainerRuntime(&record.id)
            .ok_or_else(|| format!("Failed to reload ToolPkg '{}'", record.id))?;
        let childNames = |runtime: &ToolPkgContainerRuntime| runtime.subpackages.iter()
            .map(|child| (child.packageName.clone(), child.containerPackageName.clone(),
                child.entryPath.clone(), child.enabledByDefault))
            .collect::<BTreeSet<_>>();
        let resources = |runtime: &ToolPkgContainerRuntime| runtime.resources.iter()
            .map(|resource| (resource.key.clone(), resource.path.clone(), resource.mime.clone()))
            .collect::<BTreeSet<_>>();
        if actual.packageName != expected.packageName || actual.sourceType != expected.sourceType
            || actual.sourcePath != expected.sourcePath || actual.version != expected.version
            || actual.apiVersion != expected.apiVersion || actual.mainEntry != expected.mainEntry
            || actual.supportedPlatforms != expected.supportedPlatforms
            || actual.deprecated != expected.deprecated || actual.replacement != expected.replacement
            || resources(&actual) != resources(expected)
            || childNames(&actual) != childNames(expected)
            || self.extensionStore().record("package", &record.id).await? != *record
            || self.filesystem.readFileBytes(&expected.sourcePath)? != archive
        {
            return Err(format!("Reloaded ToolPkg does not match its update: {}", record.id));
        }
        let mut members = BTreeSet::from([record.id.clone()]);
        members.extend(expected.subpackages.iter().map(|child| child.packageName.clone()));
        if members.iter().any(|name| !self.availablePackages().contains_key(name))
            || self.toolPkgLoadIssues.iter().any(|issue| issue.sourcePath == expected.sourcePath
                || issue.packageName.as_ref().is_some_and(|name| members.contains(name)))
        {
            return Err(format!("ToolPkg registration failed after replacement: {}", record.id));
        }
        Ok(())
    }

    /// Restores raw metadata too, because a failed record write may no longer be parseable.
    async fn rollbackLocalToolPkgUpdate(
        &mut self,
        target: &LocalToolPkgUpdateTarget,
        archive: &[u8],
        descriptorKey: &str,
        descriptor: &[u8],
    ) -> Result<(), String> {
        let mut errors = Vec::new();
        if let Err(error) = self.writeLocalToolPkgArchive(target, archive).await {
            errors.push(format!("restoring archive failed: {error}"));
        }
        let storage = self.storageHost.clone();
        let restored = if target.scope == ToolPkgConfigScope::Space {
            RuntimeFileSyncStore::new(storage.clone(), RUNTIME_SYNC_DIR_PATH)
                .writeOrdinaryBytes(descriptorKey, descriptor).await
        } else {
            storage.writeBytes(descriptorKey, descriptor).map_err(|error| error.to_string())
        };
        if let Err(error) = restored { errors.push(format!("restoring installation record failed: {error}")); }
        self.scopeState.insert(target.record.clone());
        match storage.readBytes(descriptorKey) {
            Ok(bytes) if bytes == descriptor => {}
            Ok(_) => errors.push("restored installation record differs from its backup".into()),
            Err(error) => errors.push(format!("reading restored installation record failed: {error}")),
        }
        if let Err(error) = self.publishImportedToolPkg(target.previous.clone()) {
            errors.push(format!("reloading previous ToolPkg failed: {error}"));
        }
        if let Err(error) = self.validateLocalToolPkgReload(&target.runtime, &target.record, archive).await {
            errors.push(error);
        }
        if errors.is_empty() {
            self.notifyToolPkgRuntimeChangeListeners();
            Ok(())
        } else { Err(errors.join("; ")) }
    }

    /// Deletes only transaction files; recovery backups survive an unsuccessful rollback.
    fn cleanLocalToolPkgUpdateFiles(&self, files: &[&Path]) -> Result<(), String> {
        let mut errors = Vec::new();
        for file in files {
            let path = vfsPathString(file);
            let result = self.filesystem.fileExists(&path).and_then(|entry| {
                if entry.exists { self.filesystem.deleteFile(&path, false) } else { Ok(()) }
            });
            if let Err(error) = result { errors.push(format!("{path}: {error}")); }
        }
        if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
    }

    /// Replaces one local archive without uninstalling its owner or relocating configuration.
    async fn replaceLocalToolPkgFile(
        &mut self,
        bytes: &[u8],
        target: LocalToolPkgUpdateTarget,
        prepared: &PreparedToolPkgImport,
    ) -> Result<ExternalPackageImportResult, String> {
        let storage = self.storageHost.clone();
        let descriptorKey = operit_store::ExtensionStore::recordPath(
            "package", &target.record.id, &target.record.scope,
        )?;
        let descriptor = storage.readBytes(&descriptorKey).map_err(|error| error.to_string())?;
        let previous = self.filesystem.readFileBytes(&vfsPathString(&target.archive))?;
        let directory = target.archive.parent().ok_or("ToolPkg archive has no parent directory")?;
        let nonce = uuid::Uuid::new_v4();
        let staging = directory.join(format!(".local-toolpkg-update-{nonce}.staging"));
        let backup = directory.join(format!(".local-toolpkg-update-{nonce}.backup"));
        let recordBackup = directory.join(format!(".local-toolpkg-update-{nonce}.record-backup"));
        let mut mutationStarted = false;
        let outcome: Result<(), String> = async {
            self.filesystem.writeFileBytes(&vfsPathString(&staging), bytes)?;
            let mut loaded = self.loadLocalToolPkgUpdate(&staging, bytes, &target, prepared)?;
            loaded.containerRuntime.sourcePath = vfsPathString(&target.archive);
            self.filesystem.writeFileBytes(&vfsPathString(&backup), &previous)?;
            self.filesystem.writeFileBytes(&vfsPathString(&recordBackup), &descriptor)?;
            if self.filesystem.readFileBytes(&vfsPathString(&backup))? != previous
                || self.filesystem.readFileBytes(&vfsPathString(&recordBackup))? != descriptor
                || storage.readBytes(&descriptorKey).map_err(|error| error.to_string())? != descriptor
                || self.filesystem.readFileBytes(&vfsPathString(&target.archive))? != previous
                || self.extensionStore().record("package", &target.record.id).await? != target.record
            {
                return Err("ToolPkg installation changed during update validation".into());
            }
            mutationStarted = true;
            if target.scope == ToolPkgConfigScope::Space {
                self.writeLocalToolPkgArchive(&target, bytes).await?;
            } else {
                self.filesystem.deleteFile(&vfsPathString(&target.archive), false)?;
                self.filesystem.moveFile(&vfsPathString(&staging), &vfsPathString(&target.archive))?;
            }
            if self.extensionStore().record("package", &target.record.id).await? != target.record {
                return Err("ToolPkg installation ownership changed during replacement".into());
            }
            let settings = Self::mergeLocalToolPkgUpdateSettings(
                &target.record, &target.runtime, &loaded.containerRuntime,
            )?;
            // Persist member states before scanning, then notify only after validation succeeds.
            self.writeScopeSettings(&target.record.id, settings.clone()).await?;
            self.publishImportedToolPkg(loaded.clone())?;
            let mut expectedRecord = target.record.clone();
            expectedRecord.settings = settings;
            self.validateLocalToolPkgReload(&loaded.containerRuntime, &expectedRecord, bytes).await?;
            self.notifyToolPkgRuntimeChangeListeners();
            Ok(())
        }.await;
        match outcome {
            Ok(()) => {
                let sourceNotice = self.cleanLocalToolPkgUpdateFiles(&[&staging, &backup, &recordBackup])
                    .err().map(|error| format!("ToolPkg update succeeded; temporary file cleanup failed: {error}"));
                Ok(ExternalPackageImportResult {
                    packageName: target.record.id, packageFormat: "toolpkg".into(),
                    storedPath: vfsPathString(&target.archive), sourceNotice,
                })
            }
            Err(error) => {
                let rollback = if mutationStarted {
                    self.rollbackLocalToolPkgUpdate(&target, &previous, &descriptorKey, &descriptor).await
                } else { Ok(()) };
                let cleanup = if rollback.is_ok() {
                    self.cleanLocalToolPkgUpdateFiles(&[&staging, &backup, &recordBackup])
                } else { self.cleanLocalToolPkgUpdateFiles(&[&staging]) };
                let mut message = format!("ToolPkg update failed: {error}");
                if let Err(restore) = rollback {
                    message.push_str(&format!("; rollback failed: {restore}; recovery backups: {}, {}",
                        vfsPathString(&backup), vfsPathString(&recordBackup)));
                }
                if let Err(cleanup) = cleanup { message.push_str(&format!("; temporary file cleanup failed: {cleanup}")); }
                Err(message)
            }
        }
    }

    /// Resolves an archive's installation scope before executing registration code.
    async fn importedToolPkgScope(&self, preview: &ToolPkgManifestPreview) -> Result<ToolPkgConfigScope, String> {
        if let Some(runtime) = self.getToolPkgContainerRuntime(&preview.manifest.toolpkgId) {
            if matches!(runtime.sourceType, ToolPkgSourceType::MARKET | ToolPkgSourceType::EXTERNAL) {
                return self.installedPackageConfigScope(Path::new(&runtime.sourcePath));
            }
        }
        if let Some(record) = self.customizablePackage(&preview.manifest.toolpkgId).await? {
            return serde_json::from_value(serde_json::Value::String(record.scope))
                .map_err(|error| error.to_string());
        }
        match preview.manifest.installationScope {
            Some(scope) => Ok(scope),
            None => Ok(ToolPkgConfigScope::Device),
        }
    }

    /// Resolves the authenticated installation, including market archives saved
    /// by releases that incorrectly sent market downloads through external import.
    async fn marketToolPkgUpdateRuntime(&self, incoming: &ToolPkgLoadResult) -> Result<Option<ToolPkgContainerRuntime>, String> {
        let Some(existing) = self.getToolPkgContainerRuntime(&incoming.containerPackage.name) else {
            return Ok(None);
        };
        if !isSameMarketToolPkg(&existing, incoming) {
            return Ok(None);
        }
        if existing.sourceType == ToolPkgSourceType::EXTERNAL {
            let bytes = self.filesystem.readFileBytes(&existing.sourcePath)
                .map_err(|error| error.to_string())?;
            if ToolPkgProtection::isMarketArchive(&bytes) {
                let raw = ToolPkgProtection::unwrapMarketArchive(&bytes)?;
                ToolPkgProtection::validateMarketToolPkgArchive(&raw)?;
            } else if !self.isInstalledMarketToolPkg(Path::new(&existing.sourcePath)).await? {
                // A manifest's market_origin alone is not proof of market ownership.
                return Ok(None);
            }
        }
        Ok(Some(existing))
    }

    /// Applies canonical ownership checks to fresh imports and authorized replacements.
    async fn canImportToolPkg(&self, loadResult: &ToolPkgLoadResult) -> Result<bool, String> {
        let marketUpdate = self.marketToolPkgUpdateRuntime(loadResult).await?.is_some();
        if !marketUpdate && self
            .customizablePackage(&loadResult.containerPackage.name).await?
            .is_none()
        {
            return Ok(self
                .toolPkgManager()
                .canRegisterToolPkg(loadResult, self.availablePackages()));
        }
        Ok(ToolPkgManager::canRegisterToolPkgInRegistry(
            loadResult, self.availablePackages(),
            &self.toolPkgManager().getToolPkgContainerRuntimeMap(),
            &self.toolPkgManager().getToolPkgSubpackageRuntimeMap(),
            Some(&loadResult.containerPackage.name),
        ))
    }

    /// Registers an imported archive or switches its built-in owner to the custom source.
    async fn registerImportedToolPkg(&mut self, loadResult: ToolPkgLoadResult) -> Result<bool, String> {
        let name = loadResult.containerPackage.name.clone();
        if self.marketToolPkgUpdateRuntime(&loadResult).await?.is_some() {
            // Market updates replace the owned archive in place. Keep the scope,
            // configuration, enabled state and record's source filename intact.
            let path = loadResult.containerRuntime.sourcePath.clone();
            let version = loadResult.containerRuntime.version.clone();
            let marketOrigin = loadResult.containerRuntime.marketOrigin.clone();
            self.publishImportedToolPkg(loadResult)?;
            self.notifyToolPkgRuntimeChangeListeners();
            return Ok(self.getToolPkgContainerRuntime(&name).is_some_and(|runtime|
                runtime.sourcePath == path && runtime.version == version && runtime.marketOrigin == marketOrigin));
        }
        if self.customizablePackage(&name).await?.is_none() {
            return Ok(self.registerToolPkgInternal(loadResult).await);
        }
        let path = loadResult.containerRuntime.sourcePath.clone();
        let source = Path::new(&path)
            .file_name()
            .ok_or("Package source filename is missing")?
            .to_string_lossy();
        let mut members = vec![name.clone()];
        members.extend(
            loadResult
                .subpackagePackages
                .iter()
                .map(|package| package.name.clone()),
        );
        let enabledNames = self.getEnabledPackageNamesInternal().await;
        self.saveEnabledPackageNames(&enabledNames).await
            .map_err(|error| error.to_string())?;
        self.extensionStore().customizePackage(&name, &source, members).await?;
        self.publishImportedToolPkg(loadResult)?;
        self.notifyToolPkgRuntimeChangeListeners();
        Ok(self
            .getToolPkgContainerRuntime(&name)
            .is_some_and(|runtime| runtime.sourcePath == path))
    }

    /// Reads an archive from its registered ToolPkg source through the existing host abstractions.
    #[allow(non_snake_case)]
    pub fn readToolPkgArchiveBytes(&self, packageName: &str) -> Result<Vec<u8>, String> {
        let runtime = self
            .getToolPkgContainerRuntime(packageName)
            .ok_or("ToolPkg is not registered")?;
        match runtime.sourceType {
            ToolPkgSourceType::ASSET => RuntimeToolPkgAssetSource {
                runtimeSupport: self
                    .toolHandler
                    .runtimeDependencies()
                    .shared_runtime_support(),
            }
            .toolPkgAssetBytes(&runtime.sourcePath)
            .ok_or_else(|| "Registered ToolPkg asset is missing".to_string()),
            ToolPkgSourceType::EXTERNAL | ToolPkgSourceType::MARKET => self
                .filesystem
                .readFileBytes(&runtime.sourcePath)
                .map_err(|error| error.to_string()),
        }
    }

    /// Imports one marketplace artifact from bytes after validating its declared digest.
    #[allow(non_snake_case)]
    pub fn addMarketArtifactBytes(
        &mut self,
        bytes: Vec<u8>,
        fileName: String,
        expectedSha256: String,
    ) -> impl Future<Output = String> + 'static {
        let staged = (|| -> Result<_, String> {
            let digest = expectedSha256.trim().to_ascii_lowercase();
            if !isSha256Hex(&digest) { return Err("Market artifact SHA-256 is invalid".into()); }
            if sha256Hex(&bytes) != digest { return Err("Market artifact SHA-256 mismatch".into()); }
            let download = self.prepareMarketArtifactDownload(fileName.trim())?;
            let (vfs, download) = self.resolveInputFile(&download)?;
            let directory = Path::new(&download).parent().ok_or("Artifact staging directory is missing")?
                .to_string_lossy().into_owned();
            if let Err(error) = vfs.writeFileBytes(&download, &bytes) {
                let _ = vfs.deleteFile(&directory, true);
                return Err(format!("Error importing market artifact: {error}"));
            }
            Ok((self.addMarketArtifactFile(download, digest), vfs, directory))
        })().map_err(|error| self.recordAndReturnPackageError(&fileName, "market_import_failed", &error, "market_artifact"));
        async move {
            match staged {
                Ok((import, vfs, directory)) => {
                    let result = import.await;
                    let _ = vfs.deleteFile(&directory, true);
                    result
                }
                Err(error) => error,
            }
        }
    }

    /// Allocates marketplace staging entirely through the runtime VFS.
    #[allow(non_snake_case)]
    pub fn prepareMarketArtifactDownload(&self, fileName: &str) -> Result<String, String> {
        let fileName = fileName.trim();
        if fileName.is_empty()
            || Path::new(fileName)
                .file_name()
                .and_then(|name| name.to_str())
                != Some(fileName)
        {
            return Err("Market artifact file name is invalid".to_string());
        }
        let cache = operit_vfs::VisualFileSystem::VisualFileSystem::runtimePath(
            operit_util::RuntimeStorageLayout::RUNTIME_TOOLPKG_CACHE_DIR_PATH,
        )?;
        let directory = operit_vfs::VfsPath::joinVfsPath(
            &cache, &format!(".market-download-{}", currentTimeMillis()),
        )?;
        let path = operit_vfs::VfsPath::joinVfsPath(&directory, fileName)?;
        let vfs = (&self.context).vfs()?;
        vfs.makeDirectory(&directory, true)
            .map_err(|error| format!("Error preparing market artifact download: {error}"))?;
        Ok(path)
    }

    /// Imports a downloaded market artifact after checking its declared SHA-256.
    #[allow(non_snake_case)]
    pub fn addMarketArtifactFile(&self, filePath: String, expectedSha256: String) -> impl Future<Output = String> + 'static {
        self.importMarketArtifact(filePath, expectedSha256, false)
    }

    /// Awaits authenticated declarations before entering the existing installation transaction.
    fn importMarketArtifact(&self, filePath: String, expectedSha256: String, requireMarket: bool) -> impl Future<Output = String> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        let serial = Arc::clone(&self.registryScanSerial);
        async move {
            let _transaction = serial.lock().await;
            let prepared = manager.load_full()
                .prepareToolPkgImport(&filePath, Some(&expectedSha256)).await;
            Self::editAsync(&manager, |owner| Box::pin(async move { match prepared {
                Ok(prepared) if requireMarket => match prepared {
                    Some(prepared) if prepared.loaded.containerRuntime.sourceType == ToolPkgSourceType::MARKET => {
                        owner.addMarketToolPkgFileFromExternalStorageInternal(&filePath, &expectedSha256, &prepared).await
                    }
                    _ => owner.recordAndReturnPackageError(&filePath, "market_import_failed", "Market ToolPkg archive is missing marketplace authentication", "market_toolpkg"),
                },
                Ok(prepared) => owner.addMarketArtifactFileInternal(filePath, expectedSha256, prepared.as_ref()).await,
                Err(error) => owner.recordAndReturnPackageError(&filePath, "market_import_failed", &error, "market_artifact"),
            }})).await
        }
    }

    /// Applies an authenticated artifact after all untrusted registration code has completed.
    async fn addMarketArtifactFileInternal(&mut self, filePath: String, expectedSha256: String, prepared: Option<&PreparedToolPkgImport>) -> String {
        let validation = (|| -> Result<bool, String> {
            let normalizedSha256 = expectedSha256.trim().to_ascii_lowercase();
            if !isSha256Hex(&normalizedSha256) {
                return Err("Market artifact SHA-256 is invalid".to_string());
            }
            let (vfs, path) = self.resolveInputFile(&filePath)?;
            let bytes = vfs.readFileBytes(&path)?;
            if sha256Hex(&bytes) != normalizedSha256 {
                return Err("Market artifact SHA-256 mismatch".to_string());
            }
            Ok(ToolPkgProtection::isMarketArchive(&bytes))
        })();
        match validation {
            // Market archives need their authenticated installation path so scans
            // retain MARKET ownership and later updates can replace that owner.
            Ok(true) => return match prepared {
                Some(prepared) => self.addMarketToolPkgFileFromExternalStorageInternal(&filePath, &expectedSha256, prepared).await,
                None => self.recordAndReturnPackageError(&filePath, "market_import_failed", "ToolPkg registration was not prepared", "market_toolpkg"),
            },
            Ok(false) => {},
            Err(error) => return self.recordAndReturnPackageError(
                &filePath, "market_import_failed", &error, "market_artifact",
            ),
        }
        let result = match self.updateMarketScriptFile(&filePath).await {
            Ok(Some(result)) => Ok(result),
            Ok(None) => self.addPackageFileFromExternalStorageResultInternal(
                &filePath, PackageFileImportSource::MarketArtifact, prepared,
            ).await,
            Err(error) => Err(error),
        };
        match result {
            Ok(importResult) => {
                self.clearManualToolPkgLoadIssues(&filePath, None);
                formatExternalPackageImportResult(&importResult)
            }
            Err(error) => self.recordAndReturnPackageError(
                &filePath, "market_import_failed", &error, "market_artifact",
            ),
        }
    }

    /// Updates an installed standalone marketplace script under its existing owner.
    async fn updateMarketScriptFile(&mut self, filePath: &str) -> Result<Option<ExternalPackageImportResult>, String> {
        let lower = filePath.to_ascii_lowercase();
        if !lower.ends_with(".js") && !lower.ends_with(".ts") { return Ok(None); }
        let source = self.resolveImportFile(filePath)?;
        let bytes = self.filesystem.readFileBytes(&vfsPathString(&source))
            .map_err(|error| error.to_string())?;
        let text = ToolPkgProtection::decodeUtf8(&bytes)?;
        let package = JsPackageLoader::parse(&text)?;
        let Some(origin) = ToolPkgProtection::readScriptMarketOrigin(&text, &package.name) else {
            return Ok(None);
        };
        if !self.availablePackages().get(&package.name).is_some_and(|old| !old.is_built_in)
            || self.toolPkgManager().isToolPkgContainer(&package.name)
            || self.toolPkgManager().hasSubpackage(&package.name) { return Ok(None); }
        let store = self.extensionStore();
        let record = store.record("package", &package.name).await?;
        let destination = self.storePaths.runtime_storage_path(&format!("{}/{}",
            ExtensionStore::root("package", &record.scope)?, record.sourceName));
        let path = vfsPathString(&destination);
        let previous = self.filesystem.readFileBytes(&path).map_err(|error| error.to_string())?;
        let oldText = ToolPkgProtection::decodeUtf8(&previous)?;
        let Some(oldOrigin) = ToolPkgProtection::readScriptMarketOrigin(&oldText, &package.name) else {
            return Ok(None);
        };
        if !sameMarketOrigin(&oldOrigin, &origin, &package.name) { return Ok(None); }
        let expected = scanStandalonePackageScript(&text, false, &PackageScanActivation::read(&self.extensionStore()).await?)?;
        let outcome = (|| -> Result<(), String> {
            if source != destination {
                self.filesystem.deleteFile(&path, false).map_err(|error| error.to_string())?;
                self.filesystem.moveFile(&vfsPathString(&source), &path).map_err(|error| error.to_string())?;
            }
            if self.filesystem.readFileBytes(&path).map_err(|error| error.to_string())? != bytes {
                return Err("Market script changed during installation".into());
            }
            Arc::make_mut(&mut self.externalPackageScanCache).remove(&path);
            self.pluginPackageManager.registerPackage(expected);
            Ok(())
        })();
        if let Err(error) = outcome {
            self.filesystem.writeFileBytes(&path, &previous).map_err(|restore|
                format!("Market script update failed ({error}); restoring the previous script failed: {restore}"))?;
            Arc::make_mut(&mut self.externalPackageScanCache).remove(&path);
            return Err(error);
        }
        Ok(Some(ExternalPackageImportResult {
            packageName: package.name,
            packageFormat: if lower.ends_with(".ts") { "typescript" } else { "javascript" }.into(),
            storedPath: path,
            sourceNotice: Some(format!("Updated marketplace script from {} (version: {})", origin.market, origin.version)),
        }))
    }

    /// Imports one signed marketplace ToolPkg as a locally authenticated package archive.
    #[allow(non_snake_case)]
    pub fn addMarketToolPkgFileFromExternalStorage(
        &mut self,
        filePath: &str,
        expectedMarketAssetSha256: &str,
    ) -> impl Future<Output = String> + 'static {
        self.importMarketArtifact(filePath.to_owned(), expectedMarketAssetSha256.to_owned(), true)
    }

    /// Commits only the exact signed archive whose declarations were prepared asynchronously.
    async fn addMarketToolPkgFileFromExternalStorageInternal(
        &mut self, filePath: &str, expectedMarketAssetSha256: &str, prepared: &PreparedToolPkgImport,
    ) -> String {
        let source = match self.resolveImportFile(filePath) {
            Ok(source) => source,
            Err(error) => return self.recordAndReturnPackageError(filePath, "market_import_failed", &error, "market_toolpkg"),
        };
        let filePath = source.to_string_lossy();
        let filePath = filePath.as_ref();
        let normalizedAssetSha256 = expectedMarketAssetSha256.trim().to_ascii_lowercase();
        let verified: Result<ToolPkgConfigScope, String> = async {
            if sha256Hex(&self.filesystem.readFileBytes(filePath)?) != normalizedAssetSha256 {
                return Err("Market ToolPkg archive changed during registration".into());
            }
            if prepared.loaded.containerRuntime.sourceType != ToolPkgSourceType::MARKET {
                return Err("Market ToolPkg archive is missing marketplace authentication".into());
            }
            let scope = self.importedToolPkgScope(prepared.archive.preview()).await?;
            if scope != prepared.scope { return Err("ToolPkg installation scope changed during registration".into()); }
            Ok(scope)
        }.await;
        let scope = match verified {
            Ok(scope) => scope,
            Err(error) => {
                return self.recordAndReturnPackageError(
                    filePath,
                    "market_import_failed",
                    &error,
                    "market_toolpkg",
                )
            }
        };
        let packagesDir = self.storePaths.runtime_storage_path(
            &ExtensionStore::root("package", scope.as_str()).expect("Validated package scope"),
        );
        if let Err(error) = self
            .filesystem
            .makeDirectory(&vfsPathString(&packagesDir), true)
        {
            return self.recordAndReturnPackageError(
                filePath,
                "market_import_failed",
                &error.to_string(),
                "market_toolpkg",
            );
        }
        let stagingFile =
            packagesDir.join(format!(".market-install-{normalizedAssetSha256}.toolpkg"));
        let mut destinationFile = packagesDir.join(format!(
            "{MARKET_TOOLPKG_FILE_PREFIX}{normalizedAssetSha256}.toolpkg"
        ));
        let mut previousArchive: Option<Vec<u8>> = None;
        let mut previousDeclarations = None;
        let mut installed = false;
        let mut destinationStored = false;
        let outcome: Result<String, String> = async {
            self.filesystem
                .writeFileBytes(&vfsPathString(&stagingFile), prepared.archive.bytes())
                .map_err(|error| error.to_string())?;
            if !self.isInstalledMarketToolPkg(&stagingFile).await? {
                return Err("ToolPkg market installation authentication failed".to_string());
            }
            let (preview, previewIssues) =
                prepared.atPath(self.filesystem.as_ref(), &stagingFile, scope)?;
            appendUniqueToolPkgLoadIssues(Arc::make_mut(&mut self.manualToolPkgLoadIssues), &previewIssues);
            let packageName = preview.containerPackage.name.clone();
            if !self.canImportToolPkg(&preview).await? {
                return Err(duplicate_package_error(&packageName));
            }
            if let Some(existing) = self.marketToolPkgUpdateRuntime(&preview).await? {
                destinationFile = PathBuf::from(&existing.sourcePath);
                previousArchive = Some(self.filesystem.readFileBytes(&existing.sourcePath)
                    .map_err(|error| error.to_string())?);
                previousDeclarations = Some(self.loadedToolPkgSnapshot(&existing)?);
            }
            let destinationExists = matches!(
                self.filesystem.fileExists(&vfsPathString(&destinationFile)),
                Ok(info) if info.exists
            );
            if destinationExists {
                self.filesystem
                    .deleteFile(&vfsPathString(&destinationFile), false)
                    .map_err(|error| error.to_string())?;
            }
            self.filesystem
                .moveFile(&vfsPathString(&stagingFile), &vfsPathString(&destinationFile))
                .map_err(|error| error.to_string())?;
            destinationStored = true;
            let (loaded, loadedIssues) =
                prepared.atPath(self.filesystem.as_ref(), &destinationFile, scope)?;
            appendUniqueToolPkgLoadIssues(Arc::make_mut(&mut self.manualToolPkgLoadIssues), &loadedIssues);
            if !self.registerImportedToolPkg(loaded).await? {
                return Err(format!(
                    "Failed to register toolpkg '{}' due to naming conflict",
                    packageName
                ));
            }
            installed = true;
            Ok(format!("Successfully imported toolpkg: {packageName}"))
        }.await;
        let stagingExists = matches!(
            self.filesystem.fileExists(&vfsPathString(&stagingFile)),
            Ok(info) if info.exists
        );
        if stagingExists {
            let _ = self
                .filesystem
                .deleteFile(&vfsPathString(&stagingFile), false);
        }
        let destinationExists = matches!(
            self.filesystem.fileExists(&vfsPathString(&destinationFile)),
            Ok(info) if info.exists
        );
        if !installed {
            if let Some(previous) = previousArchive {
                if let Err(error) = self.filesystem.writeFileBytes(&vfsPathString(&destinationFile), &previous) {
                    return self.recordAndReturnPackageError(filePath, "market_import_failed",
                        &format!("Market update failed ({outcome:?}); restoring the previous archive failed: {error}"),
                        "market_toolpkg");
                }
                Arc::make_mut(&mut self.externalPackageScanCache).remove(&vfsPathString(&destinationFile));
                if let Some(previous) = previousDeclarations {
                    if let Err(error) = self.publishImportedToolPkg(previous) {
                        return self.recordAndReturnPackageError(filePath, "market_import_failed",
                            &format!("Market update failed ({outcome:?}); restoring previous declarations failed: {error}"), "market_toolpkg");
                    }
                }
            } else if destinationStored && destinationExists {
                let _ = self.filesystem.deleteFile(&vfsPathString(&destinationFile), false);
            }
        }
        match outcome {
            Ok(message) => message,
            Err(error) => self.recordAndReturnPackageError(
                filePath,
                "market_import_failed",
                &format!("Error installing market ToolPkg: {error}"),
                "market_toolpkg",
            ),
        }
    }

    #[allow(non_snake_case)]
    /// Persists the complete enabled package name list.
    pub fn setEnabledPackageNames(
        &mut self,
        packageNames: &[String],
    ) -> impl Future<Output = Result<(), PreferencesDataStoreError>> + 'static {
        let packageNames = packageNames.to_vec();
        let manager = self.toolHandler.getOrCreatePackageManager();
        async move {
            Self::editAsync(&manager, |owner| Box::pin(async move {
                owner.saveEnabledPackageNames(&packageNames).await
            })).await?;
            Self::reloadRegistry(manager).await.map_err(PreferencesDataStoreError::Message)
        }
    }

    #[allow(non_snake_case)]
    /// Registers or replaces an MCP server package definition.
    pub fn setAvailableServerPackage(&mut self, serverName: String, serverConfig: MCPServerConfig) {
        self.mcpManager.registerServer(serverName, serverConfig);
    }

    #[allow(non_snake_case)]
    /// Stores cached MCP tool descriptions for a server package.
    pub fn setCachedMcpTools(&mut self, serverName: String, tools: Vec<CachedMcpToolInfo>) {
        Arc::make_mut(&mut self.cachedMcpTools).insert(serverName, tools);
    }

    #[allow(non_snake_case)]
    /// Returns the main script for an enabled ToolPkg container.
    pub fn getToolPkgMainScriptInternal(&self, containerPackageName: &str) -> Option<String> {
        let normalizedContainerPackageName = self.normalizePackageName(containerPackageName);
        self.toolPkgManager().getToolPkgMainScriptInternal(
            &normalizedContainerPackageName,
            &self.enabledPackageNamesFromScopes().into_iter().collect::<Vec<_>>(),
        )
    }

    /// Reads the registered main script directly for synchronous package consumers.
    #[allow(non_snake_case)]
    pub fn getRegisteredToolPkgMainScript(&self, containerPackageName: &str) -> Option<String> {
        let normalizedContainerPackageName = self.normalizePackageName(containerPackageName);
        self.toolPkgManager()
            .getRegisteredToolPkgMainScript(&normalizedContainerPackageName)
    }

    /// Captures a main-script read that shares the revision cache and performs no I/O until polled.
    pub(crate) fn mainScript(
        &self,
        runtime: ToolPkgContainerRuntime,
    ) -> impl Future<Output = Result<String, String>> + 'static {
        let reader = self.resourceReader();
        async move { reader.mainScript(&runtime).await }
    }

    /// Reads a resource for synchronous SDK host operations.
    pub(crate) fn readToolPkgResourceBytes(
        &self,
        runtime: &ToolPkgContainerRuntime,
        resourcePath: &str,
    ) -> Option<Vec<u8>> {
        self.resourceReader()
            .readToolPkgResourceBytes(runtime, resourcePath)
    }

    #[allow(non_snake_case)]
    /// Reads a text resource from a ToolPkg container or subpackage.
    pub fn readToolPkgTextResource(
        &self,
        packageNameOrSubpackageId: &str,
        resourcePath: &str,
        preferEnabledContainer: bool,
    ) -> Option<String> {
        let normalizedPackageName = self.normalizePackageName(packageNameOrSubpackageId);
        ToolPkgPackageService::new(self).readToolPkgTextResource(
            &normalizedPackageName,
            resourcePath,
            preferEnabledContainer,
        )
    }

    #[allow(non_snake_case)]
    /// Loads a declared module while preserving enabled-container ownership checks.
    pub fn loadToolPkgWasmModule(&self, target: &str, moduleId: &str) -> Result<operit_plugin_sdk::javascript::JsToolPkgWasmModule, String> {
        ToolPkgPackageService::new(self).loadToolPkgWasmModule(target, moduleId, true)
    }

    /// Calls one declared ToolPkg WASM export.
    pub fn callToolPkgWasm(
        &self,
        request: JsToolPkgWasmRequest,
        preferEnabledContainer: bool,
    ) -> Result<JsToolPkgWasmResult, String> {
        let bytes = ToolPkgPackageService::new(self).readToolPkgWasmModuleBytes(
            &request.package_target,
            &request.module_id,
            &request.export_name,
            preferEnabledContainer,
        )?;
        operit_plugin_sdk::toolpkg::ToolPkgWasmRuntime::callWasmExport(
            &bytes,
            &request.export_name,
            &request.args,
        )
    }

    #[allow(non_snake_case)]
    /// Copies a ToolPkg resource selected by subpackage id to a file.
    pub fn copyToolPkgResourceToFileBySubpackageId(
        &self,
        subpackageId: &str,
        resourceKey: &str,
        destinationFile: &Path,
        preferEnabledContainer: bool,
    ) -> bool {
        ToolPkgPackageService::new(self).copyToolPkgResourceToFileBySubpackageId(
            subpackageId,
            resourceKey,
            destinationFile,
            preferEnabledContainer,
        )
    }

    #[allow(non_snake_case)]
    /// Copies a ToolPkg resource from a container to a file.
    pub fn copyToolPkgResourceToFile(
        &self,
        containerPackageName: &str,
        resourceKey: &str,
        destinationFile: &Path,
    ) -> bool {
        ToolPkgPackageService::new(self).copyToolPkgResourceToFile(
            containerPackageName,
            resourceKey,
            destinationFile,
        )
    }

    #[allow(non_snake_case)]
    /// Returns the output file name declared for a ToolPkg resource.
    pub fn getToolPkgResourceOutputFileName(
        &self,
        packageNameOrSubpackageId: &str,
        resourceKey: &str,
        preferEnabledContainer: bool,
    ) -> Option<String> {
        ToolPkgPackageService::new(self).getToolPkgResourceOutputFileName(
            packageNameOrSubpackageId,
            resourceKey,
            preferEnabledContainer,
        )
    }

    #[allow(non_snake_case)]
    /// Returns Compose DSL script text selected through a ToolPkg subpackage id.
    pub fn getToolPkgComposeDslScriptBySubpackageId(
        &self,
        subpackageId: &str,
        uiModuleId: Option<&str>,
        preferEnabledContainer: bool,
    ) -> Option<String> {
        let normalizedSubpackageId = self.normalizePackageName(subpackageId);
        ToolPkgPackageService::new(self).getToolPkgComposeDslScriptBySubpackageId(
            &normalizedSubpackageId,
            uiModuleId,
            preferEnabledContainer,
        )
    }

    #[allow(non_snake_case)]
    /// Returns Compose DSL script text for a ToolPkg UI module.
    pub fn getToolPkgComposeDslScript(
        &self,
        containerPackageName: &str,
        uiModuleId: Option<&str>,
    ) -> impl Future<Output = Option<String>> + 'static {
        let source = ToolPkgPackageService::new(self)
            .prepareToolPkgComposeDslScript(containerPackageName, uiModuleId);
        let reader = self.resourceReader();
        async move { source?.read(|runtime, screen| reader.readToolPkgResourceBytes(runtime, screen)) }
    }

    #[allow(non_snake_case)]
    /// Returns the Compose DSL screen path for a ToolPkg UI module.
    pub fn getToolPkgComposeDslScreenPath(
        &self,
        containerPackageName: &str,
        uiModuleId: Option<&str>,
    ) -> Option<String> {
        let normalizedContainerPackageName = self.normalizePackageName(containerPackageName);
        ToolPkgPackageService::new(self)
            .getToolPkgComposeDslScreenPath(&normalizedContainerPackageName, uiModuleId)
    }

    #[allow(non_snake_case)]
    /// Executes one before hook with an explicit caller-owned completion deadline.
    #[allow(non_snake_case)]
    pub fn runToolPkgMainHookWithTimeoutMillis(
        &self,
        containerPackageName: &str,
        functionName: &str,
        event: &str,
        eventName: Option<&str>,
        pluginId: Option<&str>,
        inlineFunctionSource: Option<&str>,
        eventPayload: serde_json::Value,
        executionContextKey: Option<&str>,
        runtimeKind: Option<&str>,
        onIntermediateResult: Option<std::sync::Arc<dyn Fn(String) + Send + Sync>>,
        timeoutMillis: u64,
    ) -> operit_plugin_sdk::javascript::JsExecutionCompletion<Result<Option<String>, String>> {
        self.runToolPkgMainHookWithDeadline(
            containerPackageName,
            functionName,
            event,
            eventName,
            pluginId,
            inlineFunctionSource,
            eventPayload,
            executionContextKey,
            runtimeKind,
            onIntermediateResult,
            Some(timeoutMillis),
        )
    }

    /// Reports the exact timed-out before hook through the active frontend and returned error.
    #[allow(non_snake_case)]
    pub fn reportToolPkgHookTimeout(&self, packageName: &str, hookId: &str, event: &str) -> String {
        notifyToolPkgHookTimeout(&self.context, packageName, hookId, event)
    }

    /// Runs a main hook exported by a ToolPkg container.
    pub fn runToolPkgMainHook(
        &self,
        containerPackageName: &str,
        functionName: &str,
        event: &str,
        eventName: Option<&str>,
        pluginId: Option<&str>,
        inlineFunctionSource: Option<&str>,
        eventPayload: serde_json::Value,
        executionContextKey: Option<&str>,
        runtimeKind: Option<&str>,
        onIntermediateResult: Option<std::sync::Arc<dyn Fn(String) + Send + Sync>>,
    ) -> operit_plugin_sdk::javascript::JsExecutionCompletion<Result<Option<String>, String>> {
        self.runToolPkgMainHookWithDeadline(
            containerPackageName,
            functionName,
            event,
            eventName,
            pluginId,
            inlineFunctionSource,
            eventPayload,
            executionContextKey,
            runtimeKind,
            onIntermediateResult,
            None,
        )
    }

    #[allow(non_snake_case)]
    /// Runs a main hook exported by a ToolPkg container with one explicit millisecond timeout.
    fn runToolPkgMainHookWithDeadline(
        &self,
        containerPackageName: &str,
        functionName: &str,
        event: &str,
        eventName: Option<&str>,
        pluginId: Option<&str>,
        inlineFunctionSource: Option<&str>,
        eventPayload: serde_json::Value,
        executionContextKey: Option<&str>,
        runtimeKind: Option<&str>,
        onIntermediateResult: Option<std::sync::Arc<dyn Fn(String) + Send + Sync>>,
        timeoutMillis: Option<u64>,
    ) -> operit_plugin_sdk::javascript::JsExecutionCompletion<Result<Option<String>, String>> {
        let startedAt = currentTimeMillis();
        let packageName = self.normalizePackageName(containerPackageName);
        let timedFunction = functionName.to_string();
        let timedEvent = eventName.unwrap_or(event).to_string();
        let pending = self.toolPkgManager().dispatchToolPkgHook(
            &self.enabledPackageNamesFromScopes().into_iter().collect::<Vec<_>>(),
            ToolPkgHookInvocation {
                containerPackageName: packageName.clone(),
                functionName: functionName.to_string(),
                event: event.to_string(),
                eventName: eventName.map(str::to_string),
                pluginId: pluginId.map(str::to_string),
                inlineFunctionSource: inlineFunctionSource.map(str::to_string),
                eventPayload,
                executionContextKey: executionContextKey.map(str::to_string),
                runtimeKind: runtimeKind.map(str::to_string),
                envOverrides: BTreeMap::new(),
                timestampMs: operit_host_api::TimeUtils::currentTimeMillis(),
                timeoutMillis,
                dispatchIntermediateOnMain: true,
                onIntermediateResult,
            },
        );
        let preparedAt = currentTimeMillis();
        let manager = self.clone();
        let hookId = pluginId.map(str::to_owned);
        Box::pin(async move {
            let result = pending.await;
            let completedAt = currentTimeMillis();
            AppLogger::v_with_level(
                "ToolPkgTiming",
                &format!(
                    "kind=hook package={} function={} stage={} prepareMs={} executeMs={} totalMs={} success={}",
                    packageName, timedFunction, timedEvent,
                    preparedAt.saturating_sub(startedAt), completedAt.saturating_sub(preparedAt),
                    completedAt.saturating_sub(startedAt), result.is_ok(),
                ),
                operit_util::AppLogger::VERBOSE_LEVEL_3,
            );
            match result {
                Ok(value) => Ok(value),
                Err(error)
                    if error.kind
                        == operit_plugin_sdk::execution_result::JsExecutionErrorKind::Timeout =>
                {
                    Err(manager.reportToolPkgHookTimeout(
                        &packageName,
                        &hookId.ok_or_else(|| {
                            format!(
                                "Timed before hook {packageName}:{timedFunction} has no Hook ID"
                            )
                        })?,
                        &timedEvent,
                    ))
                }
                Err(error) => Err(error.to_string()),
            }
        })
    }

    /// Performs MCP discovery before entering the package registry writer.
    pub async fn prepareMcpPackage(
        manager: &Arc<arc_swap::ArcSwap<Self>>,
        packageName: &str,
    ) -> Result<(), String> {
        let context = {
            let guard = manager.load_full();
            let Ok(record) = guard.extensionStore().record("mcp", packageName).await else {
                return Ok(());
            };
            if MCPLocalServer::serverConfigFromRecord(&record)?.disabled {
                return Err(format!("MCP server is disabled: {packageName}"));
            }
            guard.context.as_ref().clone()
        };
        let bridge = crate::tools::mcp_runtime::plugins::MCPBridge::MCPBridge::getInstance(&context);
        if bridge.getServiceInfo(packageName).is_some_and(|info| info.ready) { return Ok(()); }
        let mut error = String::new();
        let started = crate::tools::mcp_runtime::plugins::MCPStarter::MCPStarter::new(context)
            .startPlugin(packageName, |status| {
                if let crate::tools::mcp_runtime::plugins::MCPStarter::StartStatus::Error(message) = status { error = message; }
            }).await;
        if started { Ok(()) } else { Err(error) }
    }

    #[allow(non_snake_case)]
    /// Activates an MCP server package and returns its system prompt contribution.
    pub fn useMCPServer(&self, serverName: &str) -> impl Future<Output = String> + 'static {
        let manager = self.toolHandler.getOrCreatePackageManager();
        let serverName = serverName.to_owned();
        async move {
            Self::editAsync(&manager, |owner| {
                Box::pin(async move { owner.useMCPServerInternal(&serverName).await })
            })
            .await
        }
    }

    /// Registers the MCP tools and activates the server package.
    async fn useMCPServerInternal(&mut self, serverName: &str) -> String {
        if !self.isRegisteredMCPServer(serverName).await {
            return format!(
                "MCP server '{}' does not exist or is not registered.",
                serverName
            );
        }
        let Some(serverConfig) = self
            .mcpManager
            .getRegisteredServers()
            .get(serverName)
            .cloned()
        else {
            return format!("Cannot get MCP server configuration: {}", serverName);
        };
        let tools = crate::tools::mcp_runtime::plugins::MCPBridgeClient::MCPBridgeClient::new(
            self.context.as_ref().clone(),
            serverConfig.name.clone(),
        )
        .getTools();
        let mcpLoadResult = MCPPackage::fromToolMetadata(serverConfig, tools);
        let Some(mcpPackage) = mcpLoadResult.mcpPackage else {
            return mcpLoadResult
                .errorMessage
                .map(|message| {
                    format!("Cannot connect to MCP server '{}': {}", serverName, message)
                })
                .unwrap_or_else(|| format!("Cannot connect to MCP server: {}", serverName));
        };
        let toolPackage = mcpPackage.toToolPackage();
        self.pluginPackageManager
            .registerPackage(toolPackage.clone());
        self.activatePackage(serverName);
        self.generateMCPSystemPrompt(&toolPackage, serverName)
    }

    #[allow(non_snake_case)]
    /// Resolves persisted identity directly without scanning or initializing every MCP server.
    async fn isRegisteredMCPServer(&self, serverName: &str) -> bool {
        self.extensionStore().record("mcp", serverName).await.is_ok()
    }

    #[allow(non_snake_case)]
    pub(crate) fn normalizePackageName(&self, packageName: &str) -> String {
        packageName.trim().to_string()
    }

    #[allow(non_snake_case)]
    fn normalizeEnabledPackageNames(&self, packageNames: &[String]) -> Vec<String> {
        let mut normalized = BTreeSet::new();
        for original in packageNames {
            let canonical = self.normalizePackageName(original);
            if !canonical.trim().is_empty() {
                normalized.insert(canonical);
            }
        }
        normalized.into_iter().collect()
    }

    /// Reads a name list without copying installation records or unrelated settings.
    fn packageNamesFromScopes(&self, scopes: &BTreeMap<String, ExtensionRecord>, key: &str) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        for record in scopes.values().filter(|record| self.availablePackages().contains_key(&record.id)) {
            let values: Vec<&str> = serde::Deserialize::deserialize(&record.settings[key])
                .expect("Registered package names must have the declared schema");
            names.extend(values.into_iter().map(str::trim).filter(|name| !name.is_empty()).map(str::to_owned));
        }
        names
    }

    /// Applies persisted child overrides to the declared defaults from the same catalog.
    fn subpackageStatesFromScopes(
        &self,
        scopes: &BTreeMap<String, ExtensionRecord>,
        subpackages: &BTreeMap<String, ToolPkgSubpackageRuntime>,
    ) -> BTreeMap<String, bool> {
        let mut states: BTreeMap<_, _> = subpackages.iter()
            .map(|(name, child)| (name.clone(), child.enabledByDefault)).collect();
        for record in scopes.values().filter(|record| self.availablePackages().contains_key(&record.id)) {
            let values: BTreeMap<&str, bool> = serde::Deserialize::deserialize(&record.settings["subpackageStates"])
                .expect("Registered package flags must have the declared schema");
            for (name, enabled) in values {
                let name = name.trim();
                if !name.is_empty() { states.insert(name.to_owned(), enabled); }
            }
        }
        states
    }

    #[allow(non_snake_case)]
    /// Writes subpackage flags with their parent container's ownership.
    pub(crate) async fn saveToolPkgSubpackageStates(
        &self,
        states: &BTreeMap<String, bool>,
    ) -> Result<(), PreferencesDataStoreError> {
        for mut record in self.scopeRecords() {
            let members: Vec<String> = serde_json::from_value(record.settings["members"].clone())?;
            record.settings["subpackageStates"] = serde_json::to_value(
                states
                    .iter()
                    .filter(|(name, _)| members.iter().any(|member| member == *name))
                    .map(|(name, enabled)| (name.clone(), *enabled))
                    .collect::<BTreeMap<_, _>>(),
            )?;
            self.writeScopeSettings(&record.id, record.settings).await
                .map_err(PreferencesDataStoreError::Message)?;
        }
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Writes independently owned package flags without replacing another scope's state.
    pub(crate) async fn saveEnabledPackageNames(
        &self,
        names: &[String],
    ) -> Result<(), PreferencesDataStoreError> {
        let subpackages = self.toolPkgSubpackageByPackageNameInternal();
        let names: Vec<_> = self.normalizeEnabledPackageNames(names).into_iter()
            .filter(|name| !subpackages.contains_key(name)).collect();
        for mut record in self.scopeRecords() {
            let members: Vec<String> = serde_json::from_value(record.settings["members"].clone())?;
            record.settings["enabledNames"] = serde_json::to_value(
                names
                    .iter()
                    .filter(|name| members.iter().any(|member| member == *name))
                    .cloned()
                    .collect::<Vec<_>>(),
            )?;
            self.writeScopeSettings(&record.id, record.settings).await
                .map_err(PreferencesDataStoreError::Message)?;
        }
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Writes independently owned package flags without replacing another scope's state.
    async fn saveDisabledPackageNames(&self, names: &[String]) -> Result<(), PreferencesDataStoreError> {
        let names = self.normalizeEnabledPackageNames(names);
        for mut record in self.scopeRecords() {
            let members: Vec<String> = serde_json::from_value(record.settings["members"].clone())?;
            record.settings["disabledNames"] = serde_json::to_value(
                names
                    .iter()
                    .filter(|name| members.iter().any(|member| member == *name))
                    .cloned()
                    .collect::<Vec<_>>(),
            )?;
            self.writeScopeSettings(&record.id, record.settings).await
                .map_err(PreferencesDataStoreError::Message)?;
        }
        Ok(())
    }

    #[allow(non_snake_case)]
    pub(crate) async fn removeFromDisabledPackages(
        &self,
        packageName: &str,
    ) -> Result<(), PreferencesDataStoreError> {
        let normalizedPackageName = self.normalizePackageName(packageName);
        let mut disabledPackageNames =
            self.packageNamesFromScopes(&self.scopeState.0.load(), "disabledNames");
        if disabledPackageNames.remove(&normalizedPackageName) {
            let names = disabledPackageNames.into_iter().collect::<Vec<_>>();
            self.saveDisabledPackageNames(&names).await?;
        }
        Ok(())
    }

    /// Retains explicit disablement for built-in identities and their custom implementations.
    #[allow(non_snake_case)]
    pub(crate) async fn addToDisabledIfDefaultEnabled(
        &self,
        packageName: &str,
    ) -> Result<(), PreferencesDataStoreError> {
        let normalizedPackageName = self.normalizePackageName(packageName);
        let Some(toolPackage) = self.availablePackages().get(&normalizedPackageName) else {
            return Ok(());
        };
        if !(toolPackage.is_built_in && toolPackage.enabled_by_default)
            && self.customizablePackage(&normalizedPackageName).await
                .map_err(PreferencesDataStoreError::Message)?.is_none()
        {
            return Ok(());
        }
        let mut disabledPackageNames =
            self.packageNamesFromScopes(&self.scopeState.0.load(), "disabledNames");
        if disabledPackageNames.insert(normalizedPackageName) {
            let names = disabledPackageNames.into_iter().collect::<Vec<_>>();
            self.saveDisabledPackageNames(&names).await?;
        }
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Resolves the exact installed source, including HJSON, TS and ToolPkg archives.
    async fn findPackageFile(&self, packageName: &str) -> Option<PathBuf> {
        let record = self.extensionStore()
            .record("package", &self.normalizePackageName(packageName)).await
            .ok()?;
        if record.sourceName.is_empty() {
            return None;
        }
        let root = ExtensionStore::root("package", &record.scope).ok()?;
        Some(
            self.storePaths
                .runtime_storage_path(&root)
                .join(record.sourceName),
        )
    }

    #[allow(non_snake_case)]
    fn generatePackageSystemPrompt(&self, toolPackage: &ToolPackage) -> String {
        let mut prompt = String::new();
        prompt.push_str(&format!("Using package: {}\n", toolPackage.name));
        prompt.push_str(&format!("Use Time: {}\n", currentLocalDateTime()));
        prompt.push_str(&format!(
            "Description: {}\n\n",
            toolPackage.description.resolve(false)
        ));
        prompt.push_str("Available tools in this package:\n");

        for tool in &toolPackage.tools {
            if tool.advice {
                prompt.push_str(&format!(
                    "- (advice): {}\n",
                    tool.description.resolve(false)
                ));
            } else {
                prompt.push_str(&format!(
                    "- {}:{}: {}\n",
                    toolPackage.name,
                    tool.name,
                    tool.description.resolve(false)
                ));
            }
            if !tool.parameters.is_empty() {
                prompt.push_str("  Parameters:\n");
                for parameter in &tool.parameters {
                    let requiredText = if parameter.required {
                        "(required)"
                    } else {
                        "(optional)"
                    };
                    prompt.push_str(&format!(
                        "  - {} {}: {}\n",
                        parameter.name,
                        requiredText,
                        parameter.description.resolve(false)
                    ));
                }
            }
            prompt.push('\n');
        }

        prompt
    }

    /// Loads one JavaScript package and preserves the parser error for the UI.
    #[allow(non_snake_case)]
    fn loadPackageFromJsFileResult(&self, file: &Path) -> Result<ToolPackage, String> {
        let filesystem = self.filesystem.clone();
        JsPackageLoader::load_from_file(filesystem.as_ref(), &file.to_string_lossy())
            .map_err(|error| error.to_string())
    }

    /// Resolves installed archive scope from its exact host-backed package directory.
    #[allow(non_snake_case)]
    fn installedPackageConfigScope(&self, path: &Path) -> Result<ToolPkgConfigScope, String> {
        self.registryScanner().installedPackageConfigScope(path)
    }

    /// Captures authenticated archive bytes before awaiting package-owned JavaScript outside the registry lock.
    async fn prepareToolPkgImport(
        &self, filePath: &str, expectedSha256: Option<&str>,
    ) -> Result<Option<PreparedToolPkgImport>, String> {
        let source = self.resolveImportFile(filePath)?;
        let sourcePath = vfsPathString(&source);
        let downloaded = self.filesystem.readFileBytes(&sourcePath)?;
        if let Some(expected) = expectedSha256 {
            let expected = expected.trim().to_ascii_lowercase();
            if !isSha256Hex(&expected) { return Err("Market artifact SHA-256 is invalid".into()); }
            if sha256Hex(&downloaded) != expected { return Err("Market artifact SHA-256 mismatch".into()); }
        }
        if !hasToolPkgExtension(&sourcePath) { return Ok(None); }
        let market = expectedSha256.is_some() && ToolPkgProtection::isMarketArchive(&downloaded);
        let bytes = if market {
            let raw = ToolPkgProtection::unwrapMarketArchive(&downloaded)?;
            ToolPkgProtection::validateMarketToolPkgArchive(&raw)?;
            ToolPkgProtection::attachMarketInstallSeal(&raw, &marketToolPkgInstallationId(&self.dataStore).await?)?
        } else { downloaded };
        let archive = Arc::new(IndexedToolPkg::open(bytes.into())?);
        let preview = archive.preview();
        if expectedSha256.is_none() { self.localToolPkgUpdateTarget(preview).await?; }
        let scope = self.importedToolPkgScope(preview).await?;
        if preview.manifest.installationScope.is_some_and(|required| required != scope) {
            return Err(format!("ToolPkg installation scope differs from {}", scope.as_str()));
        }
        let executor = self.registryScanner().registrationExecutor;
        let issues = RefCell::new(Vec::new());
        let sourceType = if market { ToolPkgSourceType::MARKET } else { ToolPkgSourceType::EXTERNAL };
        archive.catalog(sourceType.clone(), &sourcePath, false)?;
        let loaded = archive.load(
            sourceType, &sourcePath, false, scope, executor.as_ref(), archive.clone(),
            |packageName, error| issues.borrow_mut().push(newToolPkgLoadIssue(
                sourcePath.clone(), nonEmptyString(packageName), packageName.into(),
                "toolpkg_registration", error.into(), packageLoadIssueKind(&sourcePath, true, market),
            )),
        ).await?;
        Ok(Some(PreparedToolPkgImport { archive, scope, loaded, issues: issues.into_inner() }))
    }

    /// Selects the published execution state for one registered package.
    #[allow(non_snake_case)]
    fn selectToolPackageState(&mut self, toolPackage: &ToolPackage) -> ToolPackage {
        self.pluginPackageManager
            .selectPackageState(&toolPackage.name)
            .expect("registered package must exist while selecting package state")
    }

    #[allow(non_snake_case)]
    fn generateMCPSystemPrompt(&self, toolPackage: &ToolPackage, serverName: &str) -> String {
        let mut prompt = String::new();
        prompt.push_str(&format!("Using MCP server: {}\n", serverName));
        prompt.push_str(&format!("Time: {}\n", currentLocalDateTime()));
        prompt.push_str(&format!(
            "Description: {}\n\n",
            toolPackage.description.resolve(false)
        ));
        prompt.push_str("Available tools:\n");

        for tool in &toolPackage.tools {
            prompt.push_str(&format!(
                "- {}:{}: {}\n",
                serverName,
                tool.name,
                tool.description.resolve(false)
            ));
            if !tool.parameters.is_empty() {
                prompt.push_str("  Parameters:\n");
                for parameter in &tool.parameters {
                    let requiredText = if parameter.required {
                        "(required)"
                    } else {
                        "(optional)"
                    };
                    prompt.push_str(&format!(
                        "  - {} {}: {}\n",
                        parameter.name,
                        requiredText,
                        parameter.description.resolve(false)
                    ));
                }
            }
            prompt.push('\n');
        }

        prompt
    }
}

impl ToolPkgPackageHost for RuntimePackageManager {
    /// Ensures package state is initialized before an SDK ToolPkg query.
    #[allow(non_snake_case)]
    fn ensureInitialized(&self) {
        RuntimePackageManager::ensureInitialized(self);
    }

    /// Normalizes one package name using RuntimePackageManager rules.
    #[allow(non_snake_case)]
    fn normalizePackageName(&self, packageName: &str) -> String {
        RuntimePackageManager::normalizePackageName(self, packageName)
    }

    /// Returns registered ToolPkg container runtimes.
    #[allow(non_snake_case)]
    fn toolPkgContainersInternal(&self) -> BTreeMap<String, ToolPkgContainerRuntime> {
        RuntimePackageManager::toolPkgContainersInternal(self)
    }

    /// Resolves one container without copying the complete catalog.
    #[allow(non_snake_case)]
    fn getToolPkgContainerRuntime(&self, packageName: &str) -> Option<ToolPkgContainerRuntime> {
        RuntimePackageManager::getToolPkgContainerRuntime(self, packageName)
    }

    /// Returns registered ToolPkg subpackage runtimes.
    #[allow(non_snake_case)]
    fn toolPkgSubpackageByPackageNameInternal(&self) -> BTreeMap<String, ToolPkgSubpackageRuntime> {
        RuntimePackageManager::toolPkgSubpackageByPackageNameInternal(self)
    }

    /// Resolves one ToolPkg subpackage runtime.
    #[allow(non_snake_case)]
    fn resolveToolPkgSubpackageRuntimeInternal(
        &self,
        packageName: &str,
    ) -> Option<ToolPkgSubpackageRuntime> {
        RuntimePackageManager::resolveToolPkgSubpackageRuntimeInternal(self, packageName)
    }

    /// Returns enabled package names as a set.
    #[allow(non_snake_case)]
    fn getEnabledPackageNameSetInternal(&self) -> BTreeSet<String> {
        RuntimePackageManager::getEnabledPackageNameSetInternal(self)
    }

    /// Returns persisted ToolPkg subpackage states.
    #[allow(non_snake_case)]
    fn getToolPkgSubpackageStatesInternal(&self) -> BTreeMap<String, bool> {
        RuntimePackageManager::getToolPkgSubpackageStatesInternal(self)
    }

    /// Returns the filesystem host owned by this package manager context.
    #[allow(non_snake_case)]
    fn filesystem(&self) -> Arc<VisualFileSystem> {
        self.filesystem.clone()
    }

    /// Persists ToolPkg subpackage states for SDK state changes.
    #[allow(non_snake_case)]
    fn saveToolPkgSubpackageStates<'a>(
        &'a self, states: &'a BTreeMap<String, bool>,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'a>> {
        Box::pin(async move {
            RuntimePackageManager::saveToolPkgSubpackageStates(self, states)
                .await.map_err(|error| error.to_string())
        })
    }

    /// Returns whether one package is enabled.
    #[allow(non_snake_case)]
    fn isPackageEnabled(&self, packageName: &str) -> bool {
        let name = self.normalizePackageName(packageName);
        let requested = self.enabledPackageNamesFromScopes().into_iter().collect::<Vec<_>>();
        self.isPackageEnabledIn(&name, &requested)
    }

    /// Resolves one ToolPkg resource to a cached host file.
    #[allow(non_snake_case)]
    fn resolveToolPkgResourceFile(
        &self,
        runtime: &ToolPkgContainerRuntime,
        resourcePath: &str,
    ) -> Option<PathBuf> {
        RuntimePackageManager::resolveToolPkgResourceFile(self, runtime, resourcePath)
    }

    /// Exports one ToolPkg resource to a host file.
    #[allow(non_snake_case)]
    fn exportToolPkgResource(
        &self,
        runtime: &ToolPkgContainerRuntime,
        resource: &ToolPkgResourceRuntime,
        destinationFile: &Path,
    ) -> bool {
        RuntimePackageManager::exportToolPkgResource(self, runtime, resource, destinationFile)
    }

    /// Reads one ToolPkg resource as bytes.
    #[allow(non_snake_case)]
    fn readToolPkgResourceBytes(
        &self,
        runtime: &ToolPkgContainerRuntime,
        resourcePath: &str,
    ) -> Option<Vec<u8>> {
        RuntimePackageManager::readToolPkgResourceBytes(self, runtime, resourcePath)
    }
}

#[allow(non_snake_case)]
fn bundledPluginAssetByName(
    runtimeSupport: &dyn ToolRuntimeSupport,
    assetName: &str,
) -> Option<&'static RuntimePluginAsset> {
    runtimeSupport
        .builtinPluginAssets()
        .iter()
        .chain(runtimeSupport.bundledExternalPluginAssets().iter())
        .find(|asset| asset.name == assetName)
}

#[allow(non_snake_case)]
fn bundledExternalPluginAssetByName(
    runtimeSupport: &dyn ToolRuntimeSupport,
    assetName: &str,
) -> Option<&'static RuntimePluginAsset> {
    runtimeSupport
        .bundledExternalPluginAssets()
        .iter()
        .chain(runtimeSupport.builtinPluginAssets().iter())
        .find(|asset| asset.name == assetName)
}

/// Reads catalog metadata from the manifest without loading resources or running registration.
#[allow(non_snake_case)]
fn bundledToolPkgCatalogCandidate(
    assetName: &str,
    bytes: &[u8],
) -> Result<BundledExternalPackageCandidate, String> {
    let manifest = ToolPkgArchiveParser::readToolPkgManifest(bytes)?;
    Ok(BundledExternalPackageCandidate {
        packageName: manifest.toolpkgId,
        displayName: manifest.displayName,
        description: manifest.description,
        author: manifest.author,
        packageKind: "toolpkg".into(),
        sourceFileName: packageSourceFileName(assetName),
        sourcePath: assetName.into(),
        isToolPkg: true,
        version: manifest.version,
        category: "ToolPkg".into(),
        toolCount: 0,
        subpackageCount: manifest.subpackages.len(),
        deprecated: manifest.deprecated,
        replacement: manifest.replacement,
        supportedPlatforms: manifest.supportedPlatforms.unwrap_or_default(),
        apiVersion: manifest.apiVersion,
        requiredInstallationScope: manifest.installationScope.map(|scope| scope.as_str().into()),
    })
}

/// Retains script bodies only for enabled standalone packages after reading their metadata.
#[allow(non_snake_case)]
fn scanStandalonePackageScript(
    script: &str,
    isBuiltIn: bool,
    activation: &PackageScanActivation,
) -> Result<ToolPackage, String> {
    let metadata = JsPackageLoader::extract_metadata(script);
    let mut package = ToolPackage {
        is_built_in: isBuiltIn,
        ..JsPackageLoader::parse_metadata(&metadata, "")?
    };
    if activation.isEnabled(&package) {
        for tool in package.tools.iter_mut().chain(package.states.iter_mut().flat_map(|state| &mut state.tools)) {
            tool.script = script.into();
        }
    }
    Ok(package)
}

#[allow(non_snake_case)]
fn buildBundledPluginAssetSignature(asset: &RuntimePluginAsset) -> String {
    format!("{}|{}|{}", asset.name, asset.source.len(), asset.sha256)
}

/// Formats one structured external package import result for text callers.
#[allow(non_snake_case)]
fn formatExternalPackageImportResult(result: &ExternalPackageImportResult) -> String {
    let mut message = format!(
        "Successfully imported package: {}\nStored at: {}",
        result.packageName, result.storedPath
    );
    if let Some(sourceNotice) = &result.sourceNotice {
        message.push('\n');
        message.push_str("Source notice: ");
        message.push_str(sourceNotice);
    }
    message
}

#[allow(non_snake_case)]
fn sha256Hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Returns whether text is one normalized lowercase SHA-256 hexadecimal digest.
fn isSha256Hex(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Encodes one local market installation identifier for the existing package preferences store.
fn encodeMarketToolPkgInstallationId(
    installationId: &[u8; ToolPkgProtection::MARKET_INSTALLATION_ID_SIZE],
) -> String {
    installationId
        .iter()
        .map(|value| format!("{value:02x}"))
        .collect()
}

/// Decodes one persisted local market installation identifier without accepting malformed values.
fn decodeMarketToolPkgInstallationId(
    encoded: &str,
) -> Result<[u8; ToolPkgProtection::MARKET_INSTALLATION_ID_SIZE], String> {
    if encoded.len() != ToolPkgProtection::MARKET_INSTALLATION_ID_SIZE * 2 {
        return Err("ToolPkg market installation identifier is invalid".to_string());
    }
    let mut installationId = [0u8; ToolPkgProtection::MARKET_INSTALLATION_ID_SIZE];
    for (index, target) in installationId.iter_mut().enumerate() {
        let offset = index * 2;
        *target = u8::from_str_radix(&encoded[offset..offset + 2], 16)
            .map_err(|_| "ToolPkg market installation identifier is invalid".to_string())?;
    }
    Ok(installationId)
}

#[allow(non_snake_case)]
fn javaStringHashCodeHex(value: &str) -> String {
    let mut hash = 0i32;
    for unit in value.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(i32::from(unit));
    }
    format!("{:x}", hash as u32)
}

/// Serializes a virtual package path with portable separators.
fn vfsPathString(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

#[allow(non_snake_case)]
fn isExternalPackageCandidateFile(path: &Path) -> bool {
    let Some(extension) = path.extension().and_then(|value| value.to_str()) else {
        return false;
    };
    let normalized = extension.to_ascii_lowercase();
    matches!(normalized.as_str(), "js" | "ts" | "hjson" | "toolpkg")
}

#[allow(non_snake_case)]
fn isPackageCandidateAssetName(assetName: &str) -> bool {
    let Some(extension) = Path::new(assetName)
        .extension()
        .and_then(|value| value.to_str())
    else {
        return false;
    };
    let normalized = extension.to_ascii_lowercase();
    matches!(normalized.as_str(), "js" | "ts" | "hjson" | "toolpkg")
}

#[allow(non_snake_case)]
fn packageSourceFileName(sourcePath: &str) -> String {
    Path::new(sourcePath)
        .file_name()
        .expect("package source path must have file name")
        .to_string_lossy()
        .to_string()
}

/// Builds conditional package capabilities from the active Host environment.
#[allow(non_snake_case)]
fn buildConditionCapabilitiesSnapshot(
    hostEnvironment: &HostEnvironmentDescriptor,
) -> BTreeMap<String, ConditionValue> {
    let platformName = match &hostEnvironment.platform {
        HostPlatform::Android => "android",
        HostPlatform::Ohos => "ohos",
        HostPlatform::Windows => "windows",
        HostPlatform::Linux => "linux",
        HostPlatform::Macos => "macos",
        HostPlatform::Ios => "ios",
        HostPlatform::Web => "web",
        HostPlatform::Esp32 => "esp32",
        HostPlatform::Other => "other",
    };
    BTreeMap::from([
        (
            "platform.name".to_string(),
            ConditionValue::Str(platformName.to_string()),
        ),
        (
            "platform.windows".to_string(),
            ConditionValue::Bool(platformName == "windows"),
        ),
        (
            "platform.linux".to_string(),
            ConditionValue::Bool(platformName == "linux"),
        ),
        (
            "platform.android".to_string(),
            ConditionValue::Bool(platformName == "android"),
        ),
        (
            "platform.macos".to_string(),
            ConditionValue::Bool(platformName == "macos"),
        ),
        (
            "platform.ios".to_string(),
            ConditionValue::Bool(platformName == "ios"),
        ),
        (
            "platform.web".to_string(),
            ConditionValue::Bool(platformName == "web"),
        ),
        (
            "platform.ohos".to_string(),
            ConditionValue::Bool(platformName == "ohos"),
        ),
        (
            "ui.virtual_display".to_string(),
            ConditionValue::Bool(false),
        ),
        (
            "android.permission_level".to_string(),
            ConditionValue::Str("STANDARD".to_string()),
        ),
        (
            "android.shizuku_available".to_string(),
            ConditionValue::Bool(false),
        ),
        ("ui.shower_display".to_string(), ConditionValue::Bool(false)),
    ])
}

fn isProgressTrackedPackageSource(sourcePath: &str) -> bool {
    let Some(extension) = Path::new(sourcePath)
        .extension()
        .and_then(|value| value.to_str())
    else {
        return false;
    };
    matches!(
        extension.to_ascii_lowercase().as_str(),
        "js" | "ts" | "hjson" | "json" | "toolpkg"
    )
}

/// Classifies a load failure as a plugin when the source is a ToolPkg container.
fn packageLoadIssueKind(sourcePath: &str, ownsToolPkg: bool, market: bool) -> &'static str {
    if market {
        "market_toolpkg"
    } else if ownsToolPkg || hasToolPkgExtension(sourcePath) {
        "toolpkg"
    } else {
        "package"
    }
}

/// Classifies a startup row. ToolPkg archives stay plugins even when parsing fails.
fn packageLoadingKind(sourcePath: &str, parsedToolPkg: bool) -> &'static str {
    if parsedToolPkg || hasToolPkgExtension(sourcePath) {
        PLUGIN_LOAD_KIND_PLUGIN
    } else {
        PLUGIN_LOAD_KIND_PACKAGE
    }
}

fn hasToolPkgExtension(sourcePath: &str) -> bool {
    Path::new(sourcePath)
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("toolpkg"))
}

#[cfg(test)]
mod condition_platform_tests {
    use super::*;

    /// Exposes each supported platform flag through the shared condition capability snapshot.
    #[test]
    fn platform_flags_include_ohos_without_matching_other_platforms() {
        let platforms = [
            (HostPlatform::Windows, "windows"),
            (HostPlatform::Linux, "linux"),
            (HostPlatform::Android, "android"),
            (HostPlatform::Macos, "macos"),
            (HostPlatform::Ios, "ios"),
            (HostPlatform::Web, "web"),
            (HostPlatform::Ohos, "ohos"),
        ];
        for (platform, name) in &platforms {
            let mut environment = HostEnvironmentDescriptor::android();
            environment.platform = platform.clone();
            let capabilities = buildConditionCapabilitiesSnapshot(&environment);
            assert_eq!(capabilities.get("platform.name"), Some(&ConditionValue::Str((*name).into())));
            for (_, flag) in &platforms {
                assert_eq!(capabilities.get(&format!("platform.{flag}")), Some(&ConditionValue::Bool(name == flag)));
            }
        }
    }
}

#[cfg(test)]
mod package_load_classification_tests {
    use super::{
        packageLoadIssueKind, packageLoadingKind, PLUGIN_LOAD_KIND_PACKAGE, PLUGIN_LOAD_KIND_PLUGIN,
    };

    /// Keeps ToolPkg archives and their containers out of the package category.
    #[test]
    fn toolpkg_failures_stay_plugins() {
        assert_eq!(
            packageLoadIssueKind("broken.toolpkg", false, false),
            "toolpkg"
        );
        assert_eq!(
            packageLoadIssueKind(r"C:\pkg\Broken.TOOLPKG", false, false),
            "toolpkg"
        );
        assert_eq!(packageLoadIssueKind("owner", true, false), "toolpkg");
        assert_eq!(packageLoadIssueKind("owner", true, true), "market_toolpkg");
        assert_eq!(packageLoadIssueKind("time.js", false, false), "package");
        assert_eq!(
            packageLoadIssueKind("metadata.hjson", false, false),
            "package"
        );
        assert_eq!(
            packageLoadingKind("broken.toolpkg", false),
            PLUGIN_LOAD_KIND_PLUGIN
        );
        assert_eq!(
            packageLoadingKind("time.js", false),
            PLUGIN_LOAD_KIND_PACKAGE
        );
        assert_eq!(
            packageLoadingKind("renamed.bin", true),
            PLUGIN_LOAD_KIND_PLUGIN
        );
    }
}

fn packageProgressDisplayName(sourcePath: &str) -> String {
    Path::new(sourcePath)
        .file_stem()
        .or_else(|| Path::new(sourcePath).file_name())
        .map(|value| value.to_string_lossy().replace('\\', "/"))
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| sourcePath.to_string())
}

/// Records new diagnostics in both application and plugin logs before exposing them to the UI.
#[allow(non_snake_case)]
fn newToolPkgLoadIssue(
    sourcePath: String,
    packageName: Option<String>,
    displayName: String,
    code: &str,
    message: String,
    packageKind: &str,
) -> ToolPkgLoadIssue {
    let issue = ToolPkgLoadIssue {
        sourcePath,
        packageName,
        displayName: if displayName.trim().is_empty() {
            "插件加载失败".to_string()
        } else {
            displayName
        },
        code: code.to_string(),
        message,
        packageKind: packageKind.to_string(),
    };
    let message = format!("event=plugin.package.load_issue {}",
        serde_json::to_string(&issue).expect("ToolPkg load issue must serialize"));
    if matches!(code, "duplicate_scope" | "duplicate_package") {
        AppLogger::w("ToolPkg", &message);
    } else {
        AppLogger::e("ToolPkg", &message);
    }
    issue
}

/// Appends only issues that are not already present in a package-manager list.
#[allow(non_snake_case)]
fn appendUniqueToolPkgLoadIssues(target: &mut Vec<ToolPkgLoadIssue>, issues: &[ToolPkgLoadIssue]) {
    for issue in issues {
        if target.iter().any(|existing| {
            existing.sourcePath == issue.sourcePath
                && existing.packageName == issue.packageName
                && existing.code == issue.code
                && existing.message == issue.message
        }) {
            continue;
        }
        target.push(issue.clone());
    }
}

/// Converts a non-empty package identifier into an optional model field.
#[allow(non_snake_case)]
fn nonEmptyString(value: &str) -> Option<String> {
    if value.trim().is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

fn beginPackageLoadProgress(sourcePath: &str) {
    if !pluginLoadingSessionActive() {
        return;
    }
    ensurePluginLoadingItem(
        sourcePath,
        &packageProgressDisplayName(sourcePath),
        packageLoadingKind(sourcePath, false),
    );
    markPluginLoadingItemLoading(sourcePath, None);
}

fn reportPackageScanProgress(result: &PackageScanCandidateResult) {
    if !pluginLoadingSessionActive() {
        return;
    }
    let displayName = if let Some(package) = &result.toolPackage {
        let resolved = package.display_name.resolve(false);
        if resolved.trim().is_empty() {
            package.name.clone()
        } else {
            resolved
        }
    } else if let Some(loadResult) = &result.toolPkgLoadResult {
        let resolved = loadResult.containerRuntime.displayName.resolve(false);
        if resolved.trim().is_empty() {
            loadResult.containerRuntime.packageName.clone()
        } else {
            resolved
        }
    } else {
        packageProgressDisplayName(&result.sourcePath)
    };
    setPluginLoadingItemKind(
        &result.sourcePath,
        packageLoadingKind(&result.sourcePath, result.toolPkgLoadResult.is_some()),
    );
    if result.issues.is_empty()
        && (result.toolPackage.is_some() || result.toolPkgLoadResult.is_some())
    {
        markPluginLoadingItemSuccess(&result.sourcePath, Some(&displayName));
    } else {
        if let Some(issue) = result.issues.first() {
            markPluginLoadingItemFailed(&result.sourcePath, "failed", &issue.message);
        } else {
            markPluginLoadingItemFailed(&result.sourcePath, "failed", "");
        }
    }
}

/// Selects one published method exactly once and rejects absent or duplicate declarations.
#[allow(non_snake_case)]
fn selectToolPkgPublicApi<'a>(
    runtime: &'a ToolPkgContainerRuntime,
    methodName: &str,
) -> Result<&'a operit_plugin_sdk::toolpkg::ToolPkgParser::ToolPkgRegisteredFunctionHook, String> {
    let methodName = methodName.trim();
    if methodName.is_empty() {
        return Err("Public API method name is required".to_string());
    }
    let declarations = runtime
        .publicApis
        .iter()
        .filter(|declaration| declaration.id == methodName)
        .collect::<Vec<_>>();
    match declarations.as_slice() {
        [] => Err(format!(
            "Public API not found: {}/{methodName}",
            runtime.packageName
        )),
        [declaration] => {
            if declaration.function.trim().is_empty() {
                return Err(format!(
                    "Public API handler is empty: {}/{methodName}",
                    runtime.packageName
                ));
            }
            Ok(*declaration)
        }
        _ => Err(format!(
            "Duplicate public API: {}/{methodName}",
            runtime.packageName
        )),
    }
}

#[cfg(test)]
mod public_api_selection_tests {
    use super::*;
    use operit_plugin_sdk::toolpkg::ToolPkgParser::ToolPkgRegisteredFunctionHook;

    /// Creates a public-method declaration with an explicit exported handler.
    fn declaration(name: &str, function: &str) -> ToolPkgRegisteredFunctionHook {
        ToolPkgRegisteredFunctionHook {
            id: name.to_string(),
            function: function.to_string(),
            functionSource: None,
        }
    }

    /// Selects arbitrary published names without applying a domain or command-root whitelist.
    #[test]
    fn selects_exact_registered_export() {
        let runtime = ToolPkgContainerRuntime {
            packageName: "demo".to_string(),
            publicApis: vec![declaration("configuration.read", "readConfiguration")],
            ..Default::default()
        };
        assert_eq!(
            selectToolPkgPublicApi(&runtime, "configuration.read")
                .unwrap()
                .function,
            "readConfiguration"
        );
        assert!(selectToolPkgPublicApi(&runtime, "Configuration.read").is_err());
        assert!(selectToolPkgPublicApi(&runtime, "missing").is_err());
        assert!(selectToolPkgPublicApi(&runtime, " ").is_err());
    }

    /// Rejects duplicate publications and empty handlers before entering a JavaScript runtime.
    #[test]
    fn rejects_duplicate_and_empty_exports() {
        let mut runtime = ToolPkgContainerRuntime {
            packageName: "demo".to_string(),
            publicApis: vec![declaration("read", "first"), declaration("read", "second")],
            ..Default::default()
        };
        assert_eq!(
            selectToolPkgPublicApi(&runtime, "read").unwrap_err(),
            "Duplicate public API: demo/read"
        );
        runtime.publicApis = vec![declaration("read", " ")];
        assert_eq!(
            selectToolPkgPublicApi(&runtime, "read").unwrap_err(),
            "Public API handler is empty: demo/read"
        );
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
#[path = "tests/LocalToolPkgUpdateTests.rs"]
mod local_toolpkg_update_tests;

#[cfg(test)]
mod package_registration_tests {
    use super::*;

    /// Keeps disabled catalog reads independent of entry scripts and unrelated archive payloads.
    #[test]
    fn installed_catalog_preserves_metadata_without_retaining_executable_scripts() {
        use std::io::Write;
        let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, content) in [
            ("nested/manifest.json", r#"{
                "toolpkg_id":"catalog.disabled", "version":"1.2.3", "main":"main.js",
                "display_name":"Disabled catalog", "enabled_by_default":true,
                "installation_scope":"space", "subpackages":[{"id":"child","entry":"child.js"}]
            }"#),
            ("nested/main.js", "throw new Error('catalog reads must not evaluate this');"),
            ("nested/child.js", r#"/* METADATA {"name":"legacy_child", "enabledByDefault":false,
                "tools":[{"name":"read","description":"Read","parameters":[]}]} */
                throw new Error('catalog reads must not evaluate subpackages');"#),
        ] {
            archive.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            archive.write_all(content.as_bytes()).unwrap();
        }
        archive.start_file("large-unused.bin", zip::write::SimpleFileOptions::default()).unwrap();
        archive.write_all(&vec![0xff; 1_000_000]).unwrap();
        let bytes = archive.finish().unwrap().into_inner();
        let catalog = ToolPkgArchiveParser::readToolPkgCatalog(
            &bytes, ToolPkgSourceType::EXTERNAL, "disabled.toolpkg", false,
        ).unwrap();
        assert_eq!(catalog.containerRuntime.version, "1.2.3");
        assert_eq!(catalog.containerRuntime.mainEntry, "nested/main.js");
        assert_eq!(catalog.containerRuntime.displayName.resolve(false), "Disabled catalog");
        assert_eq!(catalog.containerRuntime.manifestExtensions["installation_scope"], "space");
        assert!(catalog.containerRuntime.publicApis.is_empty());
        assert_eq!(catalog.subpackagePackages[0].name, "child");
        assert!(!catalog.containerRuntime.subpackages[0].enabledByDefault);
        assert_eq!(catalog.containerRuntime.subpackages[0].toolCount, 1);
        assert!(catalog.subpackagePackages[0].tools[0].script.is_empty());
    }

    /// Distinguishes explicit activation from built-in defaults before registry initialization.
    #[test]
    fn scan_activation_uses_the_exact_container_owner() {
        let activation = PackageScanActivation {
            states: BTreeMap::from([
                ("disabled".into(), (false, true)), ("external".into(), (true, false)),
            ]),
            ..Default::default()
        };
        for (name, builtin, default, expected) in [
            ("disabled", true, true, false), ("external", false, false, true),
            ("new_builtin", true, true, true), ("optional", true, false, false),
            ("new_external", false, true, false),
        ] {
            let package = ToolPackage {
                name: name.into(), is_built_in: builtin, enabled_by_default: default, ..Default::default()
            };
            assert_eq!(activation.isEnabled(&package), expected, "{name}");
        }
        let script = r#"/* METADATA {"name":"disabled", "enabledByDefault":true,
            "tools":[{"name":"read","parameters":[]}]} */ exports.read = function() {};"#;
        assert!(scanStandalonePackageScript(script, true, &activation).unwrap().tools[0].script.is_empty());
        assert!(!scanStandalonePackageScript(script, true, &PackageScanActivation::default()).unwrap().tools[0].script.is_empty());
    }

    /// Lists metadata even when main.js cannot execute and a large unused resource is present.
    #[test]
    fn bundled_catalog_reads_manifest_without_loading_plugin_code() {
        use std::io::Write;
        let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        archive.start_file("manifest.json", options).unwrap();
        archive.write_all(br#"{
            "schema_version": 1, "toolpkg_id": "catalog.test", "version": "1.2.3",
            "display_name": {"zh": "Catalog test"}, "description": "Description",
            "author": ["Tester"], "main": "main.js", "installation_scope": "space",
            "subpackages": [{"id": "tools", "entry": "tools.js"}]
        }"#).unwrap();
        archive.start_file("main.js", options).unwrap();
        archive.write_all(b"throw new Error('must not run for a catalog read');").unwrap();
        archive.start_file("unused.bin", options).unwrap();
        archive.write_all(&vec![0; 1_000_000]).unwrap();
        let bytes = archive.finish().unwrap().into_inner();
        let candidate = bundledToolPkgCatalogCandidate("plugins/catalog.toolpkg", &bytes).unwrap();
        assert_eq!(candidate.packageName, "catalog.test");
        assert_eq!(candidate.displayName.resolve(false), "Catalog test");
        assert_eq!(candidate.version, "1.2.3");
        assert_eq!(candidate.subpackageCount, 1);
        assert_eq!(candidate.requiredInstallationScope.as_deref(), Some("space"));
        assert_eq!(candidate.sourceFileName, "catalog.toolpkg");
    }

    /// Reports a broken archive instead of attempting a runtime load for catalog metadata.
    #[test]
    fn bundled_catalog_rejects_invalid_archives() {
        assert!(bundledToolPkgCatalogCandidate("broken.toolpkg", b"broken").is_err());
    }

    fn market_package(version: &str) -> ToolPkgLoadResult {
        let origin = ToolPkgMarketOrigin {
            market: "https://market.example".into(), toolpkgId: "dev.test.plugin".into(),
            version: version.into(), author: vec!["publisher".into()],
        };
        ToolPkgLoadResult {
            containerPackage: ToolPackage { name: "dev.test.plugin".into(), ..Default::default() },
            containerRuntime: ToolPkgContainerRuntime {
                packageName: "dev.test.plugin".into(), sourceType: ToolPkgSourceType::MARKET,
                sourcePath: "/packages/market-old.toolpkg".into(), version: version.into(),
                marketOrigin: Some(origin.clone()), ..Default::default()
            },
            marketOrigin: Some(origin), ..Default::default()
        }
    }

    #[test]
    fn market_update_replaces_its_own_registration_but_cannot_take_other_names() {
        let old = market_package("1");
        let mut_update = market_package("2");
        assert!(isSameMarketToolPkg(&old.containerRuntime, &mut_update));
        let mut packages = BTreeMap::new();
        let mut containers = BTreeMap::new();
        let mut children = BTreeMap::new();
        assert!(RuntimePackageManager::registerToolPkgInto(old, &mut packages, &mut containers, &mut children));
        assert!(!RuntimePackageManager::registerToolPkgInto(mut_update.clone(), &mut packages, &mut containers, &mut children));
        assert!(ToolPkgManager::canRegisterToolPkgInRegistry(
            &mut_update, &packages, &containers, &children, Some("dev.test.plugin"),
        ));
        packages.insert("other".into(), ToolPackage { name: "other".into(), ..Default::default() });
        let mut collision = mut_update;
        collision.subpackagePackages.push(ToolPackage { name: "other".into(), ..Default::default() });
        assert!(!ToolPkgManager::canRegisterToolPkgInRegistry(
            &collision, &packages, &containers, &children, Some("dev.test.plugin"),
        ));
        assert_eq!(containers["dev.test.plugin"].version, "1");
        assert!(packages.contains_key("other"));
    }

    /// Rejects identity changes while allowing another contributor to publish a version.
    #[test]
    fn market_update_requires_the_same_market_and_package_id() {
        let old = market_package("1");
        for change in 0..6 {
            let mut incoming = market_package("2");
            match change {
                0 => incoming.containerRuntime.sourceType = ToolPkgSourceType::EXTERNAL,
                1 => incoming.containerRuntime.marketOrigin = None,
                2 => incoming.containerRuntime.marketOrigin.as_mut().unwrap().market = "other".into(),
                3 => incoming.containerRuntime.marketOrigin.as_mut().unwrap().toolpkgId = "other".into(),
                4 => incoming.containerRuntime.marketOrigin.as_mut().unwrap().author.clear(),
                _ => incoming.containerRuntime.marketOrigin.as_mut().unwrap().author = vec![" ".into()],
            }
            assert!(!isSameMarketToolPkg(&old.containerRuntime, &incoming));
        }
        let mut incoming = market_package("2");
        incoming.containerRuntime.marketOrigin.as_mut().unwrap().author = vec!["contributor".into()];
        assert!(isSameMarketToolPkg(&old.containerRuntime, &incoming));
    }

    /// Verifies duplicate diagnostics identify the actual conflicting member and preserve the original registry.
    #[test]
    fn external_subpackage_conflict_reports_its_real_name_without_mutating_registry() {
        let mut packages = BTreeMap::from([(
            "daily_life".into(),
            ToolPackage {
                name: "daily_life".into(),
                ..Default::default()
            },
        )]);
        let mut containers = BTreeMap::new();
        let mut subpackages = BTreeMap::new();
        let load = ToolPkgLoadResult {
            containerPackage: ToolPackage {
                name: "com.operit.daily_life".into(),
                ..Default::default()
            },
            subpackagePackages: vec![ToolPackage {
                name: "daily_life".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(
            RuntimePackageManager::prepareExternalToolPkgOverride(
                &load,
                &mut packages,
                &mut containers,
                &mut subpackages
            )
            .unwrap_err(),
            "ToolPkg member 'daily_life' is already registered as an external standalone package"
        );
        assert_eq!(packages.len(), 1);
        assert!(packages.contains_key("daily_life"));
        assert!(containers.is_empty());
        assert!(subpackages.is_empty());
    }
}

/// Compares market identities; callers also authenticate legacy external archives.
#[allow(non_snake_case)]
fn isSameMarketToolPkg(existing: &ToolPkgContainerRuntime, incoming: &ToolPkgLoadResult) -> bool {
    if !matches!(existing.sourceType, ToolPkgSourceType::MARKET | ToolPkgSourceType::EXTERNAL)
        || incoming.containerRuntime.sourceType != ToolPkgSourceType::MARKET
        || existing.packageName != incoming.containerPackage.name
    {
        return false;
    }
    let (Some(old), Some(new)) = (&existing.marketOrigin, &incoming.containerRuntime.marketOrigin) else {
        return false;
    };
    sameMarketOrigin(old, new, &existing.packageName)
}

/// Matches installation identity; publisher attribution belongs to each version.
fn sameMarketOrigin(old: &ToolPkgMarketOrigin, new: &ToolPkgMarketOrigin, packageName: &str) -> bool {
    !old.market.trim().is_empty() && old.market == new.market
        && old.toolpkgId == packageName && old.toolpkgId == new.toolpkgId
        && [&old.author, &new.author].into_iter().all(|authors|
            !authors.is_empty() && authors.iter().all(|author| !author.trim().is_empty()))
}

/// Applies the package manager's context cache policy independently of transport attachment.
#[allow(non_snake_case)]
pub(crate) fn openComposeDslSessionForContext(
    sessions: &mut BTreeMap<(String, String), ToolPkgComposeDslSession>,
    key: (String, String),
    create: impl FnOnce() -> Result<ToolPkgComposeDslSession, String>,
) -> Result<String, String> {
    if let Some(session) = sessions.get(&key) {
        if !session.isClosed() {
            return Ok(session.id());
        }
    }
    // Closing the command producer removes the capability registry entry, but
    // the package manager can survive a Dart isolate and still hold this cache.
    sessions.remove(&key);
    let session = create()?;
    let id = session.id();
    sessions.insert(key, session);
    Ok(id)
}

/// Publishes a before-hook deadline failure and preserves presentation errors in the returned failure.
#[allow(non_snake_case)]
fn notifyToolPkgHookTimeout(
    context: &HostManager,
    packageName: &str,
    hookId: &str,
    event: &str,
) -> String {
    let message =
        format!("前置插件「{packageName}:{hookId}」响应超时（{event}），本次 Hook 已终止。");
    AppLogger::e("ToolPkgHookTimeout", &message);
    let notification = context
        .toastHost
        .as_ref()
        .ok_or_else(|| "Frontend Toast host is unavailable".to_string())
        .and_then(|host| host.toast(&message).map_err(|error| error.to_string()));
    match notification {
        Ok(()) => format!("TOOLPKG_BEFORE_HOOK_TIMEOUT: {message}"),
        Err(error) => format!("TOOLPKG_BEFORE_HOOK_TIMEOUT: {message} 超时提示显示失败：{error}"),
    }
}

#[cfg(test)]
mod hook_timeout_notification_tests {
    use super::*;

    /// Presents the exact owner and stage while returning the same terminal timeout to the caller.
    #[test]
    fn before_hook_timeout_is_presented_and_propagated() {
        let messages = Arc::new(Mutex::new(Vec::new()));
        let received = messages.clone();
        let context = HostManager::new().withToastHost(Arc::new(move |message: &str| {
            received.lock().unwrap().push(message.to_string());
            Ok(())
        }));
        let error =
            notifyToolPkgHookTimeout(&context, "bridge.wechat", "before-send", "submit_requested");
        let messages = messages.lock().unwrap();
        assert_eq!(messages.as_slice(), ["前置插件「bridge.wechat:before-send」响应超时（submit_requested），本次 Hook 已终止。"]);
        assert_eq!(
            error,
            format!("TOOLPKG_BEFORE_HOOK_TIMEOUT: {}", messages[0])
        );
    }

    /// Propagates a failed presenter instead of claiming that a timeout notice was displayed.
    #[test]
    fn before_hook_timeout_preserves_presentation_failure() {
        let context = HostManager::new().withToastHost(Arc::new(|_message: &str| {
            Err(operit_host_api::HostError::new("toast channel closed"))
        }));
        let error =
            notifyToolPkgHookTimeout(&context, "bridge.wechat", "before-send", "submit_requested");
        assert!(error.starts_with("TOOLPKG_BEFORE_HOOK_TIMEOUT: "));
        assert!(error.ends_with("超时提示显示失败：toast channel closed"));
    }
}

#[cfg(test)]
mod core_command_info_args_tests {
    use super::*;

    /// Parses declared command arguments from the plugin commands payload.
    #[test]
    fn declared_args_round_trip_through_json() {
        let payload = r#"{
            "containerPackageName": "goal",
            "commandId": "goal.set",
            "name": "goal",
            "title": "Goal",
            "description": "Manages goals",
            "usage": "/goal <objective>",
            "args": [
                { "name": "objective", "required": true, "options": ["set", "edit", "pause"] },
                { "name": "dryRun", "required": false }
            ]
        }"#;
        let info: ToolPkgCoreCommandInfo = serde_json::from_str(payload).unwrap();
        assert_eq!(info.args.len(), 2);
        assert_eq!(info.args[0].name, "objective");
        assert!(info.args[0].required);
        assert_eq!(
            info.args[0].options,
            vec!["set".to_string(), "edit".to_string(), "pause".to_string()]
        );
        assert_eq!(info.args[1].name, "dryRun");
        assert!(!info.args[1].required);
        assert!(info.args[1].options.is_empty());

        let encoded = serde_json::to_value(&info).unwrap();
        assert_eq!(encoded["args"][0]["name"], "objective");
        assert_eq!(encoded["args"][0]["required"], true);
        assert_eq!(encoded["args"][0]["options"][2], "pause");
        let decoded: ToolPkgCoreCommandInfo = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded.args, info.args);
    }

    /// Keeps legacy payloads without arguments parsing as empty argument metadata.
    #[test]
    fn legacy_payload_without_args_parses_empty() {
        let payload = r#"{
            "containerPackageName": "legacy",
            "commandId": "legacy.ping",
            "name": "ping",
            "title": "Ping",
            "description": "Pings",
            "usage": "/ping"
        }"#;
        let info: ToolPkgCoreCommandInfo = serde_json::from_str(payload).unwrap();
        assert!(info.args.is_empty());

        let with_empty_args = r#"{
            "containerPackageName": "legacy",
            "commandId": "legacy.ping",
            "name": "ping",
            "title": "Ping",
            "description": "Pings",
            "usage": "/ping",
            "args": []
        }"#;
        let info: ToolPkgCoreCommandInfo = serde_json::from_str(with_empty_args).unwrap();
        assert!(info.args.is_empty());
    }

    /// Defaults omitted required and options flags without losing explicit values.
    #[test]
    fn arg_flags_default_when_omitted() {
        let arg: ToolPkgCommandArgInfo = serde_json::from_str(r#"{ "name": "objective" }"#).unwrap();
        assert!(arg.required);
        assert!(arg.options.is_empty());
        let arg: ToolPkgCommandArgInfo =
            serde_json::from_str(r#"{ "name": "dryRun", "required": false }"#).unwrap();
        assert!(!arg.required);
    }
}

/// Returns the stable client identity used when authenticating installed market packages.
async fn marketToolPkgInstallationId(
    dataStore: &CoreNodeStateStore,
) -> Result<[u8; ToolPkgProtection::MARKET_INSTALLATION_ID_SIZE], String> {
    let key = stringPreferencesKey(MARKET_TOOLPKG_INSTALLATION_ID_KEY);
    dataStore.try_edit_result(|preferences| {
        match preferences.getTyped::<String>(&key)? {
            Some(encoded) => decodeMarketToolPkgInstallationId(&encoded)
                .map_err(PreferencesDataStoreError::Message),
            None => {
                let installationId = ToolPkgProtection::createMarketInstallationId();
                preferences.set(&key, encodeMarketToolPkgInstallationId(&installationId));
                Ok(installationId)
            }
        }
    }).await.map_err(|error| error.to_string())
}
