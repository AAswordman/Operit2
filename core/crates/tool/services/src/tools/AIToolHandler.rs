use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use arc_swap::{ArcSwap, ArcSwapOption};

use uuid::Uuid;

use base64::engine::general_purpose::STANDARD as BASE64_STANDARD;
use base64::Engine;
use operit_host_api::{
    HostEnvironmentDescriptor, HttpHost, HttpResponseHead, HttpStreamChunkCallback,
    HttpStreamClosedCallback, HttpStreamHost, HttpStreamResponseCallback,
};
use operit_host_api::HostManager::HostManager;
use operit_link::{CoreCallRequest, CoreEventStream, CoreWatchRequest};
use operit_plugin_sdk::javascript::{
    JsEnvironmentOwner, JsExecutionHost, JsToolCallRequest, JsToolCallResult, JsToolCallResultData,
    JsToolNameResolutionRequest, JsToolPkgIpcRequest,
    JsToolPkgResourceRequest, JsToolPkgWasmRequest, JsToolPkgWasmResult, ToolPkgConfigScope,
};
use crate::tools::defaultTool::standard::StandardChatManagerTool::ChatObservation;
use operit_plugin_sdk::js_sdk::tool_types::BuiltinToolName;
use operit_plugin_sdk::package::ToolPackage;
use operit_store::RuntimeStorePaths::RuntimeStorePaths;
use operit_vfs::VfsPath;
use operit_tools::tools::defaultTool::standard::StandardMediaTools::register_native_media;
use operit_tools::tools::mcp::MCPManager::MCPManager;
use operit_tools::tools::mcp::MCPToolExecutor::MCPToolExecutor;
use operit_tools::tools::packTool::RuntimePackageManager::{PackageScopes, RuntimePackageManager};
use operit_tools::tools::AIToolHook::{AIToolHook, AIToolHookDecision};
use operit_tools::tools::PackageToolExecutor::PackageToolExecutor;
use operit_tools::tools::ToolPermissionSystem::{AiPermissionMode, ToolPermissionSystem};
use operit_tools::tools::ToolRegistration::registerAllTools;
use operit_tools::tools::ToolResultDataClasses::{stringResultData, ToolResultData};
use operit_tools::ConversationMarkupManager::ToolResult;
use operit_tools::ToolExecutionManager::{
    AITool, AsyncToolExecutor, RegisteredToolExecutor, ToolAccessSpec, ToolBoundary, ToolEffect,
    ToolCall, ToolExecutionManager, ToolExecutionPolicy, ToolExecutor, ToolInvocationContext, ToolInvocationFuture, ToolParameter, ToolValidationResult, SharedToolExecutor,
};
use operit_util::ChainLogger::{self, TOOL_CHAIN};
use operit_util::LocaleUtils::LocaleUtils;
use operit_util::OperitPaths;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::runtime_support::{ToolRuntimeDependencies, ToolRuntimeSupport};
use crate::tools::HighRiskToolCatalog::HighRiskToolCatalog;
use crate::tools::ToolReviewService::{ToolReviewOutcome, ToolReviewService};

/// Classifies file-bound invocation failures as policy restrictions or invalid requests.
#[derive(Debug, PartialEq, Eq)]
enum WorkspaceBoundaryError {
    RequiresApproval(String),
    InvalidRequest(String),
}

/// Selects which AI compliance review toggle governs one reviewed tool call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReviewScope {
    FileInside,
    FileOutside,
    HighRisk,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolRegistrationVisibility {
    PUBLIC,
    INTERNAL,
}

/// Owns one authenticated route stream and its pending-read cancellation signal.
pub(crate) struct CoreRouteWatch {
    stream: tokio::sync::Mutex<CoreEventStream>,
    closed: tokio::sync::Notify,
    value: ArcSwapOption<operit_link::CoreValue>,
}

/// Removes one stream handle and returns the entry owned by the committed snapshot.
fn removeRouteEntry<T>(registry: &ArcSwap<BTreeMap<String, Arc<T>>>, id: &str) -> Option<Arc<T>> {
    let previous = registry.rcu(|current| {
        let mut entries = (**current).clone();
        entries.remove(id);
        entries
    });
    previous.get(id).cloned()
}

/// Owns a cancellable input stream without holding the registry lock across network waits.
pub(crate) struct CoreRoutePush {
    session: tokio::sync::Mutex<Option<Box<dyn operit_link::CoreLinkPushSession>>>,
    closed: tokio::sync::Notify,
}

/// Serializes a decorated invocation with an engine-authenticated package owner.
fn toolPkgRouteArguments(
    scopes: &PackageScopes,
    owner: Option<String>,
    method: String,
    args: Value,
) -> Result<operit_link::CoreValue, String> {
    let owner = owner.ok_or("Plugin routes require an authenticated engine")?;
    if !scopes.is_space(&owner)? {
        return Err("Device-installed plugin methods cannot be routed".into());
    }
    let mut args = args.as_object().cloned().ok_or("Plugin route arguments must be an object")?;
    if args.contains_key("packageName") || args.contains_key("methodName") { return Err("Plugin route envelope cannot override authenticated identity".into()); }
    args.insert("packageName".into(), Value::String(owner));
    args.insert("methodName".into(), Value::String(method));
    operit_link::toCoreValue(Value::Object(args)).map_err(|error| error.to_string())
}

const MAX_JS_HTTP_RESPONSE_BYTES: usize = 64 * 1024 * 1024;
const MAX_JS_HTTP_STREAM_CHUNKS: i32 = 65_536;

#[derive(Clone)]
pub struct AIToolHandler {
    inner: Arc<ArcSwap<AIToolHandlerState>>,
    /// Contains only the immutable package identity bound by the JavaScript engine.
    pub(crate) authenticatedExtensionOwner: Option<String>,
    packageScopes: PackageScopes,
    pub(crate) webSocketSession: super::defaultTool::standard::StandardWebSocketTools::WebSocketSession,
    pub(crate) storageSession: operit_store::PluginStorage::PluginStorageSession,
    pub(crate) deviceTransportScope: Arc<crate::tools::DeviceTools::DeviceTransportScope>,
    pub(crate) chatObservations: Arc<tokio::sync::Mutex<BTreeMap<String, ChatObservation>>>,
    pub(crate) coreRoutePushes: Arc<ArcSwap<BTreeMap<String, Arc<CoreRoutePush>>>>,
    pub(crate) coreRouteWatches: Arc<ArcSwap<BTreeMap<String, Arc<CoreRouteWatch>>>>,
    httpResponseStreams: Arc<ArcSwap<BTreeMap<String, Arc<JsHttpStreamControl>>>>,
    pub(crate) invocationSnapshot: crate::ToolExecutionManager::ToolInvocationSnapshot,
}

/// Ends an AI invocation lifecycle even when its future is cancelled or unwinds.
struct ToolInvocationLifecycle {
    context: ToolInvocationContext,
    tool: AITool,
}

impl Drop for ToolInvocationLifecycle {
    /// Publishes exactly one finish event when this invocation ends or is dropped.
    fn drop(&mut self) {
        self.context.clone().scopeSync(|| self.context.host().notifyToolExecutionFinished(&self.tool));
    }
}

#[derive(Clone)]
pub struct AIToolHandlerState {
    packageExecutions: Arc<crate::PackageExecution::PackageExecutionManager>,
    toolExecutors: BTreeMap<String, Arc<RegisteredToolExecutor>>,
    toolVisibility: BTreeMap<String, ToolRegistrationVisibility>,
    defaultToolsRegistration: Arc<bool>,
    context: HostManager,
    runtimeDependencies: ToolRuntimeDependencies,
    hooks: Vec<Arc<dyn AIToolHook>>,
    toolPermissionSystem: ToolPermissionSystem,
    packageManager: Option<Arc<ArcSwap<RuntimePackageManager>>>,
}

/// Carries synchronous Host callbacks to the task that owns the HTTP response.
enum JsHttpStreamEvent {
    Head(HttpResponseHead),
    Chunk(Vec<u8>),
    Closed(Result<(), String>),
    Overflow,
}

/// Owns cancellation and Host cleanup independently of the response task.
struct JsHttpStreamControl {
    httpHost: Arc<dyn HttpHost>,
    cancellation: tokio::sync::Notify,
}

/// Keeps a stream ID reserved for the lifetime of its response future.
struct JsHttpStreamLease {
    streams: Arc<ArcSwap<BTreeMap<String, Arc<JsHttpStreamControl>>>>,
    control: Arc<JsHttpStreamControl>,
    id: String,
}

impl JsHttpStreamLease {
    /// Deregisters only this generation of the stream ID.
    fn release(&self) -> bool {
        let previous = self.streams.rcu(|current| {
            if !current.get(&self.id).is_some_and(|entry| Arc::ptr_eq(entry, &self.control)) {
                return current.clone();
            }
            let mut streams = (**current).clone();
            streams.remove(&self.id);
            Arc::new(streams)
        });
        previous.get(&self.id).is_some_and(|entry| Arc::ptr_eq(entry, &self.control))
    }
}

impl Drop for JsHttpStreamLease {
    /// Closes the active Host stream if its response task is abandoned.
    fn drop(&mut self) {
        if self.release() {
            let _ = self.control.httpHost.closeHttpByteStream(&self.id);
        }
    }
}

impl AIToolHandler {
    /// Opens the extension store through this handler's own runtime storage host.
    fn extensionStore(&self) -> operit_store::ExtensionStore::ExtensionStore {
        operit_store::ExtensionStore::ExtensionStore::new(
            self.getContext()
                .runtimeStorageHost
                .clone()
                .expect("Tool handler requires the runtime storage host"),
        )
    }

    /// Creates one scope-owned directory through the filesystem Host without package manager locks.
    fn createPackageConfigDirectory(
        &self,
        owner_id: &str,
        plugin_id: &str,
        scope: &str,
    ) -> Result<String, String> {
        let root =
            operit_store::ExtensionStore::ExtensionStore::configPathForScope(owner_id, scope)?;
        let path = if plugin_id == owner_id {
            root
        } else {
            let name = operit_util::OperitPaths::pluginConfigDirName(plugin_id)?;
            format!("{root}/namespaces/{name}")
        };
        let configDir = RuntimeStorePaths::default().runtime_storage_path(&path);
        self.getContext().vfs()?
            .makeDirectory(&configDir.to_string_lossy(), true)
            .map_err(|error| error.to_string())?;
        let relative = path
            .strip_prefix("runtime/")
            .ok_or("Configuration is outside runtime storage")?;
        VfsPath::joinVfsPath("/operitapp/data", relative)
    }

    /// Creates persistent local plugin data through the filesystem Host and returns its public VFS path.
    fn createPackageDataDirectory(&self, owner_id: &str, scope: &str) -> Result<String, String> {
        let path = operit_store::ExtensionStore::ExtensionStore::dataPathForScope(owner_id, scope)?;
        let directory = RuntimeStorePaths::default().runtime_storage_path(&path);
        self.getContext().vfs()?
            .makeDirectory(&directory.to_string_lossy(), true)
            .map_err(|error| error.to_string())?;
        let relative = path.strip_prefix("runtime/").ok_or("Local plugin data is outside runtime storage")?;
        VfsPath::joinVfsPath("/operitapp/data", relative)
    }

    fn truncateLogValue(value: &str, maxChars: usize) -> String {
        let mut truncated = String::new();
        for character in value.chars().take(maxChars) {
            truncated.push(character);
        }
        if value.chars().count() > maxChars {
            truncated.push_str("...");
        }
        truncated
    }

    fn summarizeToolParameters(tool: &AITool) -> String {
        if tool.parameters.is_empty() {
            return String::new();
        }
        let mut parts = Vec::new();
        for parameter in tool.parameters.iter().take(3) {
            parts.push(format!(
                "{}={}",
                parameter.name,
                Self::truncateLogValue(&parameter.value, 120)
            ));
        }
        let mut summary = parts.join(", ");
        if tool.parameters.len() > 3 {
            summary.push_str(", ...");
        }
        Self::truncateLogValue(&summary, 320)
    }

    /// Creates an isolated tool handler with explicit runtime dependencies.
    pub fn new(context: HostManager, runtimeDependencies: ToolRuntimeDependencies) -> Self {
        let toolPermissionSystem = ToolPermissionSystem::withStorage(context.runtimeStorageHost.clone().expect("Tool permissions require runtime storage"));
        Self {
            inner: Arc::new(ArcSwap::from_pointee(AIToolHandlerState {
                packageExecutions: Default::default(),
                toolExecutors: BTreeMap::new(),
                toolVisibility: BTreeMap::new(),
                defaultToolsRegistration: Default::default(),
                context,
                runtimeDependencies,
                hooks: Vec::new(),
                toolPermissionSystem,
                packageManager: None,
            })),
            authenticatedExtensionOwner: None,
            packageScopes: Default::default(),
            invocationSnapshot: crate::ToolExecutionManager::ToolInvocationSnapshot::default(),
            deviceTransportScope: Default::default(),
            chatObservations: Default::default(),
            httpResponseStreams: Default::default(),
            coreRoutePushes: Default::default(),
            coreRouteWatches: Default::default(),
            webSocketSession: Default::default(),
            storageSession: operit_store::PluginStorage::PluginStorageSession::default(),
        }
    }

    /// Applies a pure handler-state edit to the latest committed snapshot.
    fn editState<T>(&self, mut edit: impl FnMut(&mut AIToolHandlerState) -> T) -> T {
        let mut result = None;
        self.inner.rcu(|current| {
            let mut state = (**current).clone();
            result = Some(edit(&mut state));
            state
        });
        result.expect("The committed handler edit produces a result")
    }

    /// Removes one registered tool and its visibility metadata.
    #[allow(non_snake_case)]
    pub fn unregisterTool(&mut self, toolName: String) {
        self.editState(|state| {
            state.toolExecutors.remove(&toolName);
            state.toolVisibility.remove(&toolName);
        });
    }

    /// Removes all tools registered for an MCP server namespace.
    #[allow(non_snake_case)]
    pub fn unregisterMcpServerTools(&mut self, serverName: &str) -> usize {
        self.editState(|state| {
            let isServerTool = |toolName: &String| {
                matches!(toolName.split_once(':'), Some((name, _)) if name == serverName)
            };
            let before = state.toolExecutors.len();
            state.toolExecutors.retain(|name, _| !isServerTool(name));
            state.toolVisibility.retain(|name, _| !isServerTool(name));
            before - state.toolExecutors.len()
        })
    }

    /// Removes the package registration created for an MCP server.
    #[allow(non_snake_case)]
    pub async fn unregisterMcpServerPackage(&mut self, serverName: &str) -> bool {
        let packageManager = {
            self.inner
                .load()
                .packageManager
                .clone()
        };
        let Some(packageManager) = packageManager else {
            return false;
        };
        RuntimePackageManager::edit(&packageManager, |owner| owner.unregisterMCPServerPackage(serverName)).await
    }

    /// Returns the permission system used before operations that require an approval.
    #[allow(non_snake_case)]
    pub fn getToolPermissionSystem(&self) -> ToolPermissionSystem {
        self.inner
            .load()
            .toolPermissionSystem
            .clone()
    }

    /// Returns the stable per-runtime identity used to key owner-scoped registries.
    ///
    /// Cloned handlers share one identity; separately assembled runtimes never collide.
    #[allow(non_snake_case)]
    pub fn registryKey(&self) -> usize {
        Arc::as_ptr(&self.inner) as usize
    }

    /// Adds a tool lifecycle hook when a hook with the same id is not already registered.
    #[allow(non_snake_case)]
    pub fn addToolHook(&mut self, hook: Arc<dyn AIToolHook>) {
        self.editState(|state| {
            if !state.hooks.iter().any(|existing| existing.id() == hook.id()) {
                state.hooks.push(hook.clone());
            }
        });
    }

    /// Removes a tool lifecycle hook by hook id.
    #[allow(non_snake_case)]
    pub fn removeToolHook(&mut self, hookId: &str) {
        self.editState(|state| state.hooks.retain(|hook| hook.id() != hookId));
    }

    /// Removes every registered tool lifecycle hook.
    #[allow(non_snake_case)]
    pub fn clearToolHooks(&mut self) {
        self.editState(|state| state.hooks.clear());
    }

    /// Delivers notifications outside already active lifecycle hooks.
    fn notifyHooks<F>(&self, action: F)
    where
        F: Fn(&dyn AIToolHook),
    {
        let hooks = self
            .inner
            .load()
            .hooks
            .clone();
        let context = ToolExecutionManager::currentToolInvocationContext()
            .expect("Lifecycle notifications require the native invocation context");
        for hook in hooks {
            if context.isHookActive(hook.id()) {
                continue;
            }
            context.withHook(hook.id()).scopeSync(|| action(hook.as_ref()));
        }
    }

    /// Notifies hooks that a tool call has been requested.
    #[allow(non_snake_case)]
    fn notifyToolCallRequested(&self, tool: &AITool) {
        self.notifyHooks(|hook| hook.onToolCallRequested(tool));
    }

    /// Returns an explicit policy decision or the original invoked failure before tool execution begins.
    #[allow(non_snake_case)]
    async fn checkToolInterception(&self, tool: &AITool) -> Result<AIToolHookDecision, String> {
        let hooks = self
            .inner
            .load()
            .hooks
            .clone();
        for hook in hooks {
            let context = ToolExecutionManager::currentToolInvocationContext()
                .ok_or_else(|| "Tool interception requires the native invocation context".to_string())?;
            if context.isHookActive(hook.id()) { continue; }
            match context.withHook(hook.id()).scope(async { hook.onToolCallInterceptAsync(tool).await }).await? {
                AIToolHookDecision::Allow => {}
                decision @ AIToolHookDecision::Block(_) => return Ok(decision),
            }
        }
        Ok(AIToolHookDecision::Allow)
    }

    /// Builds the standard failed result emitted when a hook blocks a tool call.
    #[allow(non_snake_case)]
    fn toolInterceptionResult(tool: &AITool, decision: AIToolHookDecision) -> ToolResult {
        let reason = match decision {
            AIToolHookDecision::Allow => "Tool call was not blocked.".to_string(),
            AIToolHookDecision::Block(reason) => reason,
        };
        ToolResult {
            toolName: tool.name.clone(),
            success: false,
            result: stringResultData(""),
            error: Some(reason),
        }
    }

    /// Notifies hooks that permission was checked for a tool call.
    #[allow(non_snake_case)]
    fn notifyToolPermissionChecked(&self, tool: &AITool, granted: bool, reason: Option<&str>) {
        self.notifyHooks(|hook| hook.onToolPermissionChecked(tool, granted, reason));
    }

    /// Notifies hooks that tool execution is about to start.
    #[allow(non_snake_case)]
    fn notifyToolExecutionStarted(&self, tool: &AITool) {
        self.notifyHooks(|hook| hook.onToolExecutionStarted(tool));
    }

    /// Notifies hooks that tool execution returned a result.
    #[allow(non_snake_case)]
    fn notifyToolExecutionResult(&self, tool: &AITool, result: &ToolResult) {
        self.notifyHooks(|hook| hook.onToolExecutionResult(tool, result));
    }

    /// Notifies hooks that tool execution failed before producing a normal result.
    #[allow(non_snake_case)]
    fn notifyToolExecutionError(&self, tool: &AITool, message: &str) {
        self.notifyHooks(|hook| hook.onToolExecutionError(tool, message));
    }

    /// Notifies hooks that tool execution has fully finished.
    #[allow(non_snake_case)]
    fn notifyToolExecutionFinished(&self, tool: &AITool) {
        self.notifyHooks(|hook| hook.onToolExecutionFinished(tool));
    }

    /// Returns every registered tool name regardless of visibility.
    #[allow(non_snake_case)]
    pub fn getAllToolNames(&self) -> Vec<String> {
        self.inner
            .load()
            .toolExecutors
            .keys()
            .cloned()
            .collect()
    }

    /// Returns the host environment descriptor associated with this handler.
    #[allow(non_snake_case)]
    pub fn getHostEnvironmentDescriptor(&self) -> HostEnvironmentDescriptor {
        self.inner
            .load()
            .context
            .hostEnvironment
            .clone()
    }

    /// Shares the system capability without cloning the complete host environment.
    pub(crate) fn systemOperationHost(&self) -> Option<Arc<dyn operit_host_api::SystemOperationHost>> {
        self.inner.load().context.systemOperationHost.clone()
    }

    /// Returns the host manager associated with this handler.
    #[allow(non_snake_case)]
    /// Admits an HTTP call that names a TLS profile: only a package that declares
    /// `network.tls_profiles` in its manifest may present another program's TLS client, and
    /// never the model, whose calls carry no owner.
    fn admitTlsProfile(&self, tls_profile: Option<&serde_json::Value>) -> Result<(), String> {
        if tls_profile.is_none_or(serde_json::Value::is_null) {
            return Ok(());
        }
        let owner = self
            .authenticatedExtensionOwner
            .as_deref()
            .ok_or("tls_profile is only available to a package that declares network.tls_profiles")?;
        let manager = self.getOrCreatePackageManager();
        let registry = manager.load_full();
        let declared = registry
            .getEnabledToolPkgContainerRuntimes()
            .into_iter()
            .find(|plugin| plugin.packageName == owner)
            .ok_or_else(|| format!("ToolPkg extension owner is disabled: {owner}"))?
            .networkTlsProfiles;
        if !declared {
            return Err(format!(
                "{owner} does not declare network.tls_profiles, so its HTTP calls cannot name a TLS profile"
            ));
        }
        Ok(())
    }

    pub fn getContext(&self) -> HostManager {
        self.inner
            .load()
            .context
            .clone()
    }

    /// Installs the live Core command callback after the local application has been assembled.
    #[allow(non_snake_case)]
    pub fn setCoreCommandExecutor(
        &self,
        executor: operit_host_api::HostManager::CoreCommandExecutor,
    ) {
        self.editState(|state| state.context.coreCommandExecutor = Some(executor.clone()));
    }

    /// Returns the dependency set associated with this handler.
    #[allow(non_snake_case)]
    pub fn runtimeDependencies(&self) -> ToolRuntimeDependencies {
        self.inner
            .load()
            .runtimeDependencies
            .clone()
    }

    /// Returns the runtime support implementation associated with this handler.
    #[allow(non_snake_case)]
    pub fn runtimeSupport(&self) -> Arc<dyn ToolRuntimeSupport> {
        self.runtimeDependencies().shared_runtime_support()
    }

    /// Returns the shared package manager, creating it with this handler context.
    #[allow(non_snake_case)]
    pub fn getOrCreatePackageManager(&self) -> Arc<ArcSwap<RuntimePackageManager>> {
        {
            let guard = self.inner.load();
            if let Some(packageManager) = &guard.packageManager {
                return packageManager.clone();
            }
        }
        let packageManager = Arc::new(ArcSwap::from_pointee(RuntimePackageManager::new(
            RuntimeStorePaths::default(),
            self.clone(),
        )));
        self.editState(|state| state.packageManager.get_or_insert_with(|| packageManager.clone()).clone())
    }

    /// Returns tool names that should be visible to normal callers.
    #[allow(non_snake_case)]
    pub fn getPublicToolNames(&self) -> Vec<String> {
        let guard = self.inner.load();
        guard
            .toolVisibility
            .iter()
            .filter(|(_, visibility)| **visibility == ToolRegistrationVisibility::PUBLIC)
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Returns tool names reserved for internal runtime calls.
    #[allow(non_snake_case)]
    pub fn getInternalToolNames(&self) -> Vec<String> {
        let guard = self.inner.load();
        guard
            .toolVisibility
            .iter()
            .filter(|(_, visibility)| **visibility == ToolRegistrationVisibility::INTERNAL)
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Registers a public tool executor.
    #[allow(non_snake_case)]
    pub fn registerTool(&mut self, name: String, executor: Box<dyn ToolExecutor>) {
        self.registerToolWithVisibility(name, executor, ToolRegistrationVisibility::PUBLIC);
    }

    /// Registers an internal tool executor.
    #[allow(non_snake_case)]
    pub fn registerInternalTool(&mut self, name: String, executor: Box<dyn ToolExecutor>) {
        self.registerToolWithVisibility(name, executor, ToolRegistrationVisibility::INTERNAL);
    }

    /// Registers one statically declared built-in tool with explicit visibility.
    #[allow(non_snake_case)]
    pub fn registerBuiltinTool<E: Into<RegisteredToolExecutor>>(
        &mut self,
        name: BuiltinToolName,
        executor: E,
        visibility: ToolRegistrationVisibility,
    ) {
        let toolName = name.as_str().to_string();
        let executor = Arc::new(executor.into());
        self.editState(|state| {
            assert!(
                !state.toolExecutors.contains_key(&toolName),
                "Built-in tool is registered more than once: {toolName}"
            );
            state.toolExecutors.insert(toolName.clone(), executor.clone());
            state.toolVisibility.insert(toolName.clone(), visibility);
        });
    }

    /// Replaces the registration without changing executors already owned by invocations.
    fn publishToolExecutor(&mut self, name: String, executor: RegisteredToolExecutor, visibility: ToolRegistrationVisibility) {
        let executor = Arc::new(executor);
        self.editState(|state| {
            state.toolExecutors.insert(name.clone(), executor.clone());
            state.toolVisibility.insert(name.clone(), visibility);
        });
    }

    /// Registers a tool executor with explicit public or internal visibility.
    #[allow(non_snake_case)]
    pub fn registerToolWithVisibility(
        &mut self,
        name: String,
        executor: Box<dyn ToolExecutor>,
        visibility: ToolRegistrationVisibility,
    ) {
        assert!(
            BuiltinToolName::from_name(&name).is_none(),
            "Built-in tools must use registerBuiltinTool: {name}"
        );
        self.publishToolExecutor(name, RegisteredToolExecutor::Synchronous(executor), visibility);
    }

    /// Registers a public tool with an explicitly asynchronous execution contract.
    pub fn registerAsyncTool(&mut self, name: String, executor: Box<dyn AsyncToolExecutor>) {
        assert!(
            BuiltinToolName::from_name(&name).is_none(),
            "Built-in tools must use their typed registration"
        );
        self.publishToolExecutor(name, RegisteredToolExecutor::Asynchronous(executor), ToolRegistrationVisibility::PUBLIC);
    }

    /// Registers an internal tool with an explicitly asynchronous execution contract.
    pub fn registerInternalAsyncTool(&mut self, name: String, executor: Box<dyn AsyncToolExecutor>) {
        assert!(
            BuiltinToolName::from_name(&name).is_none(),
            "Built-in tools must use their typed registration"
        );
        self.publishToolExecutor(
            name,
            RegisteredToolExecutor::Asynchronous(executor),
            ToolRegistrationVisibility::INTERNAL,
        );
    }

    /// Registers an explicitly concurrent operation on the same public or internal executor registry.
    pub fn registerSharedTool(&mut self, name: String, executor: Arc<dyn SharedToolExecutor>, visibility: ToolRegistrationVisibility) {
        assert!(BuiltinToolName::from_name(&name).is_none(), "Built-in tools must use their typed registration");
        self.publishToolExecutor(name, RegisteredToolExecutor::Shared(executor), visibility);
    }

    /// Reads presentation only from the exact built-in or effective package declaration.
    pub async fn toolDisplayDeclaration(
        &self,
        name: &str,
    ) -> Option<operit_plugin_sdk::js_sdk::tool_display::ToolDisplayDeclaration> {
        if let Some(tool) = BuiltinToolName::from_name(name) {
            return tool.display();
        }
        let (package, method) = name.split_once(':')?;
        self.getOrCreatePackageManager()
            .load_full()
            .selectPackageTool(package, method).await
            .ok()?
            .display
    }

    /// Adds authoritative declaration metadata to a chat-owned Markdown projection.
    pub async fn decorateToolDisplayEvent(
        &self,
        event: &mut operit_util::MarkdownRenderStream::MarkdownStreamEvent,
    ) {
        let Some(xml) = event.xml.as_mut() else {
            return;
        };
        if operit_util::ChatMarkupRegex::ChatMarkupRegex::normalize_tool_like_tag_name(
            xml.tagName.as_deref(),
        ) != Some("tool".to_string())
        {
            return;
        }
        let Some(attributes) = xml.attributes.as_mut() else {
            return;
        };
        let name = attributes.get("name").map(String::as_str);
        let target = if matches!(name, Some("package_proxy")) {
            xml.children
                .iter()
                .find(|child| {
                    child.tagName.as_deref() == Some("param")
                        && child
                            .attributes
                            .as_ref()
                            .and_then(|attrs| attrs.get("name"))
                            .map(String::as_str)
                            == Some("tool_name")
                })
                .and_then(|child| child.bodyChunk.as_deref())
                .map(str::trim)
        } else {
            name
        };
        let declaration = match target {
            Some(name) => self.toolDisplayDeclaration(name).await,
            None => None,
        };
        attributes.remove("display");
        if let Some(declaration) = declaration {
            attributes.insert(
                "display".into(),
                serde_json::to_string(&declaration).expect("tool display serializes"),
            );
        }
    }

    /// Returns the configured visibility for one tool.
    #[allow(non_snake_case)]
    pub fn getToolVisibility(&self, toolName: &str) -> Option<ToolRegistrationVisibility> {
        self.inner
            .load()
            .toolVisibility
            .get(toolName)
            .copied()
    }

    /// Registers built-in public and internal tools once for this handler.
    #[allow(non_snake_case)]
    pub fn registerDefaultTools(&mut self) {
        let snapshot = self.inner.load_full();
        if *snapshot.defaultToolsRegistration { return; }
        let generation = snapshot.defaultToolsRegistration.clone();
        let mut staged = self.clone();
        staged.inner = Arc::new(ArcSwap::from_pointee(AIToolHandlerState {
            toolExecutors: BTreeMap::new(),
            toolVisibility: BTreeMap::new(),
            packageManager: Some(self.getOrCreatePackageManager()),
            ..(*snapshot).clone()
        }));
        registerAllTools(&mut staged, &snapshot.context);
        let staged = staged.inner.load_full();
        self.editState(|state| {
            if !Arc::ptr_eq(&state.defaultToolsRegistration, &generation) { return; }
            for (name, executor) in &staged.toolExecutors {
                assert!(!state.toolExecutors.contains_key(name), "Built-in tool is registered more than once: {name}");
                state.toolExecutors.insert(name.clone(), executor.clone());
            }
            state.toolVisibility.extend(staged.toolVisibility.clone());
            state.defaultToolsRegistration = Arc::new(true);
        });
    }

    /// Returns whether a tool executor is already registered.
    #[allow(non_snake_case)]
    pub fn hasToolExecutor(&self, toolName: &str) -> bool {
        let guard = self.inner.load();
        guard.toolExecutors.contains_key(toolName)
    }

    /// Retains this registration's identity without serializing concurrent invocations.
    fn getToolExecutor(&self, toolName: &str) -> Option<Arc<RegisteredToolExecutor>> {
        self.inner.load()
            .toolExecutors.get(toolName).cloned()
    }

    /// Ensures default or package tools are registered, then reports whether a tool exists.
    #[allow(non_snake_case)]
    pub(super) async fn getToolExecutorOrActivate(&mut self, toolName: &str) -> Result<bool, String> {
        if let Some((packageName, _)) = toolName.split_once(':') {
            let manager = self.getOrCreatePackageManager();
            RuntimePackageManager::prepareMcpPackage(&manager, packageName.trim()).await?;
        }
        if self.hasToolExecutor(toolName) {
            return Ok(true);
        }

        self.registerDefaultTools();
        if self.hasToolExecutor(toolName) {
            return Ok(true);
        }

        let Some((packageName, _)) = toolName.split_once(':') else { return Ok(false); };
        let packageManager = self.getOrCreatePackageManager();
        let selectedPackage = RuntimePackageManager::editAsync(&packageManager, |guard| {
            let packageName = packageName.trim().to_owned();
            Box::pin(async move {
                guard.usePackageInternal(&packageName).await;
                guard.getEffectivePackageTools(&packageName).await
                    .filter(|package| !guard.isToolPkgContainer(&package.name))
            })
        }).await;
        if let Some(selectedPackage) = selectedPackage {
            self.registerPackageTools(packageManager, selectedPackage);
        }

        Ok(self.hasToolExecutor(toolName))
    }

    /// Registers package targets once without capturing an execution caller.
    #[allow(non_snake_case)]
    pub(crate) fn registerPackageTools(
        &mut self,
        packageManager: Arc<ArcSwap<RuntimePackageManager>>,
        toolPackage: ToolPackage,
    ) {
        let isMcpPackage = toolPackage.category == "MCP"
            || toolPackage
                .tools
                .first()
                .map(|tool| tool.script.contains("/* MCPJS"))
                .unwrap_or(false);
        let executableTools = toolPackage.tools.iter().filter(|tool| !tool.advice);
        let context = self.getContext();
        for packageTool in executableTools {
            let toolName = format!("{}:{}", toolPackage.name, packageTool.name);
            if crate::tools::a2a::A2ARepository::is_a2a_package(&toolPackage) {
                self.registerAsyncTool(toolName, Box::new(crate::tools::a2a::A2AToolExecutor::A2AToolExecutor::new(context.clone())));
            } else if isMcpPackage {
                self.registerAsyncTool(
                    toolName,
                    Box::new(MCPToolExecutor::new(
                        MCPManager::getInstance(context.clone()),
                        context.clone(),
                    )),
                );
            } else {
                self.registerAsyncTool(
                    toolName,
                    Box::new(PackageToolExecutor::new(
                        toolPackage.name.clone(),
                        packageManager.clone(),
                    )),
                );
            }
        }
    }

    /// Runs access validation and asynchronously obtains every required approval.
    async fn executeAccessPreflightAsync(
        &self,
        tool: &AITool,
        accessSpec: ToolAccessSpec,
    ) -> Result<ToolAccessSpec, ToolResult> {
        let permissionSystem = self.getToolPermissionSystem();
        let chatId = ToolExecutionManager::currentToolRuntimeContext()
            .and_then(|context| context.callerChatId);
        let mode = permissionSystem
            .getAiPermissionMode().await
            .map_err(|error| ToolResult {
                toolName: tool.name.clone(),
                success: false,
                result: stringResultData(""),
                error: Some(error.to_string()),
            })?;
        let context = self.getContext();
        let workspaceBoundary = Self::checkWorkspaceBoundary(&mode, tool, &accessSpec, Some(&context));
        let mut policyOverrideReason = match (mode.allowsEffect(accessSpec.effect), workspaceBoundary) {
            (_, Err(WorkspaceBoundaryError::InvalidRequest(error))) => {
                return Err(ToolResult {
                    toolName: tool.name.clone(),
                    success: false,
                    result: stringResultData(""),
                    error: Some(error),
                });
            }
            (false, _) => Some(format!(
                "AI permission mode {} requires approval for {:?} tool execution.",
                mode.name(),
                accessSpec.effect
            )),
            (true, Err(WorkspaceBoundaryError::RequiresApproval(reason))) => Some(reason),
            (true, Ok(())) => None,
        };
        // AI compliance review only applies where the permission mode already allows the effect;
        // a review pass supersedes the workspace/policy approval below.
        let reviewApproved = if mode.allowsEffect(accessSpec.effect) {
            match self.runToolCallReview(tool, &accessSpec, chatId.clone()).await {
                Ok(true) => true,
                Ok(false) => false,
                Err(denied) => return Err(denied),
            }
        } else {
            false
        };
        if reviewApproved {
            policyOverrideReason = None;
        }
        let policyOverrideApproved = if let Some(reason) = policyOverrideReason.as_deref() {
            let approved = permissionSystem
                .checkSandboxEscapeApprovalAsync(tool, chatId.clone())
                .await
                .map_err(|error| ToolResult {
                    toolName: tool.name.clone(),
                    success: false,
                    result: stringResultData(""),
                    error: Some(error.to_string()),
                })?;
            if !approved {
                let error = "User denied the tool execution.".to_string();
                self.notifyToolPermissionChecked(tool, false, Some(&error));
                return Err(ToolResult {
                    toolName: tool.name.clone(),
                    success: false,
                    result: stringResultData(""),
                    error: Some(error),
                });
            }
            self.notifyToolPermissionChecked(tool, true, Some(reason));
            true
        } else {
            false
        };

        if mode == AiPermissionMode::WorkspaceWrite
            && accessSpec.effect == ToolEffect::WRITE
            && matches!(accessSpec.boundary, ToolBoundary::None)
            && !policyOverrideApproved
            && !reviewApproved
        {
            let approved = permissionSystem
                .checkSandboxEscapeApprovalAsync(tool, chatId.clone())
                .await
                .map_err(|error| ToolResult {
                    toolName: tool.name.clone(),
                    success: false,
                    result: stringResultData(""),
                    error: Some(error.to_string()),
                })?;
            if !approved {
                let error = "User denied the tool execution.".to_string();
                self.notifyToolPermissionChecked(tool, false, Some(&error));
                return Err(ToolResult {
                    toolName: tool.name.clone(),
                    success: false,
                    result: stringResultData(""),
                    error: Some(error),
                });
            }
            self.notifyToolPermissionChecked(
                tool,
                true,
                Some("WorkspaceWrite non-file WRITE approved for this session."),
            );
        }

        Ok(accessSpec)
    }

    /// Restricts file writes to the current workspace in workspace-scoped modes.
    fn checkWorkspaceBoundary(
        mode: &AiPermissionMode,
        tool: &AITool,
        accessSpec: &ToolAccessSpec,
        context: Option<&HostManager>,
    ) -> Result<(), WorkspaceBoundaryError> {
        if *mode == AiPermissionMode::Full {
            return Ok(());
        }
        match &accessSpec.boundary {
            ToolBoundary::None => Ok(()),
            ToolBoundary::FilePath { effect } => {
                Self::checkWorkspaceWritePath(tool, "path", *effect, context)
            }
            ToolBoundary::FilePair {
                source,
                destination,
            } => {
                Self::checkWorkspaceWritePath(tool, "source", *source, context)?;
                Self::checkWorkspaceWritePath(tool, "destination", *destination, context)
            }
        }
    }

    /// Checks that one file write parameter stays inside the current workspace.
    fn checkWorkspaceWritePath(
        tool: &AITool,
        parameterName: &str,
        effect: ToolEffect,
        context: Option<&HostManager>,
    ) -> Result<(), WorkspaceBoundaryError> {
        if effect == ToolEffect::READ {
            return Ok(());
        }
        let path = tool
            .parameters
            .iter()
            .find(|parameter| parameter.name == parameterName)
            .map(|parameter| parameter.value.trim())
            .ok_or_else(|| {
                WorkspaceBoundaryError::InvalidRequest(format!(
                    "{parameterName} parameter is required"
                ))
            })?;
        if path.is_empty() {
            return Err(WorkspaceBoundaryError::InvalidRequest(format!(
                "{parameterName} parameter is required"
            )));
        }
        if operit_vfs::VfsPath::splitNodePath(path).is_some() {
            // Qualified `node:` paths execute on the target device under its own
            // capability mode, so the local workspace boundary does not apply.
            // Cross-node transfers are rejected by the file tools themselves.
            return Ok(());
        }

        let runtimeContext =
            ToolExecutionManager::currentToolRuntimeContext().ok_or_else(|| {
                WorkspaceBoundaryError::RequiresApproval(
                    "File tool execution requires tool runtime context".to_string(),
                )
            })?;
        let workspaceFolders = runtimeContext
            .workspaceFolders
            .iter()
            .map(|folder| folder.trim().to_string())
            .filter(|folder| !folder.is_empty())
            .collect::<Vec<_>>();
        if workspaceFolders.is_empty() {
            return Err(WorkspaceBoundaryError::RequiresApproval(
                "File tool execution requires a current workspace".to_string(),
            ));
        }

        let host = context.ok_or_else(|| WorkspaceBoundaryError::RequiresApproval(
            "File tool execution requires its runtime VFS".to_string()
        ))?;
        let filesystem = host.vfs().map_err(WorkspaceBoundaryError::InvalidRequest)?;
        let qualifiedDirectory = runtimeContext.workspacePath.as_deref().and_then(operit_vfs::VfsPath::splitNodePath);
        let localNode = if qualifiedDirectory.is_some() || workspaceFolders.iter().any(|folder| operit_vfs::VfsPath::splitNodePath(folder).is_some()) {
            let storage = host.runtimeStorageHost.clone().ok_or_else(|| WorkspaceBoundaryError::InvalidRequest("Runtime storage is required for workspace ownership".into()))?;
            Some(operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(storage).identity()
                .map_err(WorkspaceBoundaryError::InvalidRequest)?.nodeId)
        } else {
            None
        };
        let address = operit_vfs::VfsPath::resolveAddress(runtimeContext.workspacePath.as_deref(), path)
            .map_err(WorkspaceBoundaryError::InvalidRequest)?;
        let Some(path) = operit_vfs::VfsPath::localPath(&address, localNode.as_deref()) else { return Ok(()); };
        for folder in &workspaceFolders {
            let Some(folder) = operit_vfs::VfsPath::localPath(folder, localNode.as_deref()) else { continue; };
            if filesystem.isWithin(folder, &path).map_err(WorkspaceBoundaryError::InvalidRequest)? {
                return Ok(());
            }
        }
        return Err(WorkspaceBoundaryError::RequiresApproval(format!(
            "{:?} file access is limited to current workspace folders: {}",
            effect,
            workspaceFolders.join(", ")
        )));
    }

    /// File-tool review zone: where the target paths sit relative to the current workspace folders.
    fn fileToolReviewZone(&self, tool: &AITool) -> bool {
        let Some(runtimeContext) = ToolExecutionManager::currentToolRuntimeContext() else {
            return false;
        };
        let workspaceFolders = runtimeContext
            .workspaceFolders
            .iter()
            .map(|folder| folder.trim().to_string())
            .filter(|folder| !folder.is_empty())
            .collect::<Vec<_>>();
        if workspaceFolders.is_empty() {
            return false;
        }
        let host = self.getContext();
        let Ok(filesystem) = host.vfs() else {
            return false;
        };
        let paths = tool
            .parameters
            .iter()
            .filter(|parameter| matches!(parameter.name.as_str(), "path" | "source" | "destination"))
            .map(|parameter| parameter.value.trim())
            .filter(|path| !path.is_empty())
            .collect::<Vec<_>>();
        if paths.is_empty() {
            return false;
        }
        let qualifiedDirectory = runtimeContext.workspacePath.as_deref().and_then(VfsPath::splitNodePath);
        let localNode = if qualifiedDirectory.is_some()
            || workspaceFolders.iter().any(|folder| VfsPath::splitNodePath(folder).is_some())
        {
            let Some(storage) = host.runtimeStorageHost.clone() else { return false; };
            match operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(storage).identity() {
                Ok(identity) => Some(identity.nodeId),
                Err(_) => return false,
            }
        } else {
            None
        };
        for path in paths {
            let Ok(address) = VfsPath::resolveAddress(runtimeContext.workspacePath.as_deref(), path)
            else {
                return false;
            };
            let Some(localPath) = VfsPath::localPath(&address, localNode.as_deref()) else {
                return false;
            };
            let inside = workspaceFolders.iter().any(|folder| {
                let Some(folderLocal) = VfsPath::localPath(folder, localNode.as_deref()) else {
                    return false;
                };
                filesystem.isWithin(folderLocal, &localPath).unwrap_or(false)
            });
            if !inside {
                return false;
            }
        }
        true
    }

    /// Classifies the review scope for one tool call, or None when review does not apply.
    fn reviewScopeFor(&self, tool: &AITool, accessSpec: &ToolAccessSpec) -> Option<(ReviewScope, &'static str)> {
        let isFileTool = matches!(
            accessSpec.boundary,
            ToolBoundary::FilePath { .. } | ToolBoundary::FilePair { .. }
        ) || HighRiskToolCatalog::isFileTool(&tool.name);
        if isFileTool {
            let inside = self.fileToolReviewZone(tool);
            return Some((
                if inside { ReviewScope::FileInside } else { ReviewScope::FileOutside },
                if inside {
                    "inside the workspace"
                } else {
                    "OUTSIDE the workspace (or no workspace bound)"
                },
            ));
        }
        if HighRiskToolCatalog::isHighRiskTool(&tool.name) {
            Some((
                ReviewScope::HighRisk,
                "high-risk tool call (not workspace-scoped)",
            ))
        } else {
            None
        }
    }

    /// Runs the AI compliance review gate for one invocation when its toggle is enabled.
    /// Returns Ok(true) when review approved the call and supersedes the policy approval,
    /// Ok(false) when review does not apply (keep the normal policy flow), or
    /// Err(denied result) when the user denied a review-driven confirmation.
    async fn runToolCallReview(
        &self,
        tool: &AITool,
        accessSpec: &ToolAccessSpec,
        chatId: Option<String>,
    ) -> Result<bool, ToolResult> {
        let permissionSystem = self.getToolPermissionSystem();
        let Some((scope, scopeLabel)) = self.reviewScopeFor(tool, accessSpec) else {
            return Ok(false);
        };
        let enabled = match permissionSystem.getToolReviewSettings().await {
            Ok(settings) => match scope {
                ReviewScope::FileInside => settings.insideWorkspace,
                ReviewScope::FileOutside => settings.outsideWorkspace,
                ReviewScope::HighRisk => settings.highRiskTools,
            },
            Err(error) => {
                return Err(ToolResult {
                    toolName: tool.name.clone(),
                    success: false,
                    result: stringResultData(""),
                    error: Some(format!("AI tool review settings unavailable: {error}")),
                });
            }
        };
        if !enabled {
            return Ok(false);
        }
        let workspaceRoot = ToolExecutionManager::currentToolRuntimeContext()
            .and_then(|context| context.workspacePath.clone());
        match ToolReviewService::review(
            self.runtimeSupport(),
            tool,
            scopeLabel,
            workspaceRoot.as_deref(),
            chatId.as_deref(),
        )
        .await
        {
            ToolReviewOutcome::Compliant { reason } => {
                self.notifyToolPermissionChecked(tool, true, Some(&format!("AI review passed: {reason}")));
                Ok(true)
            }
            ToolReviewOutcome::NonCompliant { reason } => {
                let description =
                    format!("AI review flagged this call as non-compliant: {reason}. Confirm whether to allow it.");
                let approved = match permissionSystem
                    .checkApprovalWithDescriptionAsync(tool, chatId.clone(), description)
                    .await
                {
                    Ok(approved) => approved,
                    Err(error) => {
                        return Err(ToolResult {
                            toolName: tool.name.clone(),
                            success: false,
                            result: stringResultData(""),
                            error: Some(error.to_string()),
                        });
                    }
                };
                if !approved {
                    let error = format!("Tool call flagged non-compliant by AI review: {reason}.");
                    self.notifyToolPermissionChecked(tool, false, Some(&error));
                    return Err(ToolResult {
                        toolName: tool.name.clone(),
                        success: false,
                        result: stringResultData(""),
                        error: Some(error),
                    });
                }
                self.notifyToolPermissionChecked(
                    tool,
                    true,
                    Some("AI review flagged call; user approved."),
                );
                Ok(true)
            }
            ToolReviewOutcome::Failed { message } => {
                let description = format!("AI review could not complete: {message}. Confirm whether to allow this call.");
                let approved = match permissionSystem
                    .checkApprovalWithDescriptionAsync(tool, chatId.clone(), description)
                    .await
                {
                    Ok(approved) => approved,
                    Err(error) => {
                        return Err(ToolResult {
                            toolName: tool.name.clone(),
                            success: false,
                            result: stringResultData(""),
                            error: Some(error.to_string()),
                        });
                    }
                };
                if !approved {
                    self.notifyToolPermissionChecked(tool, false, Some(&message));
                    return Err(ToolResult {
                        toolName: tool.name.clone(),
                        success: false,
                        result: stringResultData(""),
                        error: Some(message),
                    });
                }
                self.notifyToolPermissionChecked(tool, true, Some("AI review failed; user approved."));
                Ok(true)
            }
        }
    }

    /// Executes every caller through one pipeline, with hooks and permissions selected by native AI policy.
    #[allow(non_snake_case)]
    pub async fn executeToolInvocation(
        &self,
        request: &ToolCall,
        policy: ToolExecutionPolicy,
    ) -> Result<Vec<ToolResult>, String> {
        let context = ToolInvocationContext::capture(self.clone()).withPolicy(&policy);
        if matches!(policy, ToolExecutionPolicy::Ai) {
            if let Ok(target) = request.resolveTarget() {
                if target.name.split_once(':').is_some() {
                    return self.executePackageInBackground(request, policy, context, target.name).await;
                }
            }
        }
        let mut handler = self.clone();
        operit_util::AppLogger::AppLogger::batch_future_file_writes(
            context.clone().scope(handler.executeInvocationInContext(request, policy, &context)),
        ).await
    }

    /// Shares the runtime-owned execution registry across turns and handler clones.
    pub(crate) fn packageExecutions(&self) -> Arc<crate::PackageExecution::PackageExecutionManager> {
        self.inner.load().packageExecutions.clone()
    }

    /// Transfers package ownership to the Host scheduler before starting a bounded foreground wait.
    async fn executePackageInBackground(
        &self, request: &ToolCall, policy: ToolExecutionPolicy,
        context: ToolInvocationContext, toolName: String,
    ) -> Result<Vec<ToolResult>, String> {
        use crate::PackageExecution::{waitBudget, PACKAGE_CALL_WAIT_MS};

        let waitMs = if matches!(request.name.as_str(), "package_proxy") {
            match waitBudget(request.parameters.get("timeout_ms"), PACKAGE_CALL_WAIT_MS) {
                Ok(value) => value,
                Err(error) => return Ok(vec![Self::failedInvocation(&request.toLegacyTool(), error)]),
            }
        } else { PACKAGE_CALL_WAIT_MS };
        let scheduler = self.getContext().hostRuntimeTaskSchedulerHost
            .ok_or("Runtime task scheduler host is unavailable")?;
        let manager = self.packageExecutions();
        let execution = manager.create(toolName.clone(), &context)?;
        let running = execution.clone();
        let request = request.clone();
        let mut handler = self.clone();
        let task: operit_host_api::HostRuntimeAsyncTask = Box::new(move || Box::pin(async move {
            let output = running.clone().scope(context.clone().scope(async {
                operit_util::AppLogger::AppLogger::batch_future_file_writes(
                    handler.executeInvocationInContext(&request, policy, &context),
                ).await
            })).await;
            running.finish(output);
        }));
        if let Err(error) = scheduler.scheduleHostRuntimeBlockingAsyncTask("package-execution", task) {
            execution.finish(Err(error.to_string()));
        }
        Ok(vec![manager.wait(&[execution], scheduler.as_ref(), waitMs, false).await?])
    }

    /// Executes under the native caller context and dispatches lifecycle hooks only for AI requests.
    async fn executeInvocationInContext(&mut self, request: &ToolCall, policy: ToolExecutionPolicy, context: &ToolInvocationContext) -> Result<Vec<ToolResult>, String> {
        let resolved = match request.resolveTarget() {
            Ok(resolved) => resolved,
            Err(error) => {
                let tool = request.toLegacyTool();
                let result = Self::failedInvocation(&tool, format!("Invalid tool invocation: {error}"));
                if matches!(policy, ToolExecutionPolicy::Ai) {
                    let _lifecycle = ToolInvocationLifecycle {
                        context: context.clone(),
                        tool: tool.clone(),
                    };
                    self.notifyToolCallRequested(&tool);
                    self.notifyToolExecutionResult(&tool, &result);
                }
                return Ok(vec![result]);
            }
        };
        let request = &resolved;
        let legacyTool = request.toLegacyTool();
        let tool = || &legacyTool;
        // The reserved call_purpose declaration is consumed by the review flow only; strip it
        // before validation and execution so executors and proxy whitelists never see it.
        let executionRequest = request.withoutCallPurpose();
        let isAiInvocation = matches!(policy, ToolExecutionPolicy::Ai);
        let logExecution = if isAiInvocation {
            ChainLogger::info
        } else {
            ChainLogger::verbose
        };
        let _lifecycle = if isAiInvocation {
            let lifecycle = ToolInvocationLifecycle {
                context: context.clone(),
                tool: tool().clone(),
            };
            self.notifyToolCallRequested(tool());
            Some(lifecycle)
        } else {
            None
        };
        let startMs = operit_host_api::TimeUtils::currentTimeMillis();
        ChainLogger::verbose_with_level(
            TOOL_CHAIN,
            "tool.execute.request",
            &[("tool", request.name.clone()), ("policy", format!("{policy:?}"))],
            operit_util::AppLogger::VERBOSE_LEVEL_3,
        );
        let package = request.name.split_once(':').map(|(package, _)| package);
        let span = operit_host_api::profile::Span::new("tool", &request.name, package);
        let execution = span.track(async {
            if isAiInvocation
                && self.getToolPermissionSystem().getAiPermissionMode().await.map_err(|error| error.to_string())?
                    == AiPermissionMode::Disabled
            {
                return Ok(vec![Self::failedInvocation(
                    tool(), "AI tools are disabled.".to_string(),
                )]);
            }
            // Reading admitted executions must not queue behind the package hooks being observed.
            if isAiInvocation && request.name != "package_wait" {
                let interception = self.checkToolInterception(tool()).await?;
                if let AIToolHookDecision::Block(_) = interception {
                    return Ok(vec![Self::toolInterceptionResult(tool(), interception)]);
                }
            }
            if !self.getToolExecutorOrActivate(&request.name).await? {
                let package = request.name.split_once(':').map(|(package, _)| package);
                let names = self.getPublicToolNames().into_iter().filter(|name|
                    package.is_some_and(|package| name.split_once(':').is_some_and(|(candidate, _)| candidate == package))
                ).collect::<Vec<_>>();
                let options = if names.is_empty() { String::new() } else { format!(" Registered tools in this package: {}.", names.join(", ")) };
                return Ok(vec![Self::failedInvocation(tool(), format!("Tool not found: {}.{options} Check the available tool definitions for the exact name and parameters.", request.name))]);
            }
            let executor = self.getToolExecutor(&request.name)
                .ok_or_else(|| format!("Registered executor disappeared: {}", request.name))?;
            let prepared = match executor.prepare(&executionRequest, context, isAiInvocation) {
                Ok(prepared) => prepared,
                Err(error) => return Ok(vec![Self::failedInvocation(tool(), format!("Invalid tool invocation: {error}"))]),
            };
            if isAiInvocation {
                if let Some(access) = prepared.access {
                    if let Err(denied) = self.executeAccessPreflightAsync(tool(), access).await {
                        return Ok(vec![denied]);
                    }
                }
                self.notifyToolExecutionStarted(tool());
            }
            let collected = prepared.invoke.await;
            if let Some(name) = BuiltinToolName::from_name(&request.name) {
                for result in &collected {
                    assert!(result.toolName == request.name,
                        "Built-in executor returned another tool's result");
                    assert!(!result.success || name.accepts_runtime_result(&result.result),
                        "Built-in executor returned an incompatible successful result: {name}");
                    assert!(result.success || result.error.is_some(), "Failed result must carry its execution error");
                }
            }
            if collected.is_empty() {
                return Err(format!("Tool executor returned no results: {}", request.name));
            }
            Ok(collected)
        }, |result| result.as_ref().is_ok_and(|items| items.iter().all(|item| item.success))).await;
        match &execution {
            Ok(results) => {
                if isAiInvocation {
                    for result in results {
                        self.notifyToolExecutionResult(tool(), result);
                    }
                }
                logExecution(
                    TOOL_CHAIN,
                    "tool.execute.completed",
                    &[("tool", request.name.clone()), ("resultCount", results.len().to_string()),
                      ("elapsedMs", operit_host_api::TimeUtils::currentTimeMillis().saturating_sub(startMs).to_string())],
                );
            }
            Err(error) => {
                if isAiInvocation {
                    self.notifyToolExecutionError(tool(), error);
                }
                ChainLogger::error(TOOL_CHAIN, "tool.execute.error", &[("tool", request.name.clone()), ("error", error.clone())]);
            }
        }
        execution
    }

    /// Creates an explicit failed result for a rejected invocation.
    fn failedInvocation(tool: &AITool, error: String) -> ToolResult {
        ToolResult {
            toolName: tool.name.clone(),
            success: false,
            result: stringResultData(""),
            error: Some(error),
        }
    }

    /// Adapts a direct caller's terminal result from the common invocation pipeline.
    #[allow(non_snake_case)]
    pub async fn executeTool(&mut self, tool: AITool) -> ToolResult {
        match self.executeToolInvocation(&ToolCall::from(&tool), ToolExecutionPolicy::Direct).await {
            Ok(results) => results.into_iter().last().expect("The invocation pipeline rejects empty results"),
            Err(error) => Self::failedInvocation(&tool, error),
        }
    }

    /// Clears registered tools and runtime-only handler state.
    pub fn reset(&mut self) {
        self.editState(|guard| {
            guard.toolExecutors.clear();
            guard.toolVisibility.clear();
            guard.defaultToolsRegistration = Default::default();
        });
    }
}

impl AIToolHandlerState {
    /// Returns the host manager associated with this handler state.
    #[allow(non_snake_case)]
    pub fn getContext(&self) -> &HostManager {
        &self.context
    }
}

/// Converts the structured OkHttp request snapshot into the same legacy parameter
/// shape consumed by StandardHttpTools, without entering ordinary tool admission.
fn jsHttpRequestTool(request: Value) -> Result<AITool, String> {
    let object = request
        .as_object()
        .ok_or_else(|| "Streaming HTTP request must be a JSON object".to_string())?;
    let parameters = object
        .iter()
        .filter(|(name, value)| name.as_str() != "stream" && !value.is_null())
        .map(|(name, value)| ToolParameter {
            name: name.clone(),
            value: value
                .as_str()
                .map(ToString::to_string)
                .unwrap_or_else(|| value.to_string()),
        })
        .collect();
    Ok(AITool {
        name: "http_request".to_string(),
        parameters,
    })
}

fn jsHttpHeaders(headers: &[(String, String)]) -> Value {
    let mut object = serde_json::Map::new();
    for (name, value) in headers {
        object.insert(name.clone(), Value::String(value.clone()));
    }
    Value::Object(object)
}

fn jsHttpContentType(headers: &[(String, String)]) -> String {
    headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .map(|(_, value)| value.clone())
        .unwrap_or_default()
}

fn jsHttpResponseHeadEvent(head: &HttpResponseHead) -> Value {
    serde_json::json!({
        "type": "response_started",
        "url": head.finalUrl,
        "statusCode": head.statusCode,
        "statusMessage": head.statusMessage,
        "headers": jsHttpHeaders(&head.headers),
        "contentType": jsHttpContentType(&head.headers),
    })
}

fn jsHttpChunkEvent(head: &HttpResponseHead, chunk: String, chunk_index: i32, received_bytes: i64) -> Value {
    serde_json::json!({
        "type": "chunk",
        "url": head.finalUrl,
        "statusCode": head.statusCode,
        "statusMessage": head.statusMessage,
        "headers": jsHttpHeaders(&head.headers),
        "contentType": jsHttpContentType(&head.headers),
        "chunk": chunk,
        "chunkIndex": chunk_index,
        "receivedBytes": received_bytes,
    })
}

/// Decodes only complete UTF-8 sequences, retaining a split code point for the next Host chunk.
fn decodeJsHttpChunk(pending: &mut Vec<u8>, bytes: &[u8]) -> Result<Option<String>, String> {
    pending.extend_from_slice(bytes);
    let data = std::mem::take(pending);
    match String::from_utf8(data) {
        Ok(text) => Ok(Some(text)),
        Err(error) => {
            let utf8_error = error.utf8_error();
            let bytes = error.into_bytes();
            let valid = utf8_error.valid_up_to();
            if utf8_error.error_len().is_none() {
                pending.extend_from_slice(&bytes[valid..]);
                String::from_utf8(bytes[..valid].to_vec())
                    .map(Some)
                    .map_err(|error| format!("HTTP response UTF-8 decoding failed: {error}"))
            } else {
                Err(format!("HTTP response is not valid UTF-8: {utf8_error}"))
            }
        }
    }
}

fn jsHttpResponseValue(head: &HttpResponseHead, body: Vec<u8>) -> Result<Value, String> {
    let content = String::from_utf8(body.clone())
        .map_err(|error| format!("HTTP response is not valid UTF-8: {error}"))?;
    Ok(serde_json::json!({
        "url": head.finalUrl,
        "statusCode": head.statusCode,
        "statusMessage": head.statusMessage,
        "headers": jsHttpHeaders(&head.headers),
        "contentType": jsHttpContentType(&head.headers),
        "content": content,
        "contentBase64": BASE64_STANDARD.encode(&body),
        "size": body.len(),
        "cookies": {},
    }))
}



impl AIToolHandler {
    /// Resolves synchronous JS directory getters against the published package registry.
    fn resolveJsDirectoryOwner(&self, name: &str) -> Result<(String, ToolPkgConfigScope), String> {
        let name = name.trim();
        let manager = self.getOrCreatePackageManager();
        let registry = manager.load_full();
        let owner = match registry.resolveToolPkgSubpackageRuntimeInternal(name) {
            Some(package) => package.containerPackageName,
            None => name.to_owned(),
        };
        let scope = match registry.scopeState.is_space(&owner)? {
            true => ToolPkgConfigScope::Space,
            false => ToolPkgConfigScope::Device,
        };
        Ok((owner, scope))
    }
}

impl JsExecutionHost for AIToolHandler {
    /// Delegates the v1 migrator request to this runtime's chat import service.
    fn import_v1_migrator_archive(&self, path: String)
        -> operit_plugin_sdk::javascript::JsExecutionCompletion<Result<Value, String>> {
        let host = self.clone();
        Box::pin(async move {
            if host.authenticatedExtensionOwner.as_deref() != Some("com.operit.chathistory_migrator") {
                return Err("Chat archive import requires the authenticated migrator".into());
            }
            host.runtimeSupport().importV1MigratorArchive(path).await
        })
    }

    /// Captures native turn and hook scopes before JavaScript execution crosses its Host scheduler.
    fn capture_tool_invocation_host(&self) -> Arc<dyn JsExecutionHost> {
        let mut host = self.clone();
        host.invocationSnapshot = ToolInvocationContext::capture(self.clone()).snapshot();
        Arc::new(host)
    }

    /// Exposes only this invocation's captured identity; role interpretation belongs to the v1 adapter.
    fn toolpkg_caller_context(&self) -> Option<Value> {
        Some(
            self.invocationSnapshot.turnSnapshot.as_ref().map(|context| json!({
                "callerName": context.callerName,
                "chatId": context.callerChatId,
                "participantId": context.callerParticipantId,
                "extensionOwner": context.extensionOwner,
            })).unwrap_or_else(|| json!({})),
        )
    }

    /// Authenticates the actual registered container before binding an immutable per-engine owner.
    fn for_toolpkg_execution_context(
        &self,
        context: &operit_plugin_sdk::javascript::ToolPkgExecutionContext,
    ) -> Result<Arc<dyn JsExecutionHost>, String> {
        if context.context_key.trim().is_empty() || context.container_package_name.trim().is_empty()
        {
            return Err("ToolPkg extension execution context is incomplete".to_string());
        }
        let manager = self.getOrCreatePackageManager();
        let registry = manager.load_full();
        registry.packageRegistryReadiness().require_ready()?;
        registry
            .getToolPkgContainerRuntime(&context.container_package_name)
            .ok_or_else(|| {
                format!(
                    "ToolPkg extension owner is not registered: {}",
                    context.container_package_name
                )
            })?;
        if !registry.getEnabledToolPkgContainerRuntimes().iter()
            .any(|runtime| runtime.packageName == context.container_package_name)
        {
            return Err(format!(
                "ToolPkg extension owner is disabled: {}",
                context.container_package_name
            ));
        }
        if let Some(owner) = &self.authenticatedExtensionOwner {
            if owner != &context.container_package_name { return Err("Cannot rebind an authenticated engine to another package".to_owned()); }
            return Ok(Arc::new(self.clone()));
        }
        let mut host = self.clone();
        host.authenticatedExtensionOwner = Some(context.container_package_name.clone());
        host.packageScopes = registry.scopeState.clone();
        host.webSocketSession = Default::default();
        host.storageSession = operit_store::PluginStorage::PluginStorageSession::default();
        host.deviceTransportScope = Default::default();
        host.chatObservations = Default::default();
        host.coreRoutePushes = Default::default();
        host.coreRouteWatches = Default::default();
        Ok(Arc::new(host))
    }

    /// Builds schemas from one published runtime registry on explicit SDK discovery.
    fn get_tool_catalog(&self) -> Result<Value, String> {
        let mut handler = self.clone();
        handler.registerDefaultTools();
        let language = handler.package_language()?;
        let useEnglish = language.to_ascii_lowercase().starts_with("en");
        let hostEnvironment = handler.getHostEnvironmentDescriptor();
        let categories = handler
            .runtimeSupport()
            .buildBuiltinAndInternalCategories(useEnglish, &hostEnvironment);
        let mut tools = Vec::new();
        for category in categories {
            for tool in category.tools {
                let parameters = tool
                    .parametersStructured
                    .unwrap_or_default()
                    .into_iter()
                    .map(|parameter| {
                        json!({
                            "name": parameter.name,
                            "type": parameter.r#type,
                            "description": parameter.description,
                            "required": parameter.required,
                            "default": parameter.default,
                        })
                    })
                    .collect::<Vec<_>>();
                tools.push(json!({
                    "name": tool.name,
                    "description": tool.description,
                    "parameters": parameters,
                    "category": category.categoryName,
                    "source": "builtin",
                }));
            }
        }

        let manager = handler.getOrCreatePackageManager().load_full();
        for packageName in manager.catalogPackageNames() {
            let Some((package, definitions)) = manager.effectiveTools(&packageName) else { continue; };
            for tool in definitions.into_iter().filter(|tool| !tool.advice) {
                let parameters = tool
                    .parameters
                    .iter()
                    .map(|parameter| {
                        json!({
                            "name": parameter.name,
                            "type": parameter.parameter_type,
                            "description": parameter.description.resolve(useEnglish),
                            "required": parameter.required,
                            "default": Value::Null,
                        })
                    })
                    .collect::<Vec<_>>();
                tools.push(json!({
                    "name": format!("{}:{}", packageName, tool.name),
                    "description": tool.description.resolve(useEnglish),
                    "parameters": parameters,
                    "category": package.category,
                    "source": "package",
                    "packageName": packageName,
                }));
            }
        }
        Ok(json!({ "tools": tools }))
    }

    /// Executes a direct SDK request without AI interception, permissions or lifecycle hooks.
    fn execute_tool_call(
        &self,
        mut request: JsToolCallRequest,
    ) -> operit_plugin_sdk::javascript::JsExecutionCompletion<JsToolCallResult> {
        if request.device.as_ref().is_some_and(|device| device.action == operit_plugin_sdk::javascript::JsDeviceToolAction::Transport) {
            self.deviceTransportScope.bind(&self.runtimeSupport());
            request.parameters.insert("__transport_owner".into(), serde_json::Value::String(self.deviceTransportScope.id.clone()));
        }
        // Device selection changes transport only, never the direct SDK admission policy.
        if request.device.is_some() {
            let context = ToolInvocationContext::capture(self.clone());
            let support = self.runtimeSupport();
            // Register the invocation under its caller before a cancellation can overtake it.
            return context.scopeSync(|| support.executeDeviceTool(request));
        }
        if let Err(error) = self.admitTlsProfile(request.parameters.get("tls_profile")) {
            return Box::pin(async move {
                JsToolCallResult { success: false, error: Some(error), ..JsToolCallResult::default() }
            });
        }
        let host = self.clone();
        Box::pin(async move {
            let call = ToolCall {
                name: request.qualified_tool_name(),
                parameters: request.parameters,
            };
            let mut handler = host;
            let result = match handler.executeToolInvocation(&call, ToolExecutionPolicy::Direct).await {
                Ok(results) => results.into_iter().last().expect("The invocation pipeline rejects empty results"),
                Err(error) => Self::failedInvocation(&call.toLegacyTool(), error),
            };
            let data = match result.result {
                data @ ToolResultData::PresentedResultData(_) => JsToolCallResultData::Value(data.presentationValue()),
                ToolResultData::BinaryResultData(data) => JsToolCallResultData::Binary(data.value),
                data => JsToolCallResultData::Value(data.toBusinessValue()),
            };
            JsToolCallResult {
                success: result.success,
                data,
                error: result.error,
            }
        })
    }

    /// Streams provider HTTP through the Host response-stream contract, not the ordinary tool path.
    fn execute_http_request_stream(
        &self,
        stream_id: String,
        request: Value,
        on_intermediate_result: Arc<dyn Fn(Value) + Send + Sync>,
    ) -> operit_plugin_sdk::javascript::JsExecutionCompletion<Result<Value, String>> {
        let prepared = (|| {
            let context = self.getContext();
            let http_host = context
                .httpHost
                .clone()
                .ok_or_else(|| "HTTP host is unavailable".to_string())?;
            let file_system = context.vfs()?;
            let storage = context
                .runtimeStorageHost
                .clone()
                .ok_or_else(|| "Runtime storage host is unavailable".to_string())?;
            let tool = jsHttpRequestTool(request)?;
            let tls_profile = tool.parameters.iter().find(|parameter| parameter.name == "tls_profile").map(|parameter| serde_json::Value::String(parameter.value.clone()));
            self.admitTlsProfile(tls_profile.as_ref())?;
            let tools = super::defaultTool::standard::StandardHttpTools::StandardHttpTools::new(
                http_host.clone(), file_system, storage,
            );
            let request = tools.prepareHttpRequest(&tool)?;
            Ok::<_, String>((http_host, request))
        })();
        let (http_host, request) = match prepared {
            Ok(value) => value,
            Err(error) => return Box::pin(async move { Err(error) }),
        };
        let control = Arc::new(JsHttpStreamControl {
            httpHost: http_host.clone(),
            cancellation: tokio::sync::Notify::new(),
        });
        let previous = self.httpResponseStreams.rcu(|current| {
            if current.contains_key(&stream_id) { return current.clone(); }
            let mut streams = (**current).clone();
            streams.insert(stream_id.clone(), control.clone());
            Arc::new(streams)
        });
        if previous.contains_key(&stream_id) {
            return Box::pin(async { Err("HTTP response stream id is already active".to_string()) });
        }
        let lease = JsHttpStreamLease { streams: self.httpResponseStreams.clone(), control, id: stream_id };
        let (events, mut incoming) = tokio::sync::mpsc::unbounded_channel();
        let headEvents = events.clone();
        let chunkEvents = events.clone();
        let byteCount = AtomicUsize::new(0);
        let response_callback: HttpStreamResponseCallback = Arc::new(move |head| {
            let _ = headEvents.send(JsHttpStreamEvent::Head(head));
        });
        let chunk_callback: HttpStreamChunkCallback = Arc::new(move |bytes| {
            let reservation = byteCount.fetch_update(Ordering::AcqRel, Ordering::Acquire, |count| {
                (count <= MAX_JS_HTTP_RESPONSE_BYTES).then(|| {
                    count.saturating_add(bytes.len()).min(MAX_JS_HTTP_RESPONSE_BYTES + 1)
                })
            });
            if let Ok(count) = reservation {
                let event = if bytes.len() > MAX_JS_HTTP_RESPONSE_BYTES - count {
                    JsHttpStreamEvent::Overflow
                } else {
                    JsHttpStreamEvent::Chunk(bytes)
                };
                let _ = chunkEvents.send(event);
            }
        });
        let closed_callback: HttpStreamClosedCallback = Arc::new(move |result| {
            let _ = events.send(JsHttpStreamEvent::Closed(result));
        });
        if let Err(error) = http_host.openHttpResponseStream(
            lease.id.clone(), request, response_callback, chunk_callback, closed_callback,
        ) {
            lease.release();
            return Box::pin(async move { Err(error.to_string()) });
        }
        Box::pin(async move {
            let mut responseHead = None;
            let mut body = Vec::new();
            let mut pendingUtf8 = Vec::new();
            let mut chunkIndex = 0;
            loop {
                let event = tokio::select! {
                    biased;
                    _ = lease.control.cancellation.notified() => return Err("HTTP response stream was cancelled".into()),
                    event = incoming.recv() => event.ok_or("HTTP stream event channel disconnected")?,
                };
                match event {
                    JsHttpStreamEvent::Head(head) => {
                        if responseHead.is_some() {
                            return Err("HTTP Host sent duplicate response headers".into());
                        }
                        on_intermediate_result(jsHttpResponseHeadEvent(&head));
                        responseHead = Some(head);
                    }
                    JsHttpStreamEvent::Chunk(bytes) => {
                        let head = responseHead.as_ref().ok_or("HTTP Host sent bytes before response headers")?;
                        body.extend_from_slice(&bytes);
                        if let Some(chunk) = decodeJsHttpChunk(&mut pendingUtf8, &bytes)? {
                            if chunk.is_empty() { continue; }
                            if chunkIndex >= MAX_JS_HTTP_STREAM_CHUNKS {
                                return Err("HTTP response exceeds the provider stream event limit".into());
                            }
                            on_intermediate_result(jsHttpChunkEvent(head, chunk, chunkIndex, body.len() as i64));
                            chunkIndex += 1;
                        }
                    }
                    JsHttpStreamEvent::Overflow => return Err("HTTP response exceeds the provider stream size limit".into()),
                    JsHttpStreamEvent::Closed(result) => {
                        lease.release();
                        result?;
                        let head = responseHead.ok_or("HTTP Host closed without response headers")?;
                        if !pendingUtf8.is_empty() {
                            return Err("HTTP response ended in an incomplete UTF-8 sequence".into());
                        }
                        return jsHttpResponseValue(&head, body);
                    }
                }
            }
        })
    }

    /// Closes only the provider-owned HTTP stream identified by the JS call.
    fn close_http_request_stream(&self, stream_id: &str) -> Result<(), String> {
        let Some(control) = removeRouteEntry(&self.httpResponseStreams, stream_id) else { return Ok(()); };
        control.cancellation.notify_one();
        control.httpHost.closeHttpByteStream(stream_id).map_err(|error| error.to_string())
    }

    /// Returns the current host language.
    fn package_language(&self) -> Result<String, String> {
        LocaleUtils::getCurrentLanguage(&self.getContext(), "")
    }

    /// Prepares declared environment values in the scope fixed before package registration.
    fn prepare_environment(
        &self,
        owner: &JsEnvironmentOwner,
        declared_names: &[String],
    ) -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<(), String>> {
        let store = self.extensionStore();
        let owner = owner.clone();
        let declared_names = declared_names.to_vec();
        Box::pin(async move {
            match owner {
                JsEnvironmentOwner::Package(id) => {
                    store.initializePackageEnvironment(&id, &declared_names).await
                }
                JsEnvironmentOwner::Registration { id, scope } => {
                    store.initializePackageEnvironmentForScope(&id, scope.as_str(), &declared_names).await
                }
            }
        })
    }

    /// Reads the environment owned by the native package execution context.
    fn read_environment_variable(
        &self,
        owner: &JsEnvironmentOwner,
        key: &str,
    ) -> Result<Option<String>, String> {
        let store = self.extensionStore();
        let variables = match owner {
            JsEnvironmentOwner::Package(id) => {
                let (owner, scope) = self.resolveJsDirectoryOwner(id)?;
                store.packageEnvironmentForScope(&owner, scope.as_str())?
            }
            JsEnvironmentOwner::Registration { id, scope } => {
                store.packageEnvironmentForScope(id, scope.as_str())?
            }
        };
        Ok(variables.get(key.trim()).cloned())
    }

    /// Writes package environment changes through their installation's persistence policy.
    fn write_environment_variable(
        &self,
        owner: &JsEnvironmentOwner,
        key: &str,
        value: &str,
    ) -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<(), String>> {
        let handler = self.clone();
        let owner = owner.clone();
        let key = key.to_owned();
        let value = value.to_owned();
        Box::pin(async move {
            match owner {
                JsEnvironmentOwner::Package(id) => handler.runtimeSupport()
                    .writeEnvironmentVariable(&id, &key, &value).await,
                JsEnvironmentOwner::Registration { id, scope } => {
                    let changes = BTreeMap::from([(key, (!value.is_empty()).then_some(value))]);
                    handler.extensionStore().editPackageEnvironmentForScope(&id, scope.as_str(), changes).await
                }
            }
        })
    }

    /// Registers media for the synchronous v1 image globals and returns the link JSON.
    fn register_media(&self, request_json: &str) -> Result<String, String> {
        register_native_media(&self.getContext(), request_json)
    }

    /// Resolves unscoped native configuration access explicitly within this device.
    fn plugin_config_dir(&self, plugin_id: &str) -> Result<String, String> {
        let configDir = operit_util::OperitPaths::pluginConfigDir(plugin_id)?;
        let path = configDir.to_string_lossy().replace('\\', "/");
        self.getContext().vfs()?.makeDirectory(&path, true)?;
        Ok(path)
    }

    /// Resolves the executing package owner while keeping arbitrary configuration aliases supported.
    fn scoped_plugin_config_dir(&self, owner_id: &str, plugin_id: &str) -> Result<String, String> {
        let (owner, scope) = self.resolveJsDirectoryOwner(owner_id)?;
        self.createPackageConfigDirectory(&owner, plugin_id, scope.as_str())
    }

    /// Creates registration configuration from its selected scope without querying runtime state.
    fn registration_plugin_config_dir(
        &self,
        owner_id: &str,
        plugin_id: &str,
        scope: ToolPkgConfigScope,
    ) -> Result<String, String> {
        self.createPackageConfigDirectory(owner_id, plugin_id, scope.as_str())
    }

    /// Resolves the current package container for its persistent device-local data directory.
    fn plugin_local_data_dir(&self, owner_id: &str) -> Result<String, String> {
        let (owner, _) = self.resolveJsDirectoryOwner(owner_id)?;
        self.createPackageDataDirectory(&owner, "device")
    }

    /// Creates registration-local data using the owner validated by the engine without package manager locks.
    fn registration_plugin_local_data_dir(&self, owner_id: &str) -> Result<String, String> {
        self.createPackageDataDirectory(owner_id, "device")
    }

    /// Resolves the current package's shared data without changing its installation scope.
    fn plugin_space_data_dir(&self, owner_id: &str) -> Result<String, String> {
        let (owner, _) = self.resolveJsDirectoryOwner(owner_id)?;
        self.createPackageDataDirectory(&owner, "space")
    }

    /// Creates shared data for registration without accessing installed package state.
    fn registration_plugin_space_data_dir(&self, owner_id: &str) -> Result<String, String> {
        self.createPackageDataDirectory(owner_id, "space")
    }

    /// Reads one ToolPkg text resource.
    fn read_toolpkg_text_resource(
        &self,
        target: &str,
        path: &str,
    ) -> Result<Option<String>, String> {
        Ok(self
            .getOrCreatePackageManager()
            .load_full()
            .readToolPkgTextResource(target, path, true))
    }

    /// Materializes one ToolPkg binary resource.
    fn materialize_toolpkg_resource(
        &self,
        request: JsToolPkgResourceRequest,
    ) -> Result<String, String> {
        crate::tools::ToolJsRuntime::materializeToolPkgResource(self, request)
    }

    /// Loads a module once; compilation and instance lifetime belong to the JavaScript realm.
    fn load_toolpkg_wasm(&self, target: &str, module_id: &str) -> Result<operit_plugin_sdk::javascript::JsToolPkgWasmModule, String> {
        self.getOrCreatePackageManager().load_full()
            .loadToolPkgWasmModule(target, module_id)
    }

    /// Calls one ToolPkg WASM export through the active package manager.
    fn call_toolpkg_wasm(
        &self,
        request: JsToolPkgWasmRequest,
    ) -> Result<JsToolPkgWasmResult, String> {
        self.getOrCreatePackageManager()
            .load_full()
            .callToolPkgWasm(request, true)
    }

    /// Dispatches one Compose DSL controller command.
    fn handle_compose_webview_controller_command(
        &self,
        payload: serde_json::Value,
    ) -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<serde_json::Value, String>> {
        let handler = self.clone();
        Box::pin(async move {
            if let Some(host) = handler.getContext().composeDslWebViewHost.as_ref() {
                return host.handleControllerCommand(payload).await.map_err(|error| error.to_string());
            }
            // Gateway-owned Core: forward the command to the attached UI owner.
            handler.runtimeSupport().composeWebViewControllerCommand(payload).await
        })
    }

    /// Validates and forwards one structured file-picker request to the registered host owner.
    fn open_compose_file_picker(
        &self,
        payload: serde_json::Value,
    ) -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<serde_json::Value, String>> {
        let handler = self.clone();
        Box::pin(async move {
            let request = operit_host_api::ComposeDslFilePickerRequest::fromValue(payload)
                .map_err(|error| error.to_string())?;
            if let Some(host) = handler.getContext().composeDslWebViewHost.as_ref() {
                return host.openFilePicker(request).await.map_err(|error| error.to_string());
            }
            handler.runtimeSupport().composeFilePickerCommand(request).await
        })
    }

    /// Authenticates surface ownership and resolves only this package's enabled UI routes.
    fn floating_window_command(&self, payload: serde_json::Value) -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<serde_json::Value, String>> {
        let handler = self.clone();
        Box::pin(async move {
            let owner = handler.authenticatedExtensionOwner.as_ref()
                .ok_or("Floating windows require an authenticated plugin engine")?;
            let mut request = payload.as_object().cloned().ok_or("Expected a window request object")?;
            let operation = request.get("operation").and_then(|value| value.as_str()).ok_or("Missing floating window operation")?;
            if !matches!(operation, "capabilities" | "requestPermission" | "set" | "open" | "update" | "show" | "hide" | "close" | "list" | "record" | "recordingLevel" | "recordingHasSpeech" | "finishRecording" | "cancelRecording" | "captureCameraFrame" | "setFullscreen" | "setBottomHalf" | "setBubble") {
                return Err("Unknown floating window operation".into());
            }
            {
                let manager = handler.getOrCreatePackageManager();
                let registry = manager.load_full();
                let plugin = registry.getEnabledToolPkgContainerRuntimes().into_iter()
                    .find(|plugin| &plugin.packageName == owner).ok_or("Floating window owner is disabled or removed")?;
                if operation == "open" || (operation == "set" && request.get("visible") == Some(&serde_json::Value::Bool(true))) {
                    let route_id = request.get("route").and_then(|value| value.as_str()).ok_or("Window route is required")?;
                    if !registry.getToolPkgUiRoutes("compose_dsl", false).iter()
                        .any(|route| &route.containerPackageName == owner && route.routeId == route_id) {
                        return Err("Floating window route must belong to the executing enabled package".into());
                    }
                    request.insert("plugin".into(), serde_json::to_value(plugin).map_err(|error| error.to_string())?);
                }
            }
            request.insert("packageName".into(), serde_json::json!(owner));
            let host = handler.getContext().floatingWindowHost.ok_or("Floating window host is not registered")?;
            host.command(serde_json::Value::Object(request)).await.map_err(|error| error.to_string())
        })
    }

    /// Limits approval presentation to enabled packages explicitly registering a permission hook.
    fn tool_permission_command(&self, payload: serde_json::Value) -> Result<serde_json::Value, String> {
        let owner = self.authenticatedExtensionOwner.as_ref()
            .ok_or("Tool permissions require an authenticated plugin engine")?;
        {
            let manager = self.getOrCreatePackageManager();
            let registry = manager.load_full();
            if !registry.getEnabledToolPkgContainerRuntimes().iter()
                .any(|plugin| &plugin.packageName == owner && !plugin.toolPermissionHooks.is_empty()) {
                return Err("Tool permissions require an enabled permission presenter".into());
            }
        }
        self.runtimeSupport().toolPermissionCommand(payload)
    }

    /// Validates and forwards an export to the registered host file-save owner.
    fn save_compose_file(&self, payload: serde_json::Value) -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<serde_json::Value, String>> {
        let handler = self.clone();
        Box::pin(async move {
            let request = operit_host_api::ComposeDslFileSaveRequest::fromValue(payload)
                .map_err(|error| error.to_string())?;
            if let Some(host) = handler.getContext().composeDslWebViewHost.as_ref() {
                return host.saveFile(request).await.map_err(|error| error.to_string());
            }
            handler.runtimeSupport().composeFileSaveCommand(request).await
        })
    }

    /// Returns whether one package is imported.
    fn is_package_imported(&self, package_name: &str) -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<bool, String>> {
        let manager = self.getOrCreatePackageManager().load_full();
        let package_name = package_name.to_owned();
        Box::pin(async move { Ok(manager.isPackageEnabled(&package_name).await) })
    }

    /// Imports one package.
    fn import_package(&self, package_name: &str) -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<String, String>> {
        let manager = self.getOrCreatePackageManager();
        let package_name = package_name.to_owned();
        Box::pin(async move {
            let enabled = RuntimePackageManager::edit(&manager, |owner| owner.enablePackage(&package_name)).await;
            Ok(enabled.await)
        })
    }

    /// Removes one package.
    fn remove_package(&self, package_name: &str) -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<String, String>> {
        let manager = self.getOrCreatePackageManager();
        let package_name = package_name.to_owned();
        Box::pin(async move { Ok(manager.load_full().disablePackage(&package_name).await) })
    }

    /// Activates one package.
    fn use_package(&self, package_name: &str) -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<String, String>> {
        let manager = self.getOrCreatePackageManager();
        let package_name = package_name.to_owned();
        Box::pin(async move { Ok(manager.load_full().usePackage(&package_name).await) })
    }

    /// Lists imported packages.
    fn list_imported_packages(&self) -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<Vec<String>, String>> {
        let manager = self.getOrCreatePackageManager().load_full();
        Box::pin(async move { Ok(manager.getEnabledPackageNames().await) })
    }

    /// Resolves one package-aware tool name.
    fn resolve_tool_name(&self, request: JsToolNameResolutionRequest) -> Result<String, String> {
        crate::tools::ToolJsRuntime::resolveJsToolName(self, request)
    }

    /// Executes IPC in the selected package runtime under the caller's Host task.
    fn invoke_toolpkg_ipc(
        &self,
        request: JsToolPkgIpcRequest,
    ) -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<Value, String>> {
        let toolHandler = self.clone();
        Box::pin(async move { crate::tools::ToolJsRuntime::invokeToolPkgIpc(&toolHandler, request).await })
    }

    /// Resolves the package installation and delegates the Binding decision to the Rust route runtime.
    fn should_route_toolpkg(&self, binding: String, streaming: bool)
        -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<Value, String>> {
        let owner = self.authenticatedExtensionOwner.clone();
        let scopes = self.packageScopes.clone();
        Box::pin(async move {
            let owner = owner.ok_or("Plugin routes require an authenticated engine")?;
            if !scopes.is_space(&owner)? { return Ok(Value::Bool(false)); }
            let args = operit_link::toCoreValue(serde_json::json!({ "bindingKey": binding })).map_err(|error| error.to_string())?;
            let runtime = operit_link::coreRouteRuntime().ok_or("Core route runtime is not installed")?;
            let routed = if streaming {
                runtime.shouldRouteWatch("watchToolPkgRoute", &args).map_err(|error| error.message)?
                    || runtime.shouldUseLocalWatchSource("watchToolPkgRoute", &args).map_err(|error| error.message)?
            } else {
                runtime.shouldRoute("callToolPkgRoute", &args).map_err(|error| error.message)?
            };
            Ok(Value::Bool(routed))
        })
    }

    /// Adds the authenticated package identity to the private route argument envelope.
    fn call_core_route(&self, target: String, method: String, args: Value)
        -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<Value, String>> {
        let owner = self.authenticatedExtensionOwner.clone();
        let scopes = self.packageScopes.clone();
        Box::pin(async move {
            if !matches!(target.as_str(), "callToolPkgRoute" | "callToolPkgOnNode") { return Err("Invalid plugin Call entry point".into()); }
            let args = toolPkgRouteArguments(&scopes, owner, method, args)?;
            let runtime = operit_link::coreRouteRuntime().ok_or("Core route runtime is not installed")?;
            let request = CoreCallRequest::new(operit_link::nextCoreRouteRequestId(&target), operit_link::CORE_INTERNAL_TARGET, target, args);
            let value = runtime.call(request).await.result.map_err(|error| error.message)?;
            operit_link::fromCoreValue(value).map_err(|error| error.to_string())
        })
    }

    /// Obtains a normal Core embedded stream and opens its existing Watch descriptor.
    fn open_core_route_watch(&self, target: String, method: String, args: Value)
        -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<Value, String>> {
        let owner = self.authenticatedExtensionOwner.clone();
        let watches = self.coreRouteWatches.clone();
        let scopes = self.packageScopes.clone();
        Box::pin(async move {
            if target != "watchToolPkgRoute" { return Err("Invalid plugin Watch entry point".into()); }
            let args = toolPkgRouteArguments(&scopes, owner, method, args)?;
            let runtime = operit_link::coreRouteRuntime().ok_or("Core route runtime is not installed")?;
            let value = runtime.call(CoreCallRequest::new(operit_link::nextCoreRouteRequestId(&target), operit_link::CORE_INTERNAL_TARGET, target.clone(), args.clone())).await.result.map_err(|error| error.message)?;
            let descriptor = operit_link::fromCoreValue::<operit_link::CoreStream<Value>>(value).map_err(|error| error.to_string())?.descriptor;
            let openArgs = operit_rslink_runtime::core_route_embedded_stream_open_args(
                descriptor.args, "call", target, args,
            ).map_err(|error| error.message)?;
            let request = CoreWatchRequest::new(operit_link::nextCoreRouteRequestId("plugin-watch"), descriptor.target, descriptor.propertyName, openArgs);
            let stream = runtime.watch(request).await.map_err(|error| error.message)?;
            let id = Uuid::new_v4().to_string();
            let entry = Arc::new(CoreRouteWatch {
                stream: tokio::sync::Mutex::new(stream), closed: tokio::sync::Notify::new(), value: ArcSwapOption::empty(),
            });
            watches.rcu(|current| {
                let mut entries = (**current).clone();
                entries.insert(id.clone(), entry.clone());
                entries
            });
            Ok(serde_json::json!({ "subscriptionId": id }))
        })
    }

    /// Opens one ordered input stream through the existing Core Link Push abstraction.
    fn open_toolpkg_route_push(&self, method: String, args: Value)
        -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<Value, String>> {
        let owner = self.authenticatedExtensionOwner.clone();
        let pushes = self.coreRoutePushes.clone();
        let scopes = self.packageScopes.clone();
        Box::pin(async move {
            let args = toolPkgRouteArguments(&scopes, owner, method, args)?;
            let runtime = operit_link::coreRouteRuntime().ok_or("Core route runtime is not installed")?;
            let request = operit_link::CorePushRequest::new(operit_link::nextCoreRouteRequestId("plugin-push"), operit_link::CORE_INTERNAL_TARGET, "pushToolPkgRoute").withArgs(args);
            let session = runtime.openPush(request).await.map_err(|error| error.message)?;
            let id = Uuid::new_v4().to_string();
            let entry = Arc::new(CoreRoutePush {
                session: tokio::sync::Mutex::new(Some(session)), closed: tokio::sync::Notify::new(),
            });
            pushes.rcu(|current| {
                let mut entries = (**current).clone();
                entries.insert(id.clone(), entry.clone());
                entries
            });
            Ok(serde_json::json!({ "subscriptionId": id }))
        })
    }

    /// Sends exactly one item and preserves Link backpressure for the producer.
    fn send_toolpkg_route_push(&self, id: String, value: Value)
        -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<Value, String>> {
        let pushes = self.coreRoutePushes.clone();
        Box::pin(async move {
            let push = pushes.load().get(&id).cloned().ok_or("Plugin Push session is not active")?;
            let mut guard = push.session.try_lock().map_err(|_| "Plugin Push already has a pending send")?;
            let value = operit_link::toCoreValue(value).map_err(|error| error.to_string())?;
            let session = guard.as_mut().ok_or("Plugin Push session is closed")?;
            tokio::select! {
                biased;
                _ = push.closed.notified() => { guard.take(); Err("Plugin Push was aborted".into()) },
                sent = session.send(value) => { sent.map_err(|error| error.message)?; Ok(Value::Null) },
            }
        })
    }

    /// Completes or aborts one authenticated producer and removes its owned session.
    fn close_toolpkg_route_push(&self, id: String, abort: bool)
        -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<Value, String>> {
        let pushes = self.coreRoutePushes.clone();
        Box::pin(async move {
            let push = removeRouteEntry(&pushes, &id).ok_or("Plugin Push session is not active")?;
            if abort { push.closed.notify_one(); }
            let session = push.session.lock().await.take();
            if !abort { session.ok_or("Plugin Push session is closed")?.close().await.map_err(|error| error.message)?; }
            Ok(Value::Null)
        })
    }

    /// Waits for a route event or explicit cancellation of the authenticated subscription.
    fn next_core_route_watch(&self, subscription_id: String)
        -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<Value, String>> {
        let watches = self.coreRouteWatches.clone();
        Box::pin(async move {
            let watch = watches.load().get(&subscription_id).cloned()
                .ok_or_else(|| "Core route watch subscription is not active".to_string())?;
            let mut stream = watch.stream.try_lock()
                .map_err(|_| "Core route watch already has a pending read".to_string())?;
            let event = tokio::select! {
                biased;
                _ = watch.closed.notified() => None,
                event = stream.recv() => event,
            };
            match event {
                Some(event) => {
                    let previous = watch.value.swap(None);
                    let value = if event.kind == operit_link::CoreEventKind::Delta {
                        Arc::into_inner(previous.ok_or("Core stream received a delta before its initial value")?)
                            .expect("Only the owning stream task accesses watch values").intoIncrementalDelta(&event.value)?
                    } else { event.value };
                    watch.value.store(Some(Arc::new(value.clone())));
                    let value: Value = operit_link::fromCoreValue(value).map_err(|error| error.to_string())?;
                    if let Some(error) = value.get("error").and_then(Value::as_str) { return Err(error.into()); }
                    Ok(value)
                },
                None => {
                    removeRouteEntry(&watches, &subscription_id);
                    Ok(Value::Null)
                }
            }
        })
    }

    /// Cancels a pending watch read and releases its route stream.
    fn close_core_route_watch(&self, subscription_id: String) -> Result<(), String> {
        let watch = removeRouteEntry(&self.coreRouteWatches, &subscription_id);
        if let Some(watch) = watch { watch.closed.notify_one(); }
        Ok(())
    }

    /// Observes an exact key using the current engine's authenticated storage handles.
    fn wait_plugin_storage_record(
        &self,
        handle: String,
        collection: String,
        key: String,
        after: Option<operit_host_api::PluginStorage::StorageRecordWatchState>,
    ) -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<Value, String>> {
        let session = self.storageSession.clone();
        Box::pin(async move {
            let entry = session.waitForRecord(handle, collection, key, after).await
                .map_err(|error| error.to_string())?;
            serde_json::to_value(entry).map_err(|error| error.to_string())
        })
    }

}

pub struct FnToolExecutor {
    pub invoke: Arc<dyn Fn(&AITool) -> ToolResult + Send + Sync>,
    pub validate: Arc<dyn Fn(&AITool) -> ToolValidationResult + Send + Sync>,
    pub effect: ToolEffect,
}

/// Executes a proxy whose nested package invocation returns an asynchronous result.
pub struct AsyncFnToolExecutor {
    pub invoke: Arc<
        dyn Fn(AITool, ToolInvocationContext) -> operit_plugin_sdk::javascript::JsExecutionCompletion<ToolResult>
            + Send
            + Sync,
    >,
    pub validate: Arc<dyn Fn(&AITool) -> ToolValidationResult + Send + Sync>,
    pub effect: ToolEffect,
}

impl AsyncToolExecutor for AsyncFnToolExecutor {
    /// Validates the proxy request before beginning execution.
    fn validateParameters(&self, tool: &AITool) -> ToolValidationResult {
        (self.validate)(tool)
    }
    /// Declares the proxy's access effect.
    fn accessSpec(&self, _tool: &AITool) -> Result<ToolAccessSpec, String> {
        Ok(ToolAccessSpec {
            effect: self.effect,
            boundary: ToolBoundary::None,
        })
    }
    /// Awaits the nested invocation on its registered asynchronous path.
    fn invokeAndStreamAsync<'a>(&'a self, tool: &'a AITool, context: &'a crate::ToolExecutionManager::ToolInvocationContext) -> ToolInvocationFuture<'a> {
        let invocation = (self.invoke)(tool.clone(), context.clone());
        Box::pin(async move { vec![invocation.await] })
    }
}

impl ToolExecutor for FnToolExecutor {
    fn validateParameters(&self, tool: &AITool) -> ToolValidationResult {
        (self.validate)(tool)
    }

    fn accessSpec(&self, _tool: &AITool) -> Result<ToolAccessSpec, String> {
        Ok(ToolAccessSpec {
            effect: self.effect,
            boundary: ToolBoundary::None,
        })
    }

    /// Executes an independent request through the owning resource services.
    fn invokeAndStream(&self, tool: &AITool) -> Vec<ToolResult> {
        vec![(self.invoke)(tool)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use operit_host_api::BundledAssetSource::BundledAssetSource;
    use crate::runtime_support::*;
    use crate::ToolExecutionManager::{PreparedToolInvocation, ToolRuntimeContext};
    use operit_model::ToolPrompt::SystemToolPromptCategory;
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::atomic::{AtomicUsize, Ordering};


    /// Verifies accepted storage paths resolve to one canonical identity and reject escapes.
    #[test]
    fn directory_paths_resolve_to_canonical_owned_storage() {
        let roots = RuntimeStorePaths::default();
        for scope_path in ["device/example/cache.sqlite", "space/example/memory.sqlite"] {
            let relative = format!("plugin_data/{scope_path}");
            let expected = format!("runtime/{relative}");
            for path in [format!("/operitapp/data/{relative}"), expected.clone()] {
                assert_eq!(crate::tools::defaultTool::standard::StandardStorageTools::resolve_plugin_storage_path(&path).unwrap(), expected);
            }
        }
        for path in ["/operitapp/workspaces/example/cache.sqlite", "/operitapp/data/../../escape.sqlite", "storage-root/runtime/cache.sqlite", "storage-root/other/cache.sqlite", "/operitapp/database/cache.sqlite"] {
            assert!(crate::tools::defaultTool::standard::StandardStorageTools::resolve_plugin_storage_path(path).is_err(), "{path}");
        }
    }


    /// Rejects business dependencies so lifecycle tests cannot accidentally execute application services.
    struct UnusedRuntimeSupport {
        package_assets: Option<&'static [RuntimePluginAsset]>,
        reviewResponse: Option<Result<&'static str, &'static str>>,
        reviewCalls: Option<Arc<AtomicUsize>>,
    }
    impl UnusedRuntimeSupport {
        /// Builds the default rejecting runtime stub with no configured review response.
        fn new(package_assets: Option<&'static [RuntimePluginAsset]>) -> Self {
            Self { package_assets, reviewResponse: None, reviewCalls: None }
        }
    }
    impl ToolRuntimeSupport for UnusedRuntimeSupport {
        /// Rejects device cleanup calls in tests that never bind device transports.
        fn closeDeviceTransports(&self, _owner: &str) {
            panic!("Unexpected runtime service: closeDeviceTransports")
        }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn bindCoreNodeToolRuntime(&self, runtime: Arc<dyn CoreNodeToolRuntime>) -> Result<(), String> { panic!("Unexpected runtime service: bindCoreNodeToolRuntime") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn coreNodeRouteState(&self) -> Result<RuntimeCoreNodeRouteState, String> { panic!("Unexpected runtime service: coreNodeRouteState") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn bindCoreRouteChangeHandler(&self, handler: CoreRouteChangeHandler) -> Result<(), String> { panic!("Unexpected runtime service: bindCoreRouteChangeHandler") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn requestCoreRouteChange<'a>(
        &'a self,
        chatId: String,
        targetNodeId: String,
        resumeContext: CoreRouteResumeContext,
    ) -> ToolRuntimeSupportFuture<'a, Result<(), String>> { panic!("Unexpected runtime service: requestCoreRouteChange") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn listModelSummaries(
        &self,
    ) -> futures_util::future::BoxFuture<'_, Result<Vec<operit_plugin_sdk::js_sdk::models::ModelsSummary>, String>> { panic!("Unexpected runtime service: listModelSummaries") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn speakSpeech(&self, _request: operit_plugin_sdk::js_sdk::tts::TtsSpeakRequest, _owner: Option<String>)
        -> futures_util::future::BoxFuture<'_, Result<operit_plugin_sdk::js_sdk::results::TtsSpeakResultData, String>> {
        panic!("Unexpected runtime service: speakSpeech")
    }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn listTtsConfigs(
        &self,
    ) -> futures_util::future::BoxFuture<'_, Result<Vec<operit_plugin_sdk::js_sdk::tts::TtsConfig>, String>> { panic!("Unexpected runtime service: listTtsConfigs") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn listThemeConfigs(&self) -> futures_util::future::BoxFuture<'_, Result<Vec<operit_plugin_sdk::js_sdk::theme::ThemeConfig>, String>> { panic!("Unexpected runtime service: listThemeConfigs") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn applyThemeConfig(&self, id: String) -> futures_util::future::BoxFuture<'_, Result<operit_plugin_sdk::js_sdk::theme::ThemeConfig, String>> { panic!("Unexpected runtime service: applyThemeConfig") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn getCurrentTtsConfigId(&self) -> Result<String, String> { panic!("Unexpected runtime service: getCurrentTtsConfigId") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn setCurrentTtsConfigId(&self, id: String) -> futures_util::future::BoxFuture<'_, Result<String, String>> { panic!("Unexpected runtime service: setCurrentTtsConfigId") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn readToolSourceCatalog<'a>(
        &'a self,
    ) -> Pin<
        Box<
            dyn Future<
                    Output = Result<
                        operit_plugin_sdk::js_sdk::catalog::CatalogToolSources,
                        String,
                    >,
                > + Send
                + 'a,
        >,
    > { panic!("Unexpected runtime service: readToolSourceCatalog") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn readEnvironmentVariable<'a>(&'a self, packageName: &'a str, key: &'a str) -> futures_util::future::BoxFuture<'a, Result<Option<String>, String>> { panic!("Unexpected runtime service: readEnvironmentVariable") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn writeEnvironmentVariable<'a>(&'a self, packageName: &'a str, key: &'a str, value: &'a str) -> futures_util::future::BoxFuture<'a, Result<(), String>> { panic!("Unexpected runtime service: writeEnvironmentVariable") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn removeEnvironmentVariable<'a>(&'a self, packageName: &'a str, key: &'a str) -> futures_util::future::BoxFuture<'a, Result<(), String>> { panic!("Unexpected runtime service: removeEnvironmentVariable") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn buildBuiltinAndInternalCategories(
        &self,
        useEnglish: bool,
        hostEnvironment: &HostEnvironmentDescriptor,
    ) -> Vec<SystemToolPromptCategory> { panic!("Unexpected runtime service: buildBuiltinAndInternalCategories") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn builtinPluginAssets(&self) -> &'static [RuntimePluginAsset] {
        self.package_assets.expect("Unexpected runtime service: builtinPluginAssets")
    }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn bundledExternalPluginAssets(&self) -> &'static [RuntimePluginAsset] {
        self.package_assets.expect("Unexpected runtime service: bundledExternalPluginAssets");
        &[]
    }
        /// Rejects unexpected application service access in execution pipeline tests.
    /// Rejects access to built-in skill identities in tests without runtime services.
    fn builtinSkillNames(&self) -> &'static [&'static str] { panic!("Unexpected runtime service: builtinSkillNames") }
    fn bundledExternalSkillAssets(&self) -> &'static [RuntimeBundledExternalSkillAsset] { panic!("Unexpected runtime service: bundledExternalSkillAssets") }

        /// Rejects unexpected application service access in execution pipeline tests.
    fn isSkillVisibleToAi<'a>(&'a self, skillName: &'a str) -> futures_util::future::BoxFuture<'a, bool> { panic!("Unexpected runtime service: isSkillVisibleToAi") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn setSkillVisibleToAi<'a>(&'a self, skillName: &'a str, visible: bool) -> futures_util::future::BoxFuture<'a, Result<(), String>> { panic!("Unexpected runtime service: setSkillVisibleToAi") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn generateMcpPluginDescription<'a>(
        &'a self,
        pluginName: &'a str,
        toolDescriptions: &'a [String],
    ) -> ToolRuntimeSupportFuture<'a, Result<String, String>> { panic!("Unexpected runtime service: generateMcpPluginDescription") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn startChatServices(&self) -> futures_util::future::BoxFuture<'_, Result<(), String>> { panic!("Unexpected runtime service: startChatServices") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn stopChatServices(&self) -> futures_util::future::BoxFuture<'_, Result<(), String>> { panic!("Unexpected runtime service: stopChatServices") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn chatAgentStatus(&self, chatId: &str) -> Result<operit_plugin_sdk::js_sdk::results::AgentStatusResultData, String> { panic!("Unexpected runtime service: chatAgentStatus") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn deleteMainChat<'a>(&'a self, _: &'a str) -> ToolRuntimeSupportFuture<'a, Result<bool, String>> {
        panic!("Unexpected runtime service: deleteMainChat")
    }
    /// Rejects unexpected navigation in tool tests.
    fn switchMainChat<'a>(
        &'a self,
        chatId: &'a str,
    ) -> ToolRuntimeSupportFuture<'a, Result<(), String>> { panic!("Unexpected runtime service: switchMainChat") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn createChatRuntime<'a>(
        &'a self,
        setAsCurrentChat: bool,
        sourceChatId: Option<String>,
        parentChatId: Option<String>,
        input: Option<serde_json::Value>,
    ) -> ToolRuntimeSupportFuture<'a, Result<String, String>> { panic!("Unexpected runtime service: createChatRuntime") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn listScheduledChatMessages<'a>(&'a self, owner: &'a str)
        -> futures_util::future::BoxFuture<'a, Result<operit_plugin_sdk::js_sdk::results::ChatScheduledMessagesResultData, String>> { panic!("Unexpected scheduled chat runtime access") }
    fn setScheduledChatForeground(&self, _: bool) {}
    fn deliverPreparedChatMessage<'a>(&'a self, request: operit_plugin_sdk::js_sdk::chat::ChatPreparedMessageRequest)
        -> futures_util::future::BoxFuture<'a, Result<operit_plugin_sdk::js_sdk::results::ChatPreparedDeliveryResultData, String>> { panic!("Unexpected prepared chat runtime access") }
    fn scheduleChatMessage<'a>(&'a self, owner: &'a str, request: operit_plugin_sdk::js_sdk::chat::ChatScheduledMessageRequest)
        -> futures_util::future::BoxFuture<'a, Result<operit_plugin_sdk::js_sdk::results::ChatScheduleMessageResultData, String>> { panic!("Unexpected prepared chat runtime access") }
    fn cancelScheduledChatMessage<'a>(&'a self, owner: &'a str, id: String)
        -> futures_util::future::BoxFuture<'a, Result<operit_plugin_sdk::js_sdk::results::ChatCancelScheduledMessageResultData, String>> { panic!("Unexpected prepared chat runtime access") }

    fn readChatExtension<'a>(
        &'a self,
        owner: &'a str,
        target: &'a operit_plugin_sdk::js_sdk::chat::ChatExtensionTarget,
    ) -> futures_util::future::BoxFuture<'a, Result<Option<operit_plugin_sdk::js_sdk::core::JsonObject>, String>> { panic!("Unexpected runtime service: readChatExtension") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn writeChatExtension<'a>(
        &'a self,
        owner: &'a str,
        target: &'a operit_plugin_sdk::js_sdk::chat::ChatExtensionTarget,
        value: operit_plugin_sdk::js_sdk::core::JsonObject,
    ) -> futures_util::future::BoxFuture<'a, Result<operit_plugin_sdk::js_sdk::core::JsonObject, String>> { panic!("Unexpected runtime service: writeChatExtension") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn deleteChatExtension<'a>(
        &'a self,
        owner: &'a str,
        target: &'a operit_plugin_sdk::js_sdk::chat::ChatExtensionTarget,
    ) -> futures_util::future::BoxFuture<'a, Result<bool, String>> { panic!("Unexpected runtime service: deleteChatExtension") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn openPluginChatMessage<'a>(
        &'a self, owner: &'a str, request: operit_plugin_sdk::js_sdk::chat::ChatSendRequest, observeParts: bool,
    ) -> futures_util::future::BoxFuture<'a, Result<operit_plugin_sdk::js_sdk::JsAsyncIterable<operit_plugin_sdk::js_sdk::chat::ChatSendEvent>, String>> { panic!("Unexpected runtime service: openPluginChatMessage") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn requestPluginChatCancellation(
        &self, owner: &str, chatId: &str,
    ) -> Result<operit_plugin_sdk::js_sdk::chat::ChatCancelResult, String> { panic!("Unexpected runtime service: requestPluginChatCancellation") }
        /// Rejects unexpected application service access in execution pipeline tests.
    fn sendChatMessage<'a>(
        &'a self,
        request: RuntimeChatSendRequest,
    ) -> ToolRuntimeSupportFuture<'a, Result<operit_plugin_sdk::js_sdk::results::MessageSendResultData, String>> { panic!("Unexpected runtime service: sendChatMessage") }
        /// Rejects unexpected application service access in execution pipeline tests.
    /// Verifies that the audio reader supplies a live M4A link and the current question.
    fn callChatModel<'a>(
        &'a self,
        request: RuntimeChatCallRequest,
    ) -> ToolRuntimeSupportFuture<'a, Result<String, String>> {
        if request.functionType == operit_model::FunctionType::FunctionType::TOOL_REVIEW {
            if let Some(calls) = &self.reviewCalls {
                calls.fetch_add(1, Ordering::SeqCst);
            }
            let result = match self.reviewResponse {
                Some(Ok(response)) => Ok(response.to_string()),
                Some(Err(error)) => Err(error.to_string()),
                None => panic!("Unexpected tool review call without a configured response"),
            };
            return Box::pin(async move { result });
        }
        assert_eq!(request.functionType, operit_model::FunctionType::FunctionType::AUDIO_RECOGNITION);
        let id = request.turns[1].content.strip_prefix("<link type=\"audio\" id=\"")
            .and_then(|text| text.strip_suffix("\"></link>\n\nUser context:\nTranscribe this"))
            .expect("audio link and user context");
        let audio = operit_util::MediaPoolManager::MediaPoolManager::get_media(id).unwrap();
        assert_eq!(audio.mime_type, "audio/mp4");
        Box::pin(async { Ok("<think>internal</think>hello".into()) })
    }
    }

    /// Bounds verification through the configured platform timer instead of a Tokio-specific deadline.
    fn hostTimeout<'a, T: 'a>(
        waitMs: u64, future: impl std::future::Future<Output = T> + 'a,
    ) -> futures_util::future::LocalBoxFuture<'a, Result<T, &'static str>> {
        let future = Box::pin(future);
        Box::pin(async move {
            let scheduler = operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost();
            tokio::select! {
                result = future => Ok(result),
                elapsed = scheduler.waitForHostRuntimeDelay(waitMs) => {
                    elapsed.expect("Platform deadline timer must complete successfully");
                    Err("Platform deadline elapsed")
                }
            }
        })
    }

    struct PipelineFixture {
        handler: AIToolHandler,
        root: std::path::PathBuf,
        _cleanup: PipelineCleanup,
    }
    impl PipelineFixture {
        /// Builds only real registry, permission and storage components with rejecting business services.
        async fn new() -> Self {
            Self::with_package_assets(None).await
        }

        /// Supplies optional real package sources for registry isolation tests.
        async fn with_package_assets(package_assets: Option<&'static [RuntimePluginAsset]>) -> Self {
            Self::configure_package_scheduler();
            Self::with_package_provider(package_assets, Arc::new(
                operit_js_bridge::javascript::JsExecutionProvider::HostJsExecutionProvider::new(),
            )).await
        }

        /// Injects an observable JavaScript provider for package activation tests.
        async fn with_package_provider(
            package_assets: Option<&'static [RuntimePluginAsset]>,
            provider: Arc<dyn operit_plugin_sdk::javascript::JsExecutionProvider>,
        ) -> Self {
            Self::configure_package_scheduler();
            Self::build_package_fixture(package_assets, provider).await
        }

        /// Installs the real scheduler before constructing providers that prepare engines eagerly.
        fn configure_package_scheduler() {
            static SCHEDULER: std::sync::Once = std::sync::Once::new();
            SCHEDULER.call_once(|| operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(
                operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new(),
            )));
        }

        /// Builds a fixture whose review model returns the supplied verdict and counts calls.
        async fn with_review(response: Result<&'static str, &'static str>) -> (Self, Arc<AtomicUsize>) {
            Self::configure_package_scheduler();
            let calls = Arc::new(AtomicUsize::new(0));
            let support: Arc<dyn ToolRuntimeSupport> = Arc::new(UnusedRuntimeSupport {
                package_assets: None,
                reviewResponse: Some(response),
                reviewCalls: Some(calls.clone()),
            });
            let fixture = Self::build_package_fixture_with_support(
                Arc::new(operit_js_bridge::javascript::JsExecutionProvider::HostJsExecutionProvider::new()),
                support,
            ).await;
            (fixture, calls)
        }

        /// Constructs isolated storage and registry state around the selected provider.
        async fn build_package_fixture(
            package_assets: Option<&'static [RuntimePluginAsset]>,
            provider: Arc<dyn operit_plugin_sdk::javascript::JsExecutionProvider>,
        ) -> Self {
            Self::build_package_fixture_with_support(
                provider,
                Arc::new(UnusedRuntimeSupport::new(package_assets)),
            ).await
        }

        /// Constructs isolated storage and registry state around explicit runtime support.
        async fn build_package_fixture_with_support(
            provider: Arc<dyn operit_plugin_sdk::javascript::JsExecutionProvider>,
            runtime_support: Arc<dyn ToolRuntimeSupport>,
        ) -> Self {
            let root = std::env::temp_dir().join(format!("operit-tool-pipeline-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&root).unwrap();
            let storage = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
                root.join("runtime"), root.join("workspaces"),
            ));
            let permissions = ToolPermissionSystem::newForOwner(storage.clone());
            permissions.saveAiPermissionMode(AiPermissionMode::ReadOnly).await.unwrap();
            let handler = AIToolHandler {
                inner: Arc::new(ArcSwap::from_pointee(AIToolHandlerState {
                    packageExecutions: Default::default(),
                    toolExecutors: BTreeMap::new(),
                    toolVisibility: BTreeMap::new(), defaultToolsRegistration: Arc::new(true),
                    context: HostManager { runtimeStorageHost: Some(storage.clone()), runtimeSqliteHost: Some(storage),
                        fileSystemHost: Some(Arc::new(operit_host_native_filesystem::PosixFileSystemHost::new())),
                        hostRuntimeTaskSchedulerHost: Some(operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost()),
                        ..Default::default() },
                    runtimeDependencies: ToolRuntimeDependencies::new(
                        runtime_support,
                        provider,
                    ),
                    hooks: Vec::new(), toolPermissionSystem: permissions, packageManager: None,
                })),
                authenticatedExtensionOwner: Some("engine-owner".into()),
                packageScopes: Default::default(),
                invocationSnapshot: Default::default(),
                webSocketSession: Default::default(), storageSession: Default::default(), chatObservations: Default::default(), coreRouteWatches: Default::default(), coreRoutePushes: Default::default(), httpResponseStreams: Default::default(), deviceTransportScope: Default::default(),
            };
            Self { handler, root: root.clone(), _cleanup: PipelineCleanup(root) }
        }
    }

    struct LanguageHost;
    #[operit_host_api::async_trait]
    impl operit_host_api::SystemOperationHost for LanguageHost {
        fn getSystemLanguageCode(&self) -> operit_host_api::HostResult<String> { Ok("en".into()) }
        fn sendNotification(&self, request: operit_host_api::SystemNotificationRequest) -> operit_host_api::SystemNotificationFuture<'_> { panic!("Unexpected host call: sendNotification") }
        async fn modifySystemSetting(&self, namespace: &str, setting: &str, value: &str,) -> operit_host_api::HostResult<operit_host_api::SystemSettingData> { panic!("Unexpected host call: modifySystemSetting") }
        async fn getSystemSetting(&self, namespace: &str, setting: &str) -> operit_host_api::HostResult<operit_host_api::SystemSettingData> { panic!("Unexpected host call: getSystemSetting") }
        async fn installApp(&self, source: &dyn operit_host_api::FileSource, timing: operit_host_api::AppInstallTiming) -> operit_host_api::HostResult<operit_host_api::AppOperationData> { panic!("Unexpected host call: installApp") }
        async fn uninstallApp(&self, packageName: &str) -> operit_host_api::HostResult<operit_host_api::AppOperationData> { panic!("Unexpected host call: uninstallApp") }
        async fn listInstalledApps(&self, includeSystemApps: bool) -> operit_host_api::HostResult<operit_host_api::AppListData> { panic!("Unexpected host call: listInstalledApps") }
        async fn startApp(&self, packageName: &str) -> operit_host_api::HostResult<operit_host_api::AppOperationData> { panic!("Unexpected host call: startApp") }
        async fn stopApp(&self, packageName: &str) -> operit_host_api::HostResult<operit_host_api::AppOperationData> { panic!("Unexpected host call: stopApp") }
        async fn getNotifications(&self, limit: i32, includeOngoing: bool) -> operit_host_api::HostResult<operit_host_api::NotificationData> { panic!("Unexpected host call: getNotifications") }
        async fn getAppUsageTime(&self, packageName: &str, sinceHours: i32, limit: i32, includeSystemApps: bool,) -> operit_host_api::HostResult<operit_host_api::AppUsageTimeResultData> { panic!("Unexpected host call: getAppUsageTime") }
        async fn getDeviceLocation(&self, timeout: i32, highAccuracy: bool, includeAddress: bool,) -> operit_host_api::HostResult<operit_host_api::LocationData> { panic!("Unexpected host call: getDeviceLocation") }
        async fn getDeviceInfo(&self) -> operit_host_api::HostResult<operit_host_api::DeviceInfoData> { panic!("Unexpected host call: getDeviceInfo") }
        async fn captureScreenshot(&self) -> operit_host_api::HostResult<String> { panic!("Unexpected host call: captureScreenshot") }
        /// Checks that file-tool OCR receives the HEIF fixture as a readable PNG.
        async fn recognizeText(&self, source: &dyn operit_host_api::FileSource, _: operit_host_api::OCRLanguage, _: operit_host_api::OCRQuality) -> operit_host_api::HostResult<String> {
            assert!(source.vfsPath().ends_with(".png"));
            let bytes = source.readBytes()?;
            let image = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).unwrap();
            assert_eq!((image.width(), image.height()), (64, 64));
            Ok("OCR host received PNG".into())
        }
    }
    /// Counts registration engines while retaining the production JavaScript implementation.
    struct CountingPackageProvider {
        inner: operit_js_bridge::javascript::JsExecutionProvider::HostJsExecutionProvider,
        registrations: AtomicUsize,
        scanningOwner: Mutex<Option<std::sync::Weak<ArcSwap<RuntimePackageManager>>>>,
    }

    impl operit_plugin_sdk::javascript::JsExecutionProvider for CountingPackageProvider {
        /// Records each creation of a temporary registration engine.
        fn create_execution_engine(&self, host: Arc<dyn operit_plugin_sdk::javascript::JsExecutionHost>)
            -> operit_plugin_sdk::javascript::JsExecutionCompletion<Result<Arc<dyn operit_plugin_sdk::javascript::JsExecutionEngine>, String>> {
            self.registrations.fetch_add(1, Ordering::SeqCst);
            if let Some(owner) = self.scanningOwner.lock().unwrap().as_ref().and_then(|owner| owner.upgrade()) {
                assert!(futures_util::FutureExt::now_or_never(RuntimePackageManager::edit(&owner, |_| ())).is_some(),
                    "registration must not retain package writer admission");
            }
            self.inner.create_execution_engine(host)
        }

        /// Delegates persistent package engines to the real provider.
        fn create_toolpkg_execution_engine(&self,
            host: Arc<dyn operit_plugin_sdk::javascript::JsExecutionHost>,
            context: operit_plugin_sdk::javascript::ToolPkgExecutionContext,
        ) -> operit_plugin_sdk::javascript::JsExecutionCompletion<Result<Arc<dyn operit_plugin_sdk::javascript::JsExecutionEngine>, String>> {
            self.inner.create_toolpkg_execution_engine(host, context)
        }

        /// Delegates asynchronous package-engine acquisition.
        fn acquire_toolpkg_execution_engine(&self,
            host: Arc<dyn operit_plugin_sdk::javascript::JsExecutionHost>,
            context: operit_plugin_sdk::javascript::ToolPkgExecutionContext,
        ) -> operit_plugin_sdk::javascript::JsExecutionFuture<Result<Arc<dyn operit_plugin_sdk::javascript::JsExecutionEngine>, String>> {
            self.inner.acquire_toolpkg_execution_engine(host, context)
        }

        /// Delegates tool executors without counting them as registration engines.
        fn create_package_executor(&self,
            runtime: Arc<dyn operit_plugin_sdk::javascript::JsPackageRuntime>,
            host: Arc<dyn operit_plugin_sdk::javascript::JsExecutionHost>,
        ) -> Arc<dyn operit_plugin_sdk::javascript::JsPackageExecutor> {
            self.inner.create_package_executor(runtime, host)
        }
    }

    /// Exercises cold-start disablement, activation and unchanged rescans using real registration code.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn disabled_toolpkg_scan_skips_engines_and_reloads_only_on_activation() {
        use crate::tools::packTool::RuntimePackageManager::RuntimePackageManager;
        use crate::tools::PackageLoadingProgress::*;
        use std::io::Write;
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, source) in [
            ("manifest.json", r#"{"toolpkg_id":"scan.probe","api_version":"2.0.0","main":"main.js","public_api":"api.ts","enabled_by_default":true}"#),
            ("api.ts", "export {};"),
            ("main.js", "exports.read = function() { return 1; }; exports.registerToolPkg = function() { ToolPkg.registerApi({name:'read',function:exports.read}); };"),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(source.as_bytes()).unwrap();
        }
        let assets = Box::leak(vec![RuntimePluginAsset {
            name: "scan_probe.toolpkg", sha256: "scan-probe-v1",
            source: BundledAssetSource::Embedded(Box::leak(zip.finish().unwrap().into_inner().into_boxed_slice())),
        }].into_boxed_slice());
        PipelineFixture::configure_package_scheduler();
        let provider = Arc::new(CountingPackageProvider {
            inner: operit_js_bridge::javascript::JsExecutionProvider::HostJsExecutionProvider::new(),
            registrations: AtomicUsize::new(0),
            scanningOwner: Mutex::new(None),
        });
        let fixture = PipelineFixture::with_package_provider(Some(assets), provider.clone()).await;
        fixture.handler.editState(|state| state.context.systemOperationHost = Some(Arc::new(LanguageHost)));
        let context = fixture.handler.getContext();
        operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(context.runtimeStorageHost.unwrap());
        operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(context.runtimeSqliteHost.unwrap());
        let packages = fixture.handler.getOrCreatePackageManager();
        *provider.scanningOwner.lock().unwrap() = Some(Arc::downgrade(&packages));
        RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
        *provider.scanningOwner.lock().unwrap() = None;
        {
            let manager = packages.load_full();
            assert!(manager.isPackageEnabled("scan.probe").await, "issues={:?}", manager.getToolPkgLoadIssues());
        }
        RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
        assert_eq!(provider.registrations.load(Ordering::SeqCst), 1, "unchanged scans must reuse registrations");
        packages.load_full().disablePackage("scan.probe").await;
        RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
        {
            let manager = packages.load_full();
            assert!(!manager.isPackageEnabled("scan.probe").await);
            assert!(manager.getToolPkgContainerRuntime("scan.probe").unwrap().publicApis.is_empty());
        }
        assert_eq!(provider.registrations.load(Ordering::SeqCst), 1);

        packages.store(Arc::new(RuntimePackageManager::new(RuntimeStorePaths::default(), fixture.handler.clone())));
        let session = showPluginLoading();
        RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
        {
            let cold = packages.load_full();
            assert!(!cold.isPackageEnabled("scan.probe").await);
            assert!(cold.getToolPkgContainerRuntime("scan.probe").is_some(), "disabled packages remain manageable");
        }
        assert!(observePluginLoadingProgress().value().plugins.is_empty(), "disabled packages must not report loading success");
        completePluginLoadingSession(session);
        assert_eq!(provider.registrations.load(Ordering::SeqCst), 1, "disabled cold starts must never create an engine");
        let enabled = RuntimePackageManager::edit(&packages, |owner| owner.enablePackage("scan.probe")).await;
        assert!(enabled.await.starts_with("Successfully enabled"));
        assert_eq!(packages.load_full().getToolPkgContainerRuntime("scan.probe").unwrap().publicApis.len(), 1);
        assert_eq!(provider.registrations.load(Ordering::SeqCst), 2);
        RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
        assert_eq!(provider.registrations.load(Ordering::SeqCst), 2);
        packages.load_full().disablePackage("scan.probe").await;
        RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
        let enabled = RuntimePackageManager::edit(&packages, |owner| owner.enablePackage("scan.probe")).await;
        enabled.await;
        assert_eq!(provider.registrations.load(Ordering::SeqCst), 3);
        packages.load_full().disablePackage("scan.probe").await;
        RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();

        let mut external = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, source) in [
            ("manifest.json", r#"{"toolpkg_id":"scan.external","version":"1","api_version":"2.0.0","main":"main.js","enabled_by_default":true}"#),
            ("main.js", "exports.registerToolPkg = function() {};"),
        ] {
            external.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            external.write_all(source.as_bytes()).unwrap();
        }
        let vfs = fixture.handler.getContext().vfs().unwrap();
        vfs.makeDirectory("/operitapp/data/cache/scan", true).unwrap();
        let source = "/operitapp/data/cache/scan/external.toolpkg";
        vfs.writeFileBytes(source, &external.finish().unwrap().into_inner()).unwrap();
        let imported = RuntimePackageManager::edit(&packages, |owner| owner.addPackageFileFromExternalStorageResult(source)).await;
        imported.await.unwrap();
        let afterImport = provider.registrations.load(Ordering::SeqCst);
        RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
        assert!(!packages.load_full().isPackageEnabled("scan.external").await, "external defaults never override installation activation");
        assert_eq!(provider.registrations.load(Ordering::SeqCst), afterImport);
        let enabled = RuntimePackageManager::edit(&packages, |owner| owner.enablePackage("scan.external")).await;
        assert!(enabled.await.starts_with("Successfully enabled"));
        assert_eq!(provider.registrations.load(Ordering::SeqCst), afterImport + 1);
        RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
        assert_eq!(provider.registrations.load(Ordering::SeqCst), afterImport + 1);
        packages.load_full().disablePackage("scan.external").await;
        RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
        packages.load_full().executionEngineShutdown()();
        packages.store(Arc::new(RuntimePackageManager::new(RuntimeStorePaths::default(), fixture.handler.clone())));
        RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
        let restarted = packages.load_full();
        assert!(restarted.getToolPkgContainerRuntime("scan.external").is_some());
        assert!(!restarted.isPackageEnabled("scan.external").await);
        assert_eq!(provider.registrations.load(Ordering::SeqCst), afterImport + 1);
        restarted.executionEngineShutdown()();
    }
    /// An older application's bundled archive must not replace a newer shared installation.
    #[tokio::test]
    async fn bundled_updates_only_offer_newer_versions_after_peer_sync() {
        use std::io::Write;
        use operit_host_api::RuntimeStorageHost;
        use operit_store::{ExtensionStore::ExtensionStore, RuntimeFileSyncStore::RuntimeFileSyncStore,
            SyncOperationStore::{SyncClock, SyncOperationStore}};
        const ID: &str = "update.probe";
        const ARCHIVE: &str = "runtime/extensions/space/packages/update_probe.toolpkg";
        const SYNC: &str = "runtime/sync";
        fn archive(version: &str, content: &str) -> Vec<u8> {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            zip.start_file("manifest.json", zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(&serde_json::to_vec(&serde_json::json!({
                "toolpkg_id": ID, "version": version, "api_version": "2.0.0",
                "enabled_by_default": false,
                "resources": [{"key": "data", "path": "data.txt", "mime": "text/plain"}]
            })).unwrap()).unwrap();
            zip.start_file("data.txt", zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
            zip.finish().unwrap().into_inner()
        }
        let assets = Box::leak(vec![RuntimePluginAsset {
            name: "update_probe.toolpkg", sha256: "",
            source: BundledAssetSource::Embedded(Box::leak(archive("2.0.0", "bundled copy").into_boxed_slice())),
        }].into_boxed_slice());
        let fixture = PipelineFixture::with_package_assets(Some(assets)).await;
        fixture.handler.editState(|state| state.context.systemOperationHost = Some(Arc::new(LanguageHost)));
        let context = fixture.handler.getContext();
        let target = context.runtimeStorageHost.unwrap();
        operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(target.clone());
        operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(context.runtimeSqliteHost.unwrap());
        let source = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
            fixture.root.join("peer/runtime"), fixture.root.join("peer/workspaces")));
        let store = ExtensionStore::new(source.clone());
        store.registerInScope("package", ID, "update_probe.toolpkg", serde_json::json!({
            "members": [ID], "enabledNames": [], "disabledNames": [ID],
            "subpackageStates": {}, "order": 0, "builtin": false,
            "installationId": "00000000000000000000000000000000"
        }), "space").await.unwrap();
        let manager = fixture.handler.getOrCreatePackageManager();
        let mut received = SyncClock::empty();
        for (version, available) in [("1.0.0", true), ("2.0.0", false), ("3.0.0", false), ("unknown", false)] {
            source.writeBytes(ARCHIVE, &archive(version, "synced copy")).unwrap();
            let modified = source.modifiedAt(ARCHIVE).unwrap();
            store.installBundledPackageSource(ID, "update_probe.toolpkg", vec![ID.into()], "space").await.unwrap();
            assert_eq!(source.modifiedAt(ARCHIVE).unwrap(), modified, "publishing must not rewrite the source");
            let log = SyncOperationStore::new(source.clone(), SYNC);
            let operations = log.operationsSince(&received, &["runtime_file".into()], 100).await.unwrap();
            let target_log = SyncOperationStore::new(target.clone(), SYNC);
            for operation in &operations {
                if let Some(reference) = RuntimeFileSyncStore::requiredBlob(operation).unwrap() {
                    let bytes = RuntimeFileSyncStore::new(source.clone(), SYNC).readBlob(&reference).await.unwrap();
                    RuntimeFileSyncStore::new(target.clone(), SYNC).writeBlob(&reference, bytes.clone()).await.unwrap();
                }
                if target_log.shouldApplyOperation(operation).await.unwrap() {
                    RuntimeFileSyncStore::applySyncedOperation(target.clone(), SYNC,
                        &operation.entityId, &operation.operation, operation.payload.clone()).await.unwrap();
                    target_log.recordAppliedOperation(operation).await.unwrap();
                }
                target_log.appendOperation(operation).await.unwrap();
            }
            received = log.localClock().await.unwrap();
            assert_eq!(target.modifiedAt(ARCHIVE).unwrap(), modified);
            RuntimePackageManager::reloadRegistry(Arc::clone(&manager)).await.unwrap();
            RuntimePackageManager::edit(&manager, |manager| {
                assert_eq!(manager.getToolPkgContainerRuntime(ID).unwrap().version, version);
                assert_eq!(manager.getBundledExternalPackageCandidates().iter()
                    .any(|candidate| candidate.packageName == ID), available, "installed {version}");
            }).await;
        }
    }

    impl Drop for PipelineFixture {
        /// Breaks the package-manager ownership cycle before releasing the fixture handler.
        fn drop(&mut self) {
            let (manager, executors, hooks) = self.handler.editState(|state| {
                (state.packageManager.take(), std::mem::take(&mut state.toolExecutors), std::mem::take(&mut state.hooks))
            });
            drop((executors, hooks));
            if let Some(manager) = manager { manager.load_full().executionEngineShutdown()(); }
        }
    }

    struct PipelineCleanup(std::path::PathBuf);
    impl Drop for PipelineCleanup {
        /// Removes the isolated root after the handler and its SQLite connections have dropped.
        /// Windows can keep shared SQLite/preference cache handles alive until process exit, so
        /// isolated test-directory cleanup is best effort there.
        fn drop(&mut self) {
            assert_eq!(self.0.parent(), Some(std::env::temp_dir().as_path()));
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// Rejects HTTP access so transfer tests exercise only their owning VFS.
    struct TransferTestHttp;

    impl operit_host_api::HttpStreamHost for TransferTestHttp {
        /// Rejects streams unrelated to local transfer endpoints.
        fn openHttpByteStream(
            &self, _: String, _: operit_host_api::HttpRequestData,
            _: operit_host_api::HttpStreamOpenedCallback,
            _: operit_host_api::HttpStreamChunkCallback,
            _: operit_host_api::HttpStreamClosedCallback,
        ) -> operit_host_api::HostResult<()> { unreachable!() }

        /// Rejects stream shutdown without a corresponding transfer HTTP request.
        fn closeHttpByteStream(&self, _: &str) -> operit_host_api::HostResult<()> { unreachable!() }
    }

    #[operit_host_api::async_trait]
    impl operit_host_api::HttpHost for TransferTestHttp {
        /// Rejects image delivery unrelated to byte transfers.
        fn imageDelivery(&self) -> operit_host_api::HttpImageDelivery { unreachable!() }

        /// Rejects accidental buffered network reads in local transfer tests.
        async fn executeHttpRequest(&self, _: operit_host_api::HttpRequestData)
            -> operit_host_api::HostResult<operit_host_api::HttpResponseData> { unreachable!() }

        /// Rejects accidental bulk downloads in local transfer tests.
        fn downloadFiles(
            &self, _: operit_host_api::HttpDownloadRequest, _: operit_host_api::HttpDownloadControl,
            _: operit_host_api::HttpDownloadProgressCallback,
        ) -> operit_host_api::HostResult<operit_host_api::HttpDownloadResult> { unreachable!() }
    }

    struct TransferFixture {
        tools: crate::tools::defaultTool::standard::StandardFileSystemTools::StandardFileSystemTools,
        files: operit_vfs::VisualFileSystem::VisualFileSystem,
        root: std::path::PathBuf,
    }

    impl TransferFixture {
        /// Creates only the storage and file services used by local transfer endpoints.
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("operit-vfs-transfer-{}", uuid::Uuid::new_v4()));
            let storage = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
                root.join("runtime"), root.join("workspaces"),
            ));
            let files = operit_vfs::VisualFileSystem::VisualFileSystem::fromStorage(
                Arc::new(operit_host_native_filesystem::PosixFileSystemHost::new()), storage.clone(),
            ).unwrap();
            let tools = crate::tools::defaultTool::standard::StandardFileSystemTools::StandardFileSystemTools::new(
                files.clone(), Arc::new(TransferTestHttp), None, storage,
                Arc::new(UnusedRuntimeSupport::new(None)),
            );
            Self { tools, files, root }
        }
    }

    impl Drop for TransferFixture {
        /// Removes this test's unique transfer root after all file handles have closed.
        fn drop(&mut self) {
            assert_eq!(self.root.parent(), Some(std::env::temp_dir().as_path()));
            std::fs::remove_dir_all(&self.root).unwrap();
        }
    }

    /// Publishes the canonical package catalog before a fixture reads registration state.
    async fn load_registry(manager: &Arc<ArcSwap<RuntimePackageManager>>) {
        assert!(RuntimePackageManager::edit(manager, |owner| owner.claimInitialPackageRegistryLoad()).await.unwrap());
        RuntimePackageManager::reloadRegistry(Arc::clone(manager)).await.unwrap();
    }

    /// Constructs an internal transfer request without translating its VFS arguments.
    fn transfer_call(name: &str, parameters: &[(&str, &str)]) -> AITool {
        AITool { name: name.into(), parameters: parameters.iter().map(|(name, value)| ToolParameter {
            name: (*name).into(), value: (*value).into(),
        }).collect() }
    }

    /// Restricts AI file mutations across scheduling while allowing independent user calls.
    #[tokio::test]
    async fn file_protection_applies_only_to_ai_origin() {
        use crate::tools::defaultTool::standard::StandardFileSystemTools::{FileSystemToolExecutor, FileSystemToolOperation};
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        PipelineFixture::configure_package_scheduler();
        let fixture = TransferFixture::new();
        let files = &fixture.files;
        let storage = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
            fixture.root.join("runtime"), fixture.root.join("workspaces"),
        ));
        let mut handler = AIToolHandler::new(HostManager {
            runtimeStorageHost: Some(storage),
            hostRuntimeTaskSchedulerHost: Some(operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost()),
            ..Default::default()
        }, ToolRuntimeDependencies::new(Arc::new(UnusedRuntimeSupport::new(None)),
            Arc::new(operit_js_bridge::javascript::JsExecutionProvider::HostJsExecutionProvider::new())));
        handler.registerBuiltinTool(BuiltinToolName::WriteFile, RegisteredToolExecutor::Asynchronous(Box::new(FileSystemToolExecutor {
            tools: fixture.tools.clone(), operation: FileSystemToolOperation::WriteFile,
        })), ToolRegistrationVisibility::PUBLIC);
        let path = operit_vfs::VfsPath::runtimeDataPath(
            operit_util::RuntimeStorageLayout::RUNTIME_SYNC_LOCAL_DEVICE_ID_PATH,
        ).unwrap();
        files.writeFile(&path, "original", false).unwrap();
        let request = ToolCall::from(&transfer_call("write_file", &[("path", &path), ("content", "updated")]));
        let nested = ToolInvocationContext::capture(handler.clone()).withPolicy(&ToolExecutionPolicy::Ai);
        let denied = nested.clone().scope(handler.executeToolInvocation(&request, ToolExecutionPolicy::Direct)).await.unwrap();
        assert!(!denied[0].success, "AI origin must retain protection without permission preflight");
        assert_eq!(files.readFile(&path).unwrap(), "original");
        let captured = nested.scope(async { handler.capture_tool_invocation_host() }).await;
        let denied = captured.execute_tool_call(JsToolCallRequest {
            tool_type: "default".into(), tool_name: request.name.clone(),
            parameters: request.parameters.clone(), device: None,
        }).await;
        assert!(!denied.success, "Nested plugin calls must retain AI origin");
        assert_eq!(files.readFile(&path).unwrap(), "original");
        drop(captured);
        for (method, allowed) in [("execute_ai", false), ("execute", true)] {
            let mut stream = crate::tools::DeviceTools::DeviceToolService::open(&handler, CoreWatchRequest {
                requestId: operit_link::CoreRequestId(method.into()),
                target: crate::tools::DeviceTools::DEVICE_TOOL_TARGET.into(), propertyName: method.into(),
                args: operit_link::toCoreValue(JsToolCallRequest { tool_type: "default".into(),
                    tool_name: request.name.clone(), parameters: request.parameters.clone(), device: None }).unwrap(),
            }, "peer".into()).unwrap();
            let reply: JsToolCallResult = operit_link::fromCoreValue(stream.recv().await.unwrap().value).unwrap();
            assert_eq!(reply.success, allowed, "{method}: {:?}", reply.error);
            assert_eq!(files.readFile(&path).unwrap(), if allowed { "updated" } else { "original" });
        }
        let allowed = handler.executeToolInvocation(&request, ToolExecutionPolicy::Direct).await.unwrap();
        assert!(allowed[0].success, "{:?}", allowed[0].error);
        assert_eq!(files.readFile(&path).unwrap(), "updated");
        files.writeFile(&path, "application", false).unwrap();
        assert_eq!(files.readFile(&path).unwrap(), "application");
    }

    /// Reads M4A through the audio binding, direct input, and metadata-only paths.
    #[tokio::test]
    async fn read_file_routes_audio() {
        use operit_util::MediaPoolManager::MediaPoolManager;
        let fixture = TransferFixture::new();
        let path = "/operitapp/data/recording.m4a";
        fixture.files.writeFileBytes(path, b"sample").unwrap();
        for (direct, intent) in [(false, "Transcribe this"), (true, "Transcribe this"), (false, "")] {
            let result = fixture.tools.readFile(&transfer_call("read_file", &[
                ("path", path), ("direct_audio", &direct.to_string()), ("audio_intent", intent),
            ])).await;
            let ToolResultData::FileContentData(data) = result.result else {
                panic!("Expected audio content: {:?}", result.error);
            };
            if direct {
                let id = data.content.strip_prefix("<link type=\"audio\" id=\"")
                    .and_then(|tag| tag.strip_suffix("\"></link>")).unwrap();
                assert!(MediaPoolManager::get_media(id).is_some());
                MediaPoolManager::remove_media(id);
            } else if intent.is_empty() {
                assert!(data.content.starts_with("Audio file info:"));
            } else {
                assert_eq!(data.content.trim(), "hello");
            }
        }
    }

    /// Routes both HEIF extensions through model image registration and host OCR.
    #[tokio::test]
    async fn read_file_accepts_heic_and_heif() {
        let mut fixture = TransferFixture::new();
        fixture.tools.systemOperationHost = Some(Arc::new(LanguageHost));
        let bytes = include_bytes!("../../../../foundation/util/tests/fixtures/heif-checker-64.heic");
        for path in ["/operitapp/data/photo.HEIC", "/operitapp/data/photo.heif"] {
            fixture.files.writeFileBytes(path, bytes).unwrap();
            let direct = fixture.tools.readFile(&transfer_call("read_file", &[
                ("path", path), ("direct_image", "true"),
            ])).await;
            let ToolResultData::FileContentData(direct) = direct.result else {
                panic!("Expected image link: {:?}", direct.error);
            };
            let id = direct.content.strip_prefix("<link type=\"image\" id=\"")
                .and_then(|tag| tag.strip_suffix("\"></link>"))
                .expect("canonical image link");
            let pool = operit_util::ImagePoolManager::ImagePoolManager::get_image(id).unwrap();
            assert!(matches!(pool.mime_type.as_str(), "image/jpeg" | "image/png"));
            assert_eq!((pool.width, pool.height), (64, 64));
            operit_util::ImagePoolManager::ImagePoolManager::remove_image(id);

            let ocr = fixture.tools.readFile(&transfer_call("read_file", &[("path", path)])).await;
            let ToolResultData::FileContentData(ocr) = ocr.result else {
                panic!("Expected OCR output: {:?}", ocr.error);
            };
            assert_eq!(ocr.content, "OCR host received PNG");
        }
        let temp = operit_vfs::VfsPath::runtimeDataPath(
            operit_util::RuntimeStorageLayout::RUNTIME_CLEAN_ON_EXIT_DIR_PATH,
        ).unwrap();
        assert!(fixture.files.listFiles(&temp).unwrap().is_empty());
    }

    /// Requires the typed response emitted by a successful local transfer endpoint.
    fn transfer_data(result: ToolResult) -> serde_json::Value {
        assert!(result.success, "{:?}", result.error);
        match result.result {
            ToolResultData::JsonResultData(data) => data.value,
            _ => panic!("Expected transfer JSON"),
        }
    }

    /// Publishes verified bytes and keeps every externally returned destination virtual.
    #[test]
    fn vfs_transfer_publishes_verified_chunks_and_reads_bounded_ranges() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        use sha2::{Digest, Sha256};
        let fixture = TransferFixture::new();
        let tools = &fixture.tools;
        let destination = "/operitapp/data/transfers/success.bin";
        let begin = transfer_data(tools.fsTransferBegin(&transfer_call("__fs_transfer_begin", &[
            ("destination_path", destination), ("expected_size", "11"),
        ])));
        assert_eq!(begin["destination"], destination);
        let id = begin["transferId"].as_str().unwrap();
        let files = &fixture.files;
        assert!(!files.fileExists(destination).unwrap().exists);
        for (offset, bytes) in [(0, b"hello ".as_slice()), (6, b"world".as_slice())] {
            transfer_data(tools.fsTransferChunk(&transfer_call("__fs_transfer_chunk", &[
                ("transfer_id", id), ("offset", &offset.to_string()), ("content_base64", &STANDARD.encode(bytes)),
            ])));
        }
        let hash = format!("{:x}", Sha256::digest(b"hello world"));
        let commit = transfer_data(tools.fsTransferCommit(&transfer_call("__fs_transfer_commit", &[
            ("transfer_id", id), ("expected_sha256", &hash),
        ])));
        assert_eq!(commit["path"], destination);
        assert_eq!(commit["size"], 11);
        assert_eq!(commit["sha256"], hash);
        assert_eq!(files.readFileBytes(destination).unwrap(), b"hello world");
        let chunk = transfer_data(tools.fsReadChunk(&transfer_call("__fs_read_chunk", &[
            ("source_path", destination), ("offset", "6"), ("length", "3"),
        ])));
        assert_eq!(STANDARD.decode(chunk["contentBase64"].as_str().unwrap()).unwrap(), b"wor");
        assert_eq!(chunk["totalSize"], 11);
        assert_eq!(chunk["eof"], false);
        assert!(!tools.fsReadChunk(&transfer_call("__fs_read_chunk", &[
            ("source_path", destination), ("offset", "0"), ("length", "524289"),
        ])).success);
    }

    /// Failed size and hash checks discard partial sessions without publishing files.
    #[test]
    fn vfs_transfer_integrity_failure_discards_the_partial_session() {
        use base64::{Engine, engine::general_purpose::STANDARD};
        let fixture = TransferFixture::new();
        let tools = &fixture.tools;
        let files = &fixture.files;
        for (name, expected, reason) in [("bad-hash", "3", "SHA-256 mismatch"), ("incomplete", "4", "Transfer incomplete")] {
            let destination = format!("/operitapp/data/transfers/{name}.bin");
            let begin = transfer_data(tools.fsTransferBegin(&transfer_call("__fs_transfer_begin", &[
                ("destination_path", &destination), ("expected_size", expected),
            ])));
            let id = begin["transferId"].as_str().unwrap();
            transfer_data(tools.fsTransferChunk(&transfer_call("__fs_transfer_chunk", &[
                ("transfer_id", id), ("offset", "0"), ("content_base64", &STANDARD.encode(b"abc")),
            ])));
            let result = tools.fsTransferCommit(&transfer_call("__fs_transfer_commit", &[
                ("transfer_id", id), ("expected_sha256", "invalid"),
            ]));
            assert!(!result.success);
            assert!(result.error.unwrap().starts_with(reason));
            assert!(!files.fileExists(&destination).unwrap().exists);
            assert!(!files.fileExists(&format!("/operitapp/data/transfers/operit-part-{id}")).unwrap().exists);
            let retry = tools.fsTransferCommit(&transfer_call("__fs_transfer_commit", &[
                ("transfer_id", id), ("expected_sha256", "invalid"),
            ]));
            assert!(!retry.success);
            assert!(retry.error.unwrap().starts_with("Unknown or finished transfer session"));
        }
    }

    /// Uses the same invocation directory for transfer ingress and other file tools.
    #[tokio::test]
    async fn vfs_transfer_relative_paths_use_the_current_file_directory() {
        let fixture = TransferFixture::new();
        let storage = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
            fixture.root.join("runtime"), fixture.root.join("workspaces"),
        ));
        let directory = operit_store::ChatOutputStore::ChatOutputStore::new(storage)
            .bind("transfer-chat", 1_700_000_000_000, None).await.unwrap();
        let context = ToolRuntimeContext {
            callerName: None,
            callerChatId: Some("transfer-chat".into()), callerParticipantId: None,
            workspacePath: None, workspaceFolders: Vec::new(),
             extensionOwner: "main".into(),
            executionData: Default::default(),
        };
        assert_eq!(ToolExecutionManager::scopeToolRuntimeContext(context.clone(), async {
            fixture.tools.transferPath("received.bin")
        }).await.unwrap(), format!("{directory}/received.bin"));
        let workspace = "/operitapp/workspaces/transfer";
        let context = ToolRuntimeContext { workspacePath: Some(workspace.into()), ..context };
        assert_eq!(ToolExecutionManager::scopeToolRuntimeContext(context, async {
            fixture.tools.transferPath("received.bin")
        }).await.unwrap(), format!("{workspace}/received.bin"));
        assert!(fixture.tools.transferPath("received.bin").is_err());
    }

    /// Native projections replace model attributes and resolve only exact declarations.
    #[tokio::test]
    async fn display_events_use_authoritative_declarations_and_explicit_proxy_targets() {
        use operit_util::MarkdownRenderStream::MarkdownRenderEventStream;
        let fixture = PipelineFixture::new().await;
        for (markup, expected) in [
            (r#"<tool name="read_file" display="forged"><param name="path">/remote/a</param></tool>"#, BuiltinToolName::ReadFile.display()),

            (r#"<tool name="custom_read_file" display="forged"></tool>"#, None),
        ] {
            let mut events = MarkdownRenderEventStream::fromContent(markup.to_string());
            for event in &mut events { fixture.handler.decorateToolDisplayEvent(event).await; }
            let xml = events.iter().filter_map(|event| event.xml.as_ref())
                .find(|xml| xml.tagName.as_deref() == Some("tool") && xml.isClosed == Some(true)).unwrap();
            let display = xml.attributes.as_ref().unwrap().get("display")
                .map(|value| serde_json::from_str::<operit_plugin_sdk::js_sdk::tool_display::ToolDisplayDeclaration>(value).unwrap());
            assert_eq!(display, expected, "{markup}");
        }
    }

    /// MCP discovery must produce executors without ordinary package preferences and honor disablement.
    #[tokio::test(flavor = "current_thread")]
    async fn mcp_tools_register_without_ordinary_package_enablement() {
        use crate::tools::mcp_runtime::{MCPLocalServer::MCPLocalServer, plugins::MCPBridge::MCPBridge};
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        let mut fixture = PipelineFixture::new().await;
        let context = fixture.handler.getContext();
        operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(context.runtimeStorageHost.clone().unwrap());
        operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(context.runtimeSqliteHost.clone().unwrap());
        let manager = fixture.handler.getOrCreatePackageManager();
        let id = format!("mcp-registration-{}", uuid::Uuid::new_v4());
        let local = MCPLocalServer::getInstance(&context).await;
        local.addOrUpdateMCPServer(id.clone(), "unused".into(), vec![], BTreeMap::new(), false, vec![]).await.unwrap();
        let mcp = MCPManager::getInstance(context.clone());
        mcp.registerServerFromEndpoint(id.clone(), "mcp://registration-test".into(), String::new());
        let bridge = MCPBridge::getInstance(&context);
        bridge.cacheTools(id.clone(), vec![serde_json::json!({"name":"list_apks","description":"List APKs"})]);
        let package = RuntimePackageManager::editAsync(&manager, |guard| {
            let id = id.clone();
            Box::pin(async move {
                guard.setAvailablePackage("disabled_script".into(), operit_plugin_sdk::package::ToolPackage::default());
                assert!(guard.getEffectivePackageTools("disabled_script").await.is_none());
                assert!(!guard.isPackageEnabled(&id).await);
                assert!(guard.usePackageInternal(&id).await.contains("list_apks"));
                guard.getEffectivePackageTools(&id).await.expect("enabled MCP must expose executable tools")
            })
        }).await;
        fixture.handler.registerPackageTools(manager.clone(), package);
        assert!(fixture.handler.hasToolExecutor(&format!("{id}:list_apks")));
        assert!(manager.load().catalogPackageNames().contains(&id));
        local.setServerEnabled(&id, false).await.unwrap();
        assert!(manager.load_full().getEffectivePackageTools(&id).await.is_none());
        assert!(RuntimePackageManager::prepareMcpPackage(&manager, &id).await.unwrap_err().starts_with("MCP server is disabled:"));
        assert!(!manager.load().catalogPackageNames().contains(&id));
        local.setServerEnabled(&id, true).await.unwrap();
        assert!(manager.load().catalogPackageNames().contains(&id));
        mcp.unregisterServer(&id);
        bridge.unregisterMcpService(&id);
    }

    /// Validates all config writers and preserves MCP identity and history after startup fails.
    #[tokio::test(flavor = "current_thread")]
    async fn mcp_failed_start_remains_configured_and_invalid_edits_are_atomic() {
        use crate::tools::mcp_runtime::{MCPLocalServer::{MCPLocalServer, CachedToolInfo}, plugins::MCPBridge::MCPBridge};
        let mut fixture = PipelineFixture::new().await;
        let context = fixture.handler.getContext();
        operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(context.runtimeStorageHost.clone().unwrap());
        operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(context.runtimeSqliteHost.clone().unwrap());
        let local = MCPLocalServer::getInstance(&context).await;
        let id = format!("mcp-config-{}", uuid::Uuid::new_v4());
        let config = serde_json::json!({"mcpServers": { (id.clone()): {"url":"https://test.invalid/mcp", "type":"streamable_http"}}});
        local.mergeConfigFromJsonWithScope(&config.to_string(), "device").await.unwrap();
        let saved = local.getMCPServer(&id).await.unwrap();
        assert_eq!(saved.r#type.as_deref(), Some("streamable-http"));
        let invalid = serde_json::json!({"url":"https://test.invalid/mcp", "type":"invalid-transport"});
        assert!(local.savePluginConfig(&id, &invalid.to_string()).await.unwrap_err().contains("Unsupported MCP connection type"));
        assert_eq!(local.getMCPServer(&id).await.unwrap(), saved);
        let invalidImport = serde_json::json!({"mcpServers": {"invalid-new-mcp":invalid}}).to_string();
        assert!(local.mergeConfigFromJson(&invalidImport).await.is_err());
        assert!(local.mergeConfigFromJsonWithScope(&invalidImport, "device").await.is_err());
        assert!(local.getMCPServer("invalid-new-mcp").await.is_none());

        local.recordStartSuccess(id.clone(), vec![CachedToolInfo { name:"old-tool".into(), ..Default::default() }]).unwrap();
        let history = local.getServerStatus(&id).unwrap();
        let manager = fixture.handler.getOrCreatePackageManager();
        let bridge = MCPBridge::getInstance(&context);
        for _ in 0..2 {
            let error = fixture.handler.getToolExecutorOrActivate(&format!("{id}:old-tool")).await.unwrap_err();
            assert_eq!(error, "HTTP host is not configured");
            let runtime = bridge.getServiceInfo(&id).unwrap();
            assert!(!runtime.active && !runtime.ready);
            assert_eq!(runtime.lastError.as_deref(), Some(error.as_str()));
            let failed = local.getServerStatus(&id).unwrap();
            assert_eq!(failed.lastStartTime, history.lastStartTime);
            assert_eq!(failed.cachedTools, history.cachedTools);
            assert!(failed.errorMessage.is_some());
            bridge.unregisterMcpService(&id);
            MCPManager::getInstance(context.clone()).unregisterServer(&id);
        }
        local.recordStartSuccess(id.clone(), vec![]).unwrap();
        let recovered = local.getServerStatus(&id).unwrap();
        assert!(recovered.errorMessage.is_none());
        assert_eq!(recovered.cachedTools, Some(vec![]));
        local.setServerEnabled(&id, false).await.unwrap();
        assert!(RuntimePackageManager::prepareMcpPackage(&manager, &id).await.unwrap_err().starts_with("MCP server is disabled:"));
    }

    /// Discovery stays read-only, but executing any package tool requires approval in restricted AI modes.
    #[tokio::test(flavor = "current_thread")]
    async fn package_activation_is_read_only_but_package_execution_requires_write_approval() {
        static ASSETS: &[RuntimePluginAsset] = &[RuntimePluginAsset {
            name: "clock_probe.js", sha256: "", source: BundledAssetSource::Embedded(br#"/* METADATA
            {"name":"clock_probe","description":"Clock query tools","enabledByDefault":true,
             "tools":[{"name":"get_current_date","description":"Get the current date and time","parameters":[],"display":{"label":{"en":"Clock","fr":"Horloge"},"icon":"time"}}]}
            */"#),
        }];
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        for mode in [AiPermissionMode::ReadOnly, AiPermissionMode::WorkspaceWrite] {
            let mut fixture = PipelineFixture::with_package_assets(Some(ASSETS)).await;
            let context = fixture.handler.getContext();
            operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(context.runtimeStorageHost.unwrap());
            operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(context.runtimeSqliteHost.unwrap());

            let manager = fixture.handler.getOrCreatePackageManager();
            load_registry(&manager).await;
            let permissions = fixture.handler.getToolPermissionSystem();
            permissions.saveAiPermissionMode(mode).await.unwrap();
            let approvals = Arc::new(AtomicUsize::new(0));
            let requested = approvals.clone();
            permissions.setAsyncPermissionRequester(move |_, _, _| {
                requested.fetch_add(1, Ordering::SeqCst);
                async { crate::tools::ToolPermissionSystem::PermissionRequestResult::DENY }
            });
            crate::tools::ToolRegistration::registerPackageActivationTool(&mut fixture.handler);
            let manager = fixture.handler.getOrCreatePackageManager();
            let enabled = manager.load_full().getEnabledPackageNames().await;
            assert!(!manager.load_full().isPackageActivated("clock_probe"));
            let result = fixture.handler.executeToolInvocation(
                &ToolCall { name: "use_package".into(), parameters: BTreeMap::from_iter([
                    ("package_name".into(), serde_json::json!("clock_probe")),
                ]) },
                ToolExecutionPolicy::Ai,
            ).await.unwrap();
            assert!(result[0].success, "{:?}", result[0].error);
            assert_eq!(approvals.load(Ordering::SeqCst), 0);
            assert!(manager.load_full().isPackageActivated("clock_probe"));
            assert_eq!(manager.load_full().getEnabledPackageNames().await, enabled);
            assert!(fixture.handler.hasToolExecutor("clock_probe:get_current_date"));
            assert_eq!(fixture.handler.toolDisplayDeclaration("clock_probe:get_current_date").await.unwrap().label["fr"], "Horloge");
            assert_eq!(fixture.handler.getToolVisibility("clock_probe:get_current_date"), Some(ToolRegistrationVisibility::PUBLIC));

            let mut requests = vec![ToolCall {
                name: "clock_probe:get_current_date".into(),
                parameters: BTreeMap::new(),
            }];
            for operation in ["send_message", "get_task", "cancel_task"] {
                let name = format!("a2a.permission_probe:{operation}");
                fixture.handler.registerAsyncTool(
                    name.clone(),
                    Box::new(crate::tools::a2a::A2AToolExecutor::A2AToolExecutor::new(
                        fixture.handler.getContext(),
                    )),
                );
                requests.push(ToolCall {
                    name,
                    parameters: BTreeMap::from_iter([
                        ("message".into(), serde_json::json!("Probe")),
                        ("task_id".into(), serde_json::json!("task-1")),
                    ]),
                });
            }
            for (index, request) in requests.iter().enumerate() {
                let turn = ToolRuntimeContext {
                    callerName: None, callerChatId: Some("approval-chat".into()), callerParticipantId: None,
                    workspacePath: None, workspaceFolders: Vec::new(),
                    extensionOwner: "config-owner".into(), executionData: Default::default(),
                };
                let result = ToolExecutionManager::scopeToolRuntimeContext(turn, fixture.handler.executeToolInvocation(
                    request,
                    ToolExecutionPolicy::Ai,
                )).await.unwrap();
                assert!(!result[0].success, "{}", request.name);
                assert_eq!(result[0].error.as_deref(), Some("User denied the tool execution."));
                assert_eq!(approvals.load(Ordering::SeqCst), index + 1, "{}", request.name);
            }
        }
    }

    /// Exercises the real public API engine: plugin exceptions and runaway scripts are bounded, and later calls recover.
    #[tokio::test(flavor = "current_thread")]
    async fn configuration_public_api_deadline_isolates_broken_scripts() {
        use std::io::{Cursor, Write};
        use crate::tools::packTool::RuntimePackageManager::RuntimePackageManager;
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, content) in [
            ("manifest.json", r#"{"schema_version":1,"toolpkg_id":"configuration_probe","api_version":"2.0.0","main":"main.js","public_api":"api.ts","enabled_by_default":true}"#),
            ("api.ts", "export {};"),
            ("main.js", r#"
                exports.resolve = function(event) {
                    if (event.payload.mode === 'error') throw new Error('missing provider');
                    if (event.payload.mode === 'loop') { while (true) {} }
                    return { ready: true };
                };
                exports.registerToolPkg = function() {
                    ToolPkg.registerApi({ name: 'chat.configuration.resolve', function: exports.resolve });
                };
            "#),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(content.as_bytes()).unwrap();
        }
        let assets = Box::leak(vec![RuntimePluginAsset {
            name: "configuration_probe.toolpkg", sha256: "",
            source: BundledAssetSource::Embedded(Box::leak(zip.finish().unwrap().into_inner().into_boxed_slice())),
        }].into_boxed_slice());
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        let mut fixture = PipelineFixture::with_package_assets(Some(assets)).await;
        fixture.handler.authenticatedExtensionOwner = None;
        fixture.handler.editState(|state| state.context.systemOperationHost = Some(Arc::new(LanguageHost)));

        let context = fixture.handler.getContext();
        operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(context.runtimeStorageHost.unwrap());
        operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(context.runtimeSqliteHost.unwrap());
        let shared = fixture.handler.getOrCreatePackageManager();
        load_registry(&shared).await;
        let manager = RuntimePackageManager::readySnapshot(shared).await.unwrap();
        assert!(manager.getToolPkgLoadIssues().is_empty(), "{:?}", manager.getToolPkgLoadIssues());
        // Window requests authenticate the bound engine even when JavaScript
        // supplies a forged package name; foreign/unregistered UI routes fail.
        fixture.handler.editState(|state| state.context.floatingWindowHost = Some(Arc::new(
            |request: serde_json::Value| async move { Ok(request) },
        )));
        assert!(fixture.handler.floating_window_command(serde_json::json!({"operation":"list"})).await
            .unwrap_err().contains("authenticated"));
        let bound = fixture.handler.for_toolpkg_execution_context(
            &operit_plugin_sdk::javascript::ToolPkgExecutionContext {
                context_key: "window-ownership-test".into(),
                api_version: "2.0.0".into(),
                text_resource_host: Arc::new(manager.toolPkgManager().clone()),
                container_package_name: "configuration_probe".into(),
            },
        ).unwrap();
        let response = bound.floating_window_command(serde_json::json!({
            "operation":"list", "packageName":"foreign-plugin",
        })).await.unwrap();
        assert_eq!(response["packageName"], "configuration_probe");
        assert!(bound.floating_window_command(serde_json::json!({
            "operation":"open", "id":"pet", "route":"toolpkg:foreign:ui:pet",
        })).await.unwrap_err().contains("executing enabled package"));
        assert!(bound.floating_window_command(serde_json::json!({
            "operation":"set", "id":"pet", "visible":true, "route":"toolpkg:foreign:ui:pet",
        })).await.unwrap_err().contains("executing enabled package"));
        let response = bound.floating_window_command(serde_json::json!({
            "operation":"set", "id":"pet", "visible":false, "packageName":"foreign-plugin",
        })).await.unwrap();
        assert_eq!(response["packageName"], "configuration_probe");
        for (mode, expected_error) in [("ready", None), ("error", Some("missing provider")), ("loop", Some("timed out")), ("ready", None)] {
            let started = std::time::Instant::now();
            let result = manager.invokeToolPkgPublicApiWithTimeoutMillis(
                "configuration_probe", "chat.configuration.resolve", serde_json::json!({"mode":mode}),
                if mode == "loop" { 100 } else { 1_000 },
            ).await;
            if let Some(expected) = expected_error {
                let error = result.unwrap_err();
                assert!(error.contains(expected), "{mode}: {error}");
            } else {
                assert_eq!(result.unwrap(), serde_json::json!({"ready":true}));
            }
            assert!(started.elapsed() < std::time::Duration::from_secs(5));
        }
        drop(bound);
        manager.executionEngineShutdown()();
        drop(manager);
        operit_store::db::AppDatabase::AppDatabase::closeDatabase();
    }

    /// A broken theme archive stays visible as an issue while unrelated packages and command snapshots work.
    #[tokio::test(flavor = "current_thread")]
    async fn broken_theme_does_not_block_healthy_packages_or_registry_commands() {
        use std::io::{Cursor, Write};
        use crate::tools::packTool::RuntimePackageManager::RuntimePackageManager;
        use operit_store::RuntimeStorageHost::{setDefaultRuntimeStorageHost, setDefaultRuntimeSqliteHost};

        fn archive(manifest: serde_json::Value) -> &'static [u8] {
            let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
            zip.start_file("manifest.json", zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(&serde_json::to_vec(&manifest).unwrap()).unwrap();
            zip.start_file("data.txt", zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(b"healthy resource").unwrap();
            Box::leak(zip.finish().unwrap().into_inner().into_boxed_slice())
        }
        let assets = Box::leak(vec![
            RuntimePluginAsset { name: "healthy.toolpkg", sha256: "", source: BundledAssetSource::Embedded(archive(serde_json::json!({
                "toolpkg_id":"healthy_plugin", "resources":[{"key":"text","path":"data.txt","mime":"text/plain"}]
            }))) },
            RuntimePluginAsset { name: "broken_theme.toolpkg", sha256: "", source: BundledAssetSource::Embedded(archive(serde_json::json!({
                "toolpkg_id":"broken_theme", "themes":[{"id":"default","path":"theme.json","preview":"preview.png","files":[
                    {"path":"theme.json","mediaType":"application/json"}, {"path":"preview.png","mediaType":"image/png"}
                ]}]
            }))) },
        ].into_boxed_slice());
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        let fixture = PipelineFixture::with_package_assets(Some(assets)).await;
        let context = fixture.handler.getContext();
        setDefaultRuntimeStorageHost(context.runtimeStorageHost.clone().unwrap());
        setDefaultRuntimeSqliteHost(context.runtimeSqliteHost.clone().unwrap());
        let shared = fixture.handler.getOrCreatePackageManager();
        assert!(RuntimePackageManager::edit(&shared, |owner| owner.claimInitialPackageRegistryLoad()).await.unwrap());
        let readiness = shared.load_full().packageRegistryReadiness();
        let waiter = tokio::spawn(async move { readiness.wait_until_ready().await });
        tokio::task::yield_now().await;
        assert!(!waiter.is_finished());
        RuntimePackageManager::reloadRegistry(Arc::clone(&shared)).await.unwrap();
        assert_eq!(waiter.await.unwrap(), Ok(()));
        let manager = shared.load_full();
        assert!(manager.getAvailablePackages().contains_key("healthy_plugin"));
        assert!(!manager.getAvailablePackages().contains_key("broken_theme"));
        let issues = manager.getToolPkgLoadIssues();
        assert_eq!(issues.len(), 1, "unexpected package failures: {issues:?}");
        assert!(issues[0].sourcePath.contains("broken_theme.toolpkg"));
        drop(manager);
        let manager = shared;
        let snapshot = RuntimePackageManager::readySnapshot(Arc::clone(&manager)).await.unwrap();
        assert!(snapshot.getAvailablePackages().contains_key("healthy_plugin"));
        assert_eq!(snapshot.getToolPkgLoadIssues().len(), 1);
        // Cached failures and subsequent rescans must preserve the same isolation.
        RuntimePackageManager::reloadRegistry(Arc::clone(&manager)).await.unwrap();
        let snapshot = RuntimePackageManager::readySnapshot(manager).await.unwrap();
        assert!(snapshot.getAvailablePackages().contains_key("healthy_plugin"));
        assert_eq!(snapshot.getToolPkgLoadIssues().len(), 1);
    }

    #[derive(Default)]
    struct LifecycleProbe { events: Mutex<Vec<&'static str>> }
    impl LifecycleProbe {
        /// Records an event while checking that dispatch enters the actual hook scope.
        fn record(&self, event: &'static str) {
            let context = ToolExecutionManager::currentToolInvocationContext().unwrap();
            assert!(context.isHookActive(self.id()));
            self.events.lock().unwrap().push(event);
        }
        /// Takes the complete event sequence for one invocation.
        fn take(&self) -> Vec<&'static str> { std::mem::take(&mut *self.events.lock().unwrap()) }
    }
    impl AIToolHook for LifecycleProbe {
        /// Identifies the probe so recursive dispatch can be detected.
        fn id(&self) -> &str { "test.lifecycle" }
        /// Records request notification in its native scope.
        fn onToolCallRequested(&self, _: &AITool) { self.record("requested"); }
        /// Records admission interception in its native scope.
        fn onToolCallIntercept(&self, _: &AITool) -> AIToolHookDecision { self.record("intercept"); AIToolHookDecision::Allow }
        /// Records only real AI permission decisions.
        fn onToolPermissionChecked(&self, _: &AITool, _: bool, _: Option<&str>) { self.record("permission"); }
        /// Records actual executor start.
        fn onToolExecutionStarted(&self, _: &AITool) { self.record("started"); }
        /// Records one returned result.
        fn onToolExecutionResult(&self, _: &AITool, _: &ToolResult) { self.record("result"); }
        /// Records pipeline failure.
        fn onToolExecutionError(&self, _: &AITool, _: &str) { self.record("error"); }
        /// Records terminal cleanup, including cancellation outside the future's poll scope.
        fn onToolExecutionFinished(&self, _: &AITool) { self.record("finished"); }
    }

    #[derive(Default)]
    struct SharedProbe {
        accessCalls: AtomicUsize,
        calls: AtomicUsize,
        closed: tokio::sync::Notify,
    }
    impl SharedToolExecutor for SharedProbe {
        /// Prepares a probe once and counts access reads only under the native AI policy.
        fn prepare<'a>(&'a self, request: &'a ToolCall, context: &'a ToolInvocationContext, checkAccess: bool)
            -> Result<crate::ToolExecutionManager::PreparedToolInvocation<'a>, String> {
            let access = checkAccess.then(|| {
                self.accessCalls.fetch_add(1, Ordering::SeqCst);
                ToolAccessSpec { effect: ToolEffect::WRITE, boundary: ToolBoundary::None }
            });
            let invoke = Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                match request.parameters.get("op").and_then(Value::as_str) {
                    Some("next") => self.closed.notified().await,
                    Some("close") => self.closed.notify_one(),
                    _ => {}
                }
                let value = json!({
                    "parameters": request.parameters,
                    "owner": context.host().authenticatedExtensionOwner,
                    "turn": context.turnSnapshot(),
                    "hookActive": context.isHookActive("outer-hook"),
                });
                vec![ToolResult { toolName: request.name.clone(), success: true,
                    result: ToolResultData::JsonResultData(operit_plugin_sdk::js_sdk::results::JsonResultData { value }), error: None }]
            });
            Ok(crate::ToolExecutionManager::PreparedToolInvocation { access, invoke })
        }
    }

    /// Creates the exact structured request consumed by the production JS execution adapter.
    fn probeRequest(parameters: Value) -> JsToolCallRequest {
        JsToolCallRequest { tool_type: "default".into(), tool_name: "pipeline_probe".into(),
            parameters: serde_json::from_value(parameters).unwrap(), device: None }
    }

    /// Removes native serialization tags at the public SDK boundary while preserving package contracts.
    #[tokio::test]
    async fn sdk_results_omit_native_type_tags_and_forward_presentations() {
        use operit_plugin_sdk::js_sdk::results::{FileOperationData, JsonResultData};
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        let mut fixture = PipelineFixture::new().await;
        let native = ToolResultData::FileOperationData(FileOperationData {
            operation: "write".into(), path: "/a".into(), successful: true, details: "written".into(),
        });
        let business = json!({"__type":"PackageOwnedType", "value":42});
        let presentation = json!({"$operitToolResult":{"display":{"diff":"+source"},"model":"changed"}});
        for (data, expected) in [
            (native.clone(), native.toBusinessValue()),
            (ToolResultData::JsonResultData(JsonResultData { value: business.clone() }), business),
            (ToolResultData::fromPackageValue(presentation.clone()).unwrap(), presentation),
        ] {
            fixture.handler.registerAsyncTool("pipeline_probe".into(), Box::new(AsyncFnToolExecutor {
                validate: Arc::new(|_| ToolValidationResult { valid: true, errorMessage: String::new() }),
                invoke: Arc::new(move |_, _| {
                    let data = data.clone();
                    Box::pin(async move { ToolResult {
                        toolName: "pipeline_probe".into(), success: true, result: data, error: None,
                    } })
                }), effect: ToolEffect::READ,
            }));
            let reply = fixture.handler.execute_tool_call(probeRequest(json!({}))).await;
            assert!(reply.success, "{:?}", reply.error);
            let JsToolCallResultData::Value(value) = reply.data else { panic!("Expected JSON") };
            assert_eq!(value, expected);
        }
        assert!(native.toBusinessValue().get("__type").is_none());
        assert!(serde_json::to_value(native).unwrap().get("__type").is_some());
    }

    /// Exercises typed screen conversion and Host callback delivery through the actual tool pipeline.
    #[tokio::test]
    async fn resident_screen_calls_resume_after_typed_tool_pipeline_completion() {
        use operit_plugin_sdk::js_sdk::results::{
            TerminalImplementation, TerminalSessionScreenResultData, TerminalType,
        };
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        let mut fixture = PipelineFixture::new().await;
        fixture.handler.registerBuiltinTool(BuiltinToolName::GetTerminalSessionScreen, Box::new(FnToolExecutor {
            validate: Arc::new(|_| ToolValidationResult { valid: true, errorMessage: String::new() }),
            effect: ToolEffect::READ,
            invoke: Arc::new(|tool| {
                let session = tool.parameters.iter().find(|parameter| parameter.name == "session_id").unwrap();
                ToolResult { toolName: tool.name.clone(), success: true, error: None,
                    result: ToolResultData::TerminalSessionScreenResultData(TerminalSessionScreenResultData {
                        sessionId: session.value.clone(), platform: "android".into(),
                        terminal: TerminalImplementation::AndroidSystem, terminalType: TerminalType::Shell,
                        rows: 1, cols: 16384, content: "x".repeat(16384), commandRunning: false,
                    }),
                }
            }),
        }), ToolRegistrationVisibility::PUBLIC);
        let engine = operit_js_bridge::javascript::JsEngine::JsEngine::new(Arc::new(fixture.handler.clone())).await.unwrap();
        let script = r#"
            exports.sweep = async function(params) {
                for (let index = 0; index < 128; index++) {
                    const screen = await Tools.System.terminal.screen(params.session);
                    if (screen.sessionId !== params.session || screen.content.length !== 16384)
                        throw new Error('Screen result crossed owners or lost data');
                }
                return params.session;
            };
        "#;
        let calls = (0..8).map(|index| {
            let engine = engine.clone();
            async move {
                let session = format!("screen-{index}");
                let params = BTreeMap::from([
                    ("session".into(), json!(session)), ("__operit_package_lang".into(), json!("en")),
                ]);
                let output = engine.execute_script_function(script, "sweep", &params,
                    &BTreeMap::new(), None, true, None).await.unwrap().unwrap();
                assert_eq!(serde_json::from_str::<String>(&output).unwrap(), session);
            }
        });
        hostTimeout(15_000, futures_util::future::join_all(calls)).await
            .expect("Completed typed screen tools must resume all resident calls");
        engine.destroy();
    }

    /// Proves AI admission remains active while the same executor is direct and hook-free for JS.
    #[tokio::test]
    async fn ai_and_js_share_executors_but_not_lifecycle_or_permissions() {
        let mut fixture = PipelineFixture::new().await;
        let probe = Arc::new(SharedProbe::default());
        let hooks = Arc::new(LifecycleProbe::default());
        fixture.handler.registerSharedTool("pipeline_probe".into(), probe.clone(), ToolRegistrationVisibility::PUBLIC);
        fixture.handler.addToolHook(hooks.clone());
        let approvals = Arc::new(AtomicUsize::new(0));
        let approvalsInCallback = approvals.clone();
        fixture.handler.getToolPermissionSystem().setAsyncPermissionRequester(move |_, _, _| {
            approvalsInCallback.fetch_add(1, Ordering::SeqCst);
            async { crate::tools::ToolPermissionSystem::PermissionRequestResult::DENY }
        });
        let payload = json!({"null":null,"array":[1,false,{"value":null}],"text":"{\"key\":null}",
            "integer":{"kind":"integer","value":"9223372036854775807"},"blob":{"kind":"blob","value":[0,255]}});
        let request = probeRequest(payload.clone());
        let denied = fixture.handler.executeToolInvocation(&ToolCall { name: request.qualified_tool_name(), parameters: request.parameters.clone() },
            ToolExecutionPolicy::Ai).await.unwrap();
        assert!(!denied[0].success);
        assert_eq!(probe.calls.load(Ordering::SeqCst), 0);
        assert_eq!(approvals.load(Ordering::SeqCst), 1);
        assert_eq!(hooks.take(), ["requested","intercept","permission","result","finished"]);
        let result = fixture.handler.execute_tool_call(request).await;
        assert!(result.success, "{:?}", result.error);
        let JsToolCallResultData::Value(value) = result.data else { panic!("Expected structured JSON") };
        assert_eq!(value["parameters"], payload);
        assert_eq!(probe.accessCalls.load(Ordering::SeqCst), 1);
        assert_eq!(probe.calls.load(Ordering::SeqCst), 1);
        assert_eq!(approvals.load(Ordering::SeqCst), 1);
        assert!(hooks.take().is_empty());
        fixture.handler.getToolPermissionSystem().saveAiPermissionMode(AiPermissionMode::Full).await.unwrap();
        let request = probeRequest(payload);
        let allowed = fixture.handler.executeToolInvocation(
            &ToolCall { name: request.qualified_tool_name(), parameters: request.parameters },
            ToolExecutionPolicy::Ai,
        ).await.unwrap();
        assert!(allowed[0].success);
        assert_eq!(hooks.take(), ["requested", "intercept", "started", "result", "finished"]);
        assert_eq!(probe.calls.load(Ordering::SeqCst), 2);
        assert_eq!(probe.accessCalls.load(Ordering::SeqCst), 2);
        assert_eq!(approvals.load(Ordering::SeqCst), 1);
    }

    /// Neutral SDK identity survives native scheduling without exposing provider execution data.
    #[tokio::test]
    async fn sdk_caller_identity_uses_captured_native_turn() {
        let fixture = PipelineFixture::new().await;
        let turn = ToolRuntimeContext {
            callerName: None,
            callerChatId: Some("summary-chat".into()), callerParticipantId: Some("opaque-participant".into()),
            workspacePath: None, workspaceFolders: Vec::new(),
            extensionOwner: "independent.configuration.provider".into(),
            executionData: serde_json::from_value(json!({"private":"provider-only"})).unwrap(),
        };
        let host = ToolExecutionManager::scopeToolRuntimeContext(turn, async {
            fixture.handler.capture_tool_invocation_host()
        }).await;
        assert_eq!(host.toolpkg_caller_context(), Some(json!({
            "callerName": null,
            "chatId":"summary-chat", "participantId":"opaque-participant",
            "extensionOwner":"independent.configuration.provider",
        })));
        assert_eq!(fixture.handler.capture_tool_invocation_host().toolpkg_caller_context(), Some(json!({})));
    }

    /// A captured AI turn must not promote direct JS requests into AI admission.
    #[tokio::test]
    async fn js_tools_in_ai_turn_skip_all_lifecycle_and_permissions() {
        let mut fixture = PipelineFixture::new().await;
        let hooks = Arc::new(LifecycleProbe::default());
        let probe = Arc::new(SharedProbe::default());
        fixture.handler.addToolHook(hooks.clone());
        fixture.handler.registerSharedTool("pipeline_probe".into(), probe.clone(), ToolRegistrationVisibility::INTERNAL);
        fixture.handler.getToolPermissionSystem().setAsyncPermissionRequester(|_, _, _| async {
            panic!("Direct JS must never request AI approval");
        });
        let turn = ToolRuntimeContext {
            callerName: None,
            callerChatId: Some("direct-in-ai-turn".into()), callerParticipantId: None,
            workspacePath: None, workspaceFolders: Vec::new(),
            extensionOwner: "configuration-owner".into(), executionData: Default::default(),
        };
        let host = ToolExecutionManager::scopeToolRuntimeContext(turn.clone(), async {
            fixture.handler.capture_tool_invocation_host()
        }).await;
        for payload in [json!({"value":null}), json!({"value":42})] {
            let result = host.execute_tool_call(probeRequest(payload.clone())).await;
            assert!(result.success, "{:?}", result.error);
            let JsToolCallResultData::Value(value) = result.data else { panic!("Expected structured JSON") };
            assert_eq!(value["turn"], serde_json::to_value(&turn).unwrap());
            assert_eq!(value["parameters"], payload);
        }
        assert_eq!(probe.calls.load(Ordering::SeqCst), 2);
        assert_eq!(probe.accessCalls.load(Ordering::SeqCst), 0);
        assert!(hooks.take().is_empty());
    }

    /// Proves a pending shared pull cannot occupy the registry and prevent the same executor's close call.
    #[tokio::test]
    async fn shared_pull_does_not_block_close_through_the_same_registry() {
        let mut fixture = PipelineFixture::new().await;
        fixture.handler.registerSharedTool("pipeline_probe".into(), Arc::new(SharedProbe::default()), ToolRegistrationVisibility::INTERNAL);
        let mut next = fixture.handler.execute_tool_call(probeRequest(json!({"op":"next"})));
        assert!(futures_util::poll!(&mut next).is_pending());
        let mut close = fixture.handler.execute_tool_call(probeRequest(json!({"op":"close"})));
        assert!(futures_util::poll!(&mut close).is_ready());
        assert!(futures_util::poll!(&mut next).is_ready());
    }

    /// Cancelling one direct invocation leaves other calls and the registration intact.
    #[tokio::test]
    async fn direct_cancellation_preserves_concurrent_calls_without_hooks() {
        let mut fixture = PipelineFixture::new().await;
        let hooks = Arc::new(LifecycleProbe::default());
        fixture.handler.addToolHook(hooks.clone());
        fixture.handler.registerAsyncTool("pipeline_probe".into(), Box::new(AsyncFnToolExecutor {
            validate: Arc::new(|_| ToolValidationResult { valid:true,errorMessage:String::new() }),
            invoke: Arc::new(|_, _| Box::pin(std::future::pending())), effect: ToolEffect::WRITE,
        }));
        for _ in 0..2 {
            let mut pending = fixture.handler.execute_tool_call(probeRequest(json!({})));
            assert!(futures_util::poll!(&mut pending).is_pending());
            let mut sibling = fixture.handler.execute_tool_call(probeRequest(json!({})));
            assert!(futures_util::poll!(&mut sibling).is_pending());
            drop(pending);
            assert!(fixture.handler.inner.load().toolExecutors.contains_key("pipeline_probe"));
            assert!(futures_util::poll!(&mut sibling).is_pending());
            drop(sibling);
            assert!(hooks.take().is_empty());
        }
        assert!(ToolExecutionManager::currentToolInvocationContext().is_none());
    }

    /// Proves re-registration during execution neither panics nor overwrites the replacement on release.
    #[tokio::test]
    async fn replacing_an_active_registration_preserves_each_instance() {
        let mut fixture = PipelineFixture::new().await;
        fixture.handler.registerAsyncTool("pipeline_probe".into(), Box::new(AsyncFnToolExecutor {
            validate: Arc::new(|_| ToolValidationResult { valid: true, errorMessage: String::new() }),
            invoke: Arc::new(|_, _| Box::pin(std::future::pending())), effect: ToolEffect::WRITE,
        }));
        let old = fixture.handler.inner.load().toolExecutors.get("pipeline_probe").unwrap().clone();
        let mut pending = fixture.handler.execute_tool_call(probeRequest(json!({})));
        assert!(futures_util::poll!(&mut pending).is_pending());
        fixture.handler.registerAsyncTool("pipeline_probe".into(), Box::new(AsyncFnToolExecutor {
            validate: Arc::new(|_| ToolValidationResult { valid: true, errorMessage: String::new() }),
            invoke: Arc::new(|_, _| Box::pin(async { ToolResult {
                toolName: "pipeline_probe".into(), success: true,
                result: ToolResultData::JsonResultData(operit_plugin_sdk::js_sdk::results::JsonResultData { value: json!({"generation": 2}) }),
                error: None,
            } })), effect: ToolEffect::WRITE,
        }));
        let result = fixture.handler.execute_tool_call(probeRequest(json!({"generation": 2}))).await;
        assert!(result.success, "{:?}", result.error);
        let JsToolCallResultData::Value(value) = result.data else { panic!("Expected structured JSON") };
        assert_eq!(value["generation"], 2);
        drop(pending);
        let replacement = fixture.handler.getToolExecutor("pipeline_probe").unwrap();
        assert!(!Arc::ptr_eq(&old, &replacement));
        assert!(fixture.handler.execute_tool_call(probeRequest(json!({}))).await.success);
    }

    /// Removing a registration never republishes it when retained invocations are dropped.
    #[tokio::test]
    async fn unregistering_an_active_executor_does_not_resurrect_it() {
        let mut fixture = PipelineFixture::new().await;
        fixture.handler.registerAsyncTool("pipeline_probe".into(), Box::new(AsyncFnToolExecutor {
            validate: Arc::new(|_| ToolValidationResult { valid: true, errorMessage: String::new() }),
            invoke: Arc::new(|_, _| Box::pin(std::future::pending())), effect: ToolEffect::WRITE,
        }));
        let registration = fixture.handler.getToolExecutor("pipeline_probe").unwrap();
        let mut pending = fixture.handler.execute_tool_call(probeRequest(json!({})));
        assert!(futures_util::poll!(&mut pending).is_pending());
        fixture.handler.clone().unregisterTool("pipeline_probe".into());
        assert!(!fixture.handler.hasToolExecutor("pipeline_probe"));
        drop(registration);
        assert!(!fixture.handler.hasToolExecutor("pipeline_probe"));
        drop(pending);
        assert!(fixture.handler.getToolExecutor("pipeline_probe").is_none());
    }

    /// Requires repeated and distinct tool calls to overlap while preserving every caller's context.
    #[tokio::test]
    async fn direct_tools_support_many_concurrent_same_and_different_names() {
        let mut fixture = PipelineFixture::new().await;
        let barrier = Arc::new(tokio::sync::Barrier::new(24));
        for name in ["pipeline_probe", "pipeline_other"] {
            let barrier = barrier.clone();
            fixture.handler.registerAsyncTool(name.into(), Box::new(AsyncFnToolExecutor {
                validate: Arc::new(|_| ToolValidationResult { valid: true, errorMessage: String::new() }),
                effect: ToolEffect::READ,
                invoke: Arc::new(move |tool, context| {
                    let barrier = barrier.clone();
                    Box::pin(async move {
                        barrier.wait().await;
                        ToolResult { toolName: tool.name, success: true,
                            result: ToolResultData::JsonResultData(operit_plugin_sdk::js_sdk::results::JsonResultData {
                                value: json!({"index": tool.parameters[0].value, "turn": context.turnSnapshot()}),
                            }), error: None }
                    })
                }),
            }));
        }
        let calls = (0..24).map(|index| {
            let handler = fixture.handler.clone();
            async move {
                let turn = ToolRuntimeContext { callerName: None, callerChatId: Some(format!("chat-{index}")),
                    callerParticipantId: None, workspacePath: None, workspaceFolders: Vec::new(),
                     extensionOwner: format!("owner-{index}"),
                    executionData: Default::default() };
                let mut request = probeRequest(json!({"index": index}));
                if index % 3 == 0 { request.tool_name = "pipeline_other".into(); }
                let result = ToolExecutionManager::scopeToolRuntimeContext(turn.clone(), async {
                    handler.capture_tool_invocation_host().execute_tool_call(request).await
                }).await;
                assert!(result.success, "{:?}", result.error);
                let JsToolCallResultData::Value(value) = result.data else { panic!("Expected JSON") };
                assert_eq!(value["index"], index.to_string());
                assert_eq!(value["turn"], serde_json::to_value(turn).unwrap());
            }
        });
        hostTimeout(5_000, futures_util::future::join_all(calls))
            .await.expect("all 24 requests must enter without waiting for a same-name invocation to finish");
    }

    /// Blocking Host work may overlap on independent scheduler workers without a tool-wide mutex.
    #[tokio::test]
    async fn synchronous_tools_support_repeated_concurrent_calls() {
        let mut fixture = PipelineFixture::new().await;
        let entered = Arc::new((Mutex::new(0), std::sync::Condvar::new()));
        let concurrent = entered.clone();
        fixture.handler.registerTool("pipeline_probe".into(), Box::new(FnToolExecutor {
            validate: Arc::new(|_| ToolValidationResult { valid: true, errorMessage: String::new() }),
            effect: ToolEffect::READ,
            invoke: Arc::new(move |tool| {
                let mut count = concurrent.0.lock().unwrap();
                *count += 1;
                concurrent.1.notify_all();
                let (count, _) = concurrent.1.wait_timeout_while(count,
                    std::time::Duration::from_secs(5), |count| *count < 8).unwrap();
                assert_eq!(*count, 8, "same-name blocking calls must run on different workers");
                ToolResult { toolName: tool.name.clone(), success: true,
                    result: stringResultData(tool.parameters[0].value.clone()), error: None }
            }),
        }));
        /// Runs each invocation on its own thread and current-thread runtime.
        #[tokio::main(flavor = "current_thread")]
        async fn execute(handler: AIToolHandler, index: usize) -> JsToolCallResult {
            handler.execute_tool_call(probeRequest(json!({"index": index}))).await
        }
        std::thread::scope(|scope| {
            let threads = (0..8).map(|index| {
                let handler = fixture.handler.clone();
                scope.spawn(move || {
                    let result = execute(handler, index);
                    assert!(result.success, "{:?}", result.error);
                    let JsToolCallResultData::Value(value) = result.data else { panic!("Expected value") };
                    assert_eq!(value, index.to_string());
                })
            }).collect::<Vec<_>>();
            for thread in threads { thread.join().unwrap(); }
        });
    }

    /// Concurrent first callers must observe one fully initialized catalog, including after reset.
    #[tokio::test]
    async fn concurrent_default_tool_registration_publishes_one_complete_catalog() {
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        let mut fixture = PipelineFixture::with_package_assets(Some(&[])).await;
        fixture.handler.editState(|state| state.context.httpHost = Some(Arc::new(TransferTestHttp)));
        fixture.handler.reset();
        let catalogs = std::thread::scope(|scope| {
            (0..8).map(|_| {
                let mut handler = fixture.handler.clone();
                scope.spawn(move || {
                    handler.registerDefaultTools();
                    handler.getAllToolNames()
                })
            }).collect::<Vec<_>>().into_iter().map(|thread| thread.join().unwrap()).collect::<Vec<_>>()
        });
        assert!(catalogs[0].iter().any(|name| name == "execute_cli_command"));
        for catalog in &catalogs { assert_eq!(catalog, &catalogs[0]); }
        fixture.handler.reset();
        fixture.handler.registerDefaultTools();
        assert_eq!(fixture.handler.getAllToolNames(), catalogs[0]);
    }

    /// Reproduces an editor waiting on a chat that recursively invokes the exact same tool.
    #[tokio::test]
    async fn direct_tool_can_await_nested_invocations_of_itself() {
        let mut fixture = PipelineFixture::new().await;
        fixture.handler.registerAsyncTool("pipeline_probe".into(), Box::new(AsyncFnToolExecutor {
            validate: Arc::new(|_| ToolValidationResult { valid: true, errorMessage: String::new() }),
            effect: ToolEffect::READ,
            invoke: Arc::new(|tool, context| Box::pin(async move {
                let depth = tool.parameters[0].value.parse::<usize>().unwrap();
                if depth > 0 {
                    let host = context.host().clone();
                    let result = tokio::spawn(async move {
                        host.execute_tool_call(probeRequest(json!({"depth": depth - 1}))).await
                    }).await.unwrap();
                    assert!(result.success, "{:?}", result.error);
                }
                ToolResult { toolName: tool.name, success: true,
                    result: stringResultData(depth.to_string()), error: None }
            })),
        }));
        let result = hostTimeout(5_000,
            fixture.handler.execute_tool_call(probeRequest(json!({"depth": 12}))))
            .await.expect("nested calls must not wait on the parent's executor");
        assert!(result.success, "{:?}", result.error);
    }

    /// Starts repeated calls together and returns their results in call order.
    #[tokio::test]
    async fn ai_tool_batch_runs_repeated_calls_concurrently_and_returns_ordered_results() {
        let mut fixture = PipelineFixture::new().await;
        let context = fixture.handler.getContext();
        operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(context.runtimeStorageHost.unwrap());
        operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(context.runtimeSqliteHost.unwrap());
        fixture.handler.getToolPermissionSystem().saveAiPermissionMode(AiPermissionMode::Full).await.unwrap();
        let entered = Arc::new(Mutex::new(Vec::new()));
        let release = Arc::new(tokio::sync::Notify::new());
        let calls = entered.clone();
        let permit = release.clone();
        fixture.handler.registerAsyncTool("pipeline_probe".into(), Box::new(AsyncFnToolExecutor {
            validate: Arc::new(|_| ToolValidationResult { valid: true, errorMessage: String::new() }),
            effect: ToolEffect::READ,
            invoke: Arc::new(move |tool, _| {
                let calls = calls.clone();
                let permit = permit.clone();
                Box::pin(async move {
                    let index = tool.parameters[0].value.clone();
                    calls.lock().unwrap().push(index.clone());
                    permit.notified().await;
                    ToolResult { toolName: tool.name, success: true, result: stringResultData(index), error: None }
                })
            }),
        }));
        let invocations = (0..3).map(|index| crate::ToolExecutionManager::ToolInvocation {
            tool: AITool { name: "pipeline_probe".into(), parameters: vec![ToolParameter {
                name: "index".into(), value: index.to_string(),
            }] }, callId: "test-call".into(), partId: "test-part".into(),
        }).collect::<Vec<_>>();
        let mut batch = Box::pin(ToolExecutionManager::executeInvocations(
            &invocations, &mut fixture.handler, None, Some("chat".into()), None,
            None, Vec::new(), "configuration-owner".into(), Default::default(),
        ));
        assert!(futures_util::poll!(&mut batch).is_pending());
        assert_eq!(*entered.lock().unwrap(), ["0", "1", "2"]);
        release.notify_waiters();
        let results = batch.await.unwrap().results;
        assert_eq!(results.iter().map(|result| result.result.toString()).collect::<Vec<_>>(), ["0", "1", "2"]);
    }

    /// Lets siblings complete while a same-batch package continues after foreground expiry.
    #[tokio::test]
    async fn ai_package_batch_runs_siblings_during_background_execution() {
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        let mut fixture = PipelineFixture::with_package_assets(Some(&[])).await;
        let context = fixture.handler.getContext();
        operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(context.runtimeStorageHost.unwrap());
        operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(context.runtimeSqliteHost.unwrap());
        fixture.handler.getToolPermissionSystem().saveAiPermissionMode(AiPermissionMode::Full).await.unwrap();
        let packages = fixture.handler.getOrCreatePackageManager();
        load_registry(&packages).await;
        fixture.handler.registerBuiltinTool(BuiltinToolName::PackageWait,
            RegisteredToolExecutor::Shared(Arc::new(crate::PackageExecution::PackageWaitExecutor)),
            ToolRegistrationVisibility::PUBLIC);
        let events = Arc::new(Mutex::new(Vec::new()));
        let started = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let observed = events.clone();
        let began = started.clone();
        let gate = release.clone();
        fixture.handler.registerAsyncTool("fixture:ordered".into(), Box::new(AsyncFnToolExecutor {
            effect: ToolEffect::READ,
            validate: Arc::new(|_| ToolValidationResult { valid: true, errorMessage: String::new() }),
            invoke: Arc::new(move |tool, _| {
                let events = observed.clone();
                let began = began.clone();
                let gate = gate.clone();
                Box::pin(async move {
                    let label = tool.parameters.iter().find(|parameter| parameter.name == "label").unwrap().value.clone();
                    events.lock().unwrap().push(format!("start:{label}"));
                    if label == "a0" { began.notify_one(); gate.notified().await; }
                    events.lock().unwrap().push(format!("finish:{label}"));
                    ToolResult { toolName: tool.name, success: true, result: stringResultData(label), error: None }
                })
            }),
        }));
        let invocation = |label: &str, timeout: &str| crate::ToolExecutionManager::ToolInvocation {
            tool: AITool { name: "package_proxy".into(), parameters: vec![
                ToolParameter { name: "tool_name".into(), value: "fixture:ordered".into() },
                ToolParameter { name: "params".into(), value: json!({"label": label}).to_string() },
                ToolParameter { name: "timeout_ms".into(), value: timeout.into() },
            ] }, callId: "test-call".into(), partId: "test-part".into(),
        };
        let first = hostTimeout(5_000, ToolExecutionManager::executeInvocations(
            &[invocation("a0", "0"), invocation("a1", "20000")], &fixture.handler,
            None, Some("shared-chat".into()), None, None, Vec::new(), "configuration-owner".into(), Default::default(),
        )).await.expect("The second package must finish while the first is blocked").unwrap();
        let running: Value = serde_json::from_str(&first.results[0].result.toString()).unwrap();
        assert_eq!(running["status"], "running");
        assert_eq!(first.results[1].result.toString(), "a1");
        hostTimeout(5_000, started.notified()).await.unwrap();
        let second = hostTimeout(5_000, ToolExecutionManager::executeInvocations(
            &[invocation("b0", "20000")], &fixture.handler,
            None, Some("shared-chat".into()), None, None, Vec::new(), "configuration-owner".into(), Default::default(),
        )).await.unwrap().unwrap();
        assert_eq!(second.results[0].result.toString(), "b0");
        assert!(!events.lock().unwrap().iter().any(|event| event == "finish:a0"));
        release.notify_one();
        let wait = crate::ToolExecutionManager::ToolInvocation {
            tool: AITool { name: "package_wait".into(), parameters: vec![ToolParameter {
                name: "execution_id".into(), value: running["execution_id"].as_str().unwrap().into(),
            }] }, callId: "test-call".into(), partId: "test-part".into(),
        };
        let finalBatch = hostTimeout(5_000, ToolExecutionManager::executeInvocations(
            &[wait], &fixture.handler,
            None, Some("shared-chat".into()), None, None, Vec::new(), "configuration-owner".into(), Default::default(),
        )).await.unwrap().unwrap();
        let finalReceipt: Value = serde_json::from_str(&finalBatch.results[0].result.toString()).unwrap();
        assert_eq!(finalReceipt["status"], "completed");
        assert_eq!(finalReceipt["result"], "a0");
    }

    /// Runs Promise.all through the real native JS bridge and repeated ordinary tool dispatch.
    #[tokio::test]
    async fn javascript_promise_all_executes_repeated_tools_concurrently() {
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        let mut fixture = PipelineFixture::new().await;
        fixture.handler.editState(|state| state.context.systemOperationHost = Some(Arc::new(LanguageHost)));
        let barrier = Arc::new(tokio::sync::Barrier::new(40));
        fixture.handler.registerAsyncTool("pipeline_probe".into(), Box::new(AsyncFnToolExecutor {
            validate: Arc::new(|_| ToolValidationResult { valid: true, errorMessage: String::new() }),
            effect: ToolEffect::READ,
            invoke: Arc::new(move |tool, _| {
                let barrier = barrier.clone();
                Box::pin(async move {
                    barrier.wait().await;
                    ToolResult { toolName: tool.name, success: true,
                        result: stringResultData(tool.parameters[0].value.clone()), error: None }
                })
            }),
        }));
        let engine = fixture.handler.runtimeDependencies().js_execution_provider()
            .create_execution_engine(fixture.handler.capture_tool_invocation_host()).await.unwrap();
        let params = BTreeMap::from([("__operit_toolpkg_api_version".into(), json!("2.0.0"))]);
        let result = hostTimeout(10_000,
            engine.execute_script_function_owned(r#"
                exports.run = async function () {
                    return await Promise.all(Array.from({length: 40}, (_, index) =>
                        toolCall('pipeline_probe', {index})));
                };
            "#.into(), "run".into(), params, BTreeMap::new()))
            .await.expect("all native JS tool promises must enter execution concurrently")
            .unwrap().unwrap();
        let values: Value = serde_json::from_str(&result).unwrap();
        assert_eq!(values, json!((0..40).map(|index| index.to_string()).collect::<Vec<_>>()));
        engine.destroy();
    }

    /// Runs two serial AI batches concurrently through the same persistent ToolPkg JavaScript realm.
    #[tokio::test]
    async fn ai_tool_batches_overlap_in_one_toolpkg_javascript_runtime() {
        use std::io::{Cursor, Write};
        let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, source) in [
            ("manifest.json", r#"{"toolpkg_id":"parallel_probe_container","api_version":"2.0.0","main":"main.js","enabled_by_default":true,
                "subpackages":[{"id":"parallel_probe","entry":"tool.js","display_name":"Parallel probe"}]}"#),
            ("main.js", "exports.registerToolPkg = function() {};"),
            ("tool.js", r#"/* METADATA
                {"name":"parallel_probe","description":"Concurrent execution probe","enabledByDefault":true,
                 "tools":[{"name":"run","description":"Wait for a concurrent invocation","parameters":[{"name":"label","type":"string","required":true}]}]}
                */
                exports.run = async function (params) {
                    if (globalThis.parallelProbeCount === undefined) globalThis.parallelProbeCount = 0;
                    const order = ++globalThis.parallelProbeCount;
                    await toolCall('pipeline_probe', {label: params.label});
                    return {label: params.label, order};
                };
            "#),
        ] {
            archive.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            archive.write_all(source.as_bytes()).unwrap();
        }
        let assets = Box::leak(vec![RuntimePluginAsset {
            name: "parallel_probe.toolpkg", sha256: "",
            source: BundledAssetSource::Embedded(Box::leak(archive.finish().unwrap().into_inner().into_boxed_slice())),
        }].into_boxed_slice());
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        let mut fixture = PipelineFixture::with_package_assets(Some(assets)).await;
        fixture.handler.authenticatedExtensionOwner = None;
        fixture.handler.editState(|state| state.context.systemOperationHost = Some(Arc::new(LanguageHost)));
        let context = fixture.handler.getContext();
        operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(context.runtimeStorageHost.unwrap());
        operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(context.runtimeSqliteHost.unwrap());
        fixture.handler.getToolPermissionSystem().saveAiPermissionMode(AiPermissionMode::Full).await.unwrap();
        let packages = fixture.handler.getOrCreatePackageManager();
        load_registry(&packages).await;
        {
            let registry = packages.load_full();
            assert!(registry.isPackageEnabled("parallel_probe").await, "{:?}", registry.getToolPkgLoadIssues());
        }
        fixture.handler.registerAsyncTool("parallel_probe:run".into(), Box::new(
            crate::tools::PackageToolExecutor::PackageToolExecutor::new("parallel_probe".into(), packages)));
        let barrier = Arc::new(tokio::sync::Barrier::new(4));
        let events = Arc::new(Mutex::new(Vec::new()));
        let observed = events.clone();
        fixture.handler.registerAsyncTool("pipeline_probe".into(), Box::new(AsyncFnToolExecutor {
            effect: ToolEffect::READ,
            validate: Arc::new(|_| ToolValidationResult { valid: true, errorMessage: String::new() }),
            invoke: Arc::new(move |tool, _| {
                let barrier = barrier.clone();
                let events = observed.clone();
                Box::pin(async move {
                    let label = tool.parameters.iter().find(|parameter| parameter.name == "label").unwrap().value.clone();
                    events.lock().unwrap().push(format!("start:{label}"));
                    barrier.wait().await;
                    events.lock().unwrap().push(format!("finish:{label}"));
                    ToolResult { toolName: tool.name, success: true, result: stringResultData(label), error: None }
                })
            }),
        }));
        let invocations = |group: &str| (0..2).map(|index| crate::ToolExecutionManager::ToolInvocation {
            tool: AITool { name: "parallel_probe:run".into(), parameters: vec![ToolParameter {
                name: "label".into(), value: format!("{group}{index}"),
            }] }, callId: "test-call".into(), partId: "test-part".into(),
        }).collect::<Vec<_>>();
        let first = invocations("a");
        let second = invocations("b");
        let batches = hostTimeout(10_000, futures_util::future::try_join(
            ToolExecutionManager::executeInvocations(&first, &fixture.handler,
                None, Some("shared-chat".into()), None, None, Vec::new(), "configuration-owner".into(), Default::default()),
            ToolExecutionManager::executeInvocations(&second, &fixture.handler,
                None, Some("shared-chat".into()), None, None, Vec::new(), "configuration-owner".into(), Default::default()),
        )).await.expect("All calls must enter the same JS realm concurrently").unwrap();
        let mut orders = Vec::new();
        for (batch, labels) in [(batches.0, ["a0", "a1"]), (batches.1, ["b0", "b1"])] {
            for (result, label) in batch.results.iter().zip(labels) {
                assert!(result.success);
                let value: Value = serde_json::from_str(&result.result.toString()).unwrap();
                assert_eq!(value["label"], label);
                orders.push(value["order"].as_u64().unwrap());
            }
        }
        orders.sort();
        assert_eq!(orders, [1, 2, 3, 4], "Every invocation must share the original package realm");
        let events = events.lock().unwrap();
        assert!(events[..4].iter().all(|event| event.starts_with("start:")), "{events:?}");
        assert!(events[4..].iter().all(|event| event.starts_with("finish:")), "{events:?}");
    }

    /// Proves captured hosts retain turn and hook state independently across a scheduler boundary.
    #[tokio::test]
    async fn captured_callers_share_executors_without_sharing_identity_or_snapshot() {
        let mut fixture = PipelineFixture::new().await;
        let hooks = Arc::new(LifecycleProbe::default());
        fixture.handler.addToolHook(hooks.clone());
        fixture.handler.registerSharedTool("pipeline_probe".into(), Arc::new(SharedProbe::default()), ToolRegistrationVisibility::INTERNAL);
        let turn = ToolRuntimeContext { callerName: None, callerChatId: Some("chat-A".into()), callerParticipantId:None,
            workspacePath:None,workspaceFolders:Vec::new(),
            extensionOwner:"configuration-owner".into(), executionData: Default::default() };
        let a = ToolExecutionManager::scopeToolRuntimeContext(turn.clone(), async {
            ToolInvocationContext::capture(fixture.handler.clone()).withHook("outer-hook")
                .scope(async { fixture.handler.capture_tool_invocation_host() }).await
        }).await;
        let mut b = fixture.handler.clone();
        b.authenticatedExtensionOwner = Some("engine-B".into());
        b.storageSession = Default::default();
        b.chatObservations = Default::default();
        assert!(Arc::ptr_eq(&fixture.handler.inner, &b.inner));
        assert!(!Arc::ptr_eq(&fixture.handler.chatObservations, &b.chatObservations));
        let b = b.capture_tool_invocation_host();
        assert!(ToolExecutionManager::currentToolInvocationContext().is_none());
        for (host, owner, expectedTurn, activeHook) in [
            (a,"engine-owner",serde_json::to_value(&turn).unwrap(),true),
            (b,"engine-B",Value::Null,false),
        ] {
            let result = host.execute_tool_call(probeRequest(json!({"owner":"forged"}))).await;
            assert!(result.success);
            let JsToolCallResultData::Value(value) = result.data else { panic!("Expected structured JSON") };
            assert_eq!(value["owner"],owner);
            assert_eq!(value["turn"],expectedTurn);
            assert_eq!(value["hookActive"],activeHook);
            assert!(hooks.take().is_empty());
        }
    }


    /// Proves registered typed execution decodes once, defers business work until admission, and preserves null.
    #[tokio::test]
    async fn typed_registration_prepares_once_and_never_executes_before_permission() {
        static DECODED: AtomicUsize = AtomicUsize::new(0);
        static EXECUTED: AtomicUsize = AtomicUsize::new(0);
        let mut fixture = PipelineFixture::new().await;
        let hooks = Arc::new(LifecycleProbe::default());
        fixture.handler.addToolHook(hooks.clone());
        fixture.handler.getToolPermissionSystem().setAsyncPermissionRequester(|_, _, _| async {
            crate::tools::ToolPermissionSystem::PermissionRequestResult::DENY
        });
        struct TypedProbe;
        impl SharedToolExecutor for TypedProbe {
            fn prepare<'a>(&'a self, request: &'a ToolCall, _: &'a ToolInvocationContext, checkAccess: bool)
                -> Result<PreparedToolInvocation<'a>, String> {
                DECODED.fetch_add(1, Ordering::SeqCst);
                let args = request.parameters.clone();
                Ok(crate::tools::ToolInvocation::prepareInvocation(request, checkAccess, ToolEffect::WRITE, async move {
                    EXECUTED.fetch_add(1, Ordering::SeqCst);
                    Ok(ToolResultData::JsonResultData(operit_plugin_sdk::js_sdk::results::JsonResultData { value: serde_json::to_value(args).unwrap() }))
                }))
            }
        }
        fixture.handler.registerSharedTool("typed_probe".into(), Arc::new(TypedProbe), ToolRegistrationVisibility::INTERNAL);
        let request = ToolCall { name:"typed_probe".into(),parameters:BTreeMap::from([("value".into(),Value::Null)]) };
        let denied = fixture.handler.executeToolInvocation(&request, ToolExecutionPolicy::Ai).await.unwrap();
        assert!(!denied[0].success);
        assert_eq!(DECODED.load(Ordering::SeqCst),1);
        assert_eq!(EXECUTED.load(Ordering::SeqCst),0);
        assert_eq!(hooks.take(),["requested","intercept","permission","result","finished"]);
        let permissions = fixture.handler.getToolPermissionSystem();
        let mut decoded = 1;
        for mode in [AiPermissionMode::ReadOnly, AiPermissionMode::WorkspaceWrite] {
            permissions.saveAiPermissionMode(mode).await.unwrap();
            permissions.clearAsyncPermissionRequester();
            let unavailable = fixture.handler.executeToolInvocation(&request,
                ToolExecutionPolicy::Ai).await.unwrap();
            decoded += 1;
            assert!(!unavailable[0].success);
            assert_eq!(unavailable[0].error.as_deref(), Some(
                "Tool approval failed: Tool approval requester is not installed."));
            assert_eq!(EXECUTED.load(Ordering::SeqCst),0);
            for reason in [
                "chat tool permission timed out: request-1",
                "Tool approval requires a chat context.",
                "Unknown tool permission response result: invalid",
            ] {
                permissions.setAsyncPermissionRequester(move |_, _, _| async move {
                    crate::tools::ToolPermissionSystem::PermissionRequestResult::ERROR(reason.into())
                });
                let failed = fixture.handler.executeToolInvocation(&request,
                    ToolExecutionPolicy::Ai).await.unwrap();
                decoded += 1;
                assert!(!failed[0].success);
                assert_eq!(failed[0].error, Some(format!("Tool approval failed: {reason}")));
                assert_eq!(DECODED.load(Ordering::SeqCst),decoded);
                assert_eq!(EXECUTED.load(Ordering::SeqCst),0);
            }
        }
        hooks.take();
        let allowed = fixture.handler.executeToolInvocation(&request,ToolExecutionPolicy::Direct).await.unwrap();
        assert!(allowed[0].success);
        assert_eq!(DECODED.load(Ordering::SeqCst),decoded + 1);
        assert_eq!(EXECUTED.load(Ordering::SeqCst),1);
        assert!(hooks.take().is_empty());
    }

    /// Ensures every Tools method selects a built-in checked by the registration build contract.
    #[test]
    fn sdk_bindings_use_the_canonical_builtin_catalog() {
        use operit_plugin_sdk::js_sdk::runtime_bindings::JS_TOOL_BINDINGS;
        for binding in JS_TOOL_BINDINGS {
            assert_eq!(BuiltinToolName::from_name(binding.target.as_str()), Some(binding.target));
        }
    }

    /// A Direct SDK call reaches the common executor validation without dispatching AI hooks.
    #[tokio::test]
    async fn sdk_builtin_tools_use_common_validation_without_ai_hooks() {
        let mut fixture = PipelineFixture::new().await;
        let hooks = Arc::new(LifecycleProbe::default());
        fixture.handler.addToolHook(hooks.clone());
        fixture.handler.registerBuiltinTool(BuiltinToolName::TtsSetCurrentConfigId,
            RegisteredToolExecutor::Shared(Arc::new(crate::tools::defaultTool::standard::StandardTtsTools::TtsToolExecutor { operation: crate::tools::defaultTool::standard::StandardTtsTools::TtsToolOperation::SetCurrentConfigId })),
            ToolRegistrationVisibility::INTERNAL);
        let result = fixture.handler.execute_tool_call(JsToolCallRequest {
            tool_type: "default".into(), tool_name: "tts_set_current_config_id".into(),
            parameters: BTreeMap::from([("id".into(), json!({"nested":[null,true]}))]),
            device: None,
        }).await;
        assert!(!result.success);
        assert!(result.error.unwrap().contains("Invalid tool invocation"));
        assert!(hooks.take().is_empty());
        assert!(fixture.handler.hasToolExecutor("tts_set_current_config_id"));
    }

    /// Keeps accepted package work alive after foreground expiry while SDK dependencies still await completion.
    #[tokio::test]
    async fn package_proxy_retains_background_work_and_wait_reads_output_without_reexecution() {
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        let mut fixture = PipelineFixture::with_package_assets(Some(&[])).await;
        let context = fixture.handler.getContext();
        operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(context.runtimeStorageHost.unwrap());
        operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(context.runtimeSqliteHost.unwrap());
        let packages = fixture.handler.getOrCreatePackageManager();
        load_registry(&packages).await;
        fixture.handler.getToolPermissionSystem().saveAiPermissionMode(AiPermissionMode::Full).await.unwrap();
        fixture.handler.registerBuiltinTool(BuiltinToolName::PackageWait,
            RegisteredToolExecutor::Shared(Arc::new(crate::PackageExecution::PackageWaitExecutor)),
            ToolRegistrationVisibility::PUBLIC);
        struct WaitInterceptionProbe;
        impl AIToolHook for WaitInterceptionProbe {
            /// Names the policy that must never own execution-record observations.
            fn id(&self) -> &str { "wait-interception-probe" }
            /// Fails observations if they incorrectly re-enter package policy hooks.
            fn onToolCallIntercept(&self, tool: &AITool) -> AIToolHookDecision {
                if tool.name == "package_wait" { AIToolHookDecision::Block("Wait entered a package hook".into()) }
                else { AIToolHookDecision::Allow }
            }
        }
        fixture.handler.addToolHook(Arc::new(WaitInterceptionProbe));
        let started = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let began = started.clone();
        let gate = release.clone();
        let invoked = calls.clone();
        fixture.handler.registerAsyncTool("fixture:slow".into(), Box::new(AsyncFnToolExecutor {
            effect: ToolEffect::READ,
            validate: Arc::new(|_| ToolValidationResult { valid: true, errorMessage: String::new() }),
            invoke: Arc::new(move |tool, context| {
                let began = began.clone();
                let gate = gate.clone();
                let invoked = invoked.clone();
                Box::pin(async move {
                    invoked.fetch_add(1, Ordering::SeqCst);
                    assert_eq!(context.turnSnapshot().unwrap().workspacePath.as_deref(), Some("/operitapp/workspaces/example"));
                    let output = crate::PackageExecution::PackageExecution::outputCallback();
                    if let Some(output) = &output { output("first".into()); }
                    began.notify_one();
                    gate.notified().await;
                    if let Some(output) = &output { output("last".into()); }
                    ToolResult { toolName: tool.name, success: true, result: stringResultData("finished"), error: None }
                })
            }),
        }));
        let turn = ToolRuntimeContext {
            callerName: None, callerChatId: Some("background-chat".into()), callerParticipantId: None,
            workspacePath: Some("/operitapp/workspaces/example".into()), workspaceFolders: Vec::new(),
             extensionOwner: "config-owner".into(), executionData: Default::default(),
        };
        let request = ToolCall { name: "package_proxy".into(), parameters: BTreeMap::from([
            ("tool_name".into(), json!("fixture:slow")), ("params".into(), json!({})), ("timeout_ms".into(), json!(0)),
        ]) };
        let results = ToolExecutionManager::scopeToolRuntimeContext(turn.clone(), fixture.handler.executeToolInvocation(
            &request, ToolExecutionPolicy::Ai)).await.unwrap();
        let first: Value = serde_json::from_str(&results[0].result.toString()).unwrap();
        assert_eq!(first["status"], "running");
        let id = first["execution_id"].as_str().unwrap().to_string();
        hostTimeout(2_000, started.notified()).await.unwrap();
        let wait = ToolCall { name: "package_wait".into(), parameters: BTreeMap::from([
            ("execution_id".into(), json!(id)), ("timeout_ms".into(), json!(0)),
        ]) };
        let results = ToolExecutionManager::scopeToolRuntimeContext(turn.clone(), fixture.handler.executeToolInvocation(
            &wait, ToolExecutionPolicy::Ai)).await.unwrap();
        let progress: Value = serde_json::from_str(&results[0].result.toString()).unwrap();
        let output = first["output"].as_array().into_iter().flatten()
            .chain(progress["output"].as_array().into_iter().flatten()).collect::<Vec<_>>();
        assert_eq!(output.len(), 1);
        assert_eq!(output[0]["value"], "first");
        release.notify_one();
        let wait = ToolCall { name: "package_wait".into(), parameters: BTreeMap::from([("execution_id".into(), json!(id))]) };
        let completed = hostTimeout(2_000, async {
            loop {
                let results = ToolExecutionManager::scopeToolRuntimeContext(turn.clone(), fixture.handler.executeToolInvocation(
                    &wait, ToolExecutionPolicy::Ai)).await.unwrap();
                let value: Value = serde_json::from_str(&results[0].result.toString()).unwrap();
                if value["status"] == "completed" { break value; }
            }
        }).await.unwrap();
        assert_eq!(completed["result"], "finished");
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        // A direct SDK dependency still waits for the real result and never receives a receipt.
        let direct = ToolCall { name: "fixture:slow".into(), parameters: BTreeMap::new() };
        let mut future = Box::pin(ToolExecutionManager::scopeToolRuntimeContext(turn.clone(),
            fixture.handler.executeToolInvocation(&direct, ToolExecutionPolicy::Direct)));
        tokio::select! {
            result = &mut future => panic!("Direct dependency returned before completion: {}", result.is_ok()),
            _ = started.notified() => {},
        }
        release.notify_one();
        let results = future.await.unwrap();
        assert_eq!(results[0].result.toString(), "finished");
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        // Dropping the waiting model future cannot drop the separately owned package execution.
        let request = ToolCall { parameters: BTreeMap::from([
            ("tool_name".into(), json!("fixture:slow")), ("params".into(), json!({})),
        ]), ..request };
        let mut foreground = Box::pin(ToolExecutionManager::scopeToolRuntimeContext(turn.clone(),
            fixture.handler.executeToolInvocation(&request, ToolExecutionPolicy::Ai)));
        tokio::select! {
            result = &mut foreground => panic!("Foreground completed before its gated task: {}", result.is_ok()),
            _ = started.notified() => {},
        }
        drop(foreground);
        release.notify_one();
        let implicit = ToolCall { name: "package_wait".into(), parameters: BTreeMap::new() };
        let completed = hostTimeout(2_000, async {
            loop {
                let results = ToolExecutionManager::scopeToolRuntimeContext(turn.clone(), fixture.handler.executeToolInvocation(
                    &implicit, ToolExecutionPolicy::Ai)).await.unwrap();
                let value: Value = serde_json::from_str(&results[0].result.toString()).unwrap();
                if value["status"] == "completed" { break value; }
            }
        }).await.unwrap();
        assert_eq!(completed["result"], "finished");
        assert_eq!(calls.load(Ordering::SeqCst), 3);
    }

    /// Carries real JavaScript intermediate callbacks across a timed-out package proxy and native dependency.
    #[tokio::test]
    async fn package_wait_receives_real_javascript_intermediate_output_and_final_result() {
        static ASSETS: &[RuntimePluginAsset] = &[RuntimePluginAsset {
            name: "execution_probe.js", sha256: "", source: BundledAssetSource::Embedded(br#"/* METADATA
            {"name":"execution_probe","description":"Execution output probe","enabledByDefault":true,
             "tools":[{"name":"run","description":"Emit output around a native dependency","parameters":[]}]}
            */
            exports.run = async function () {
                sendIntermediateResult({phase: 'first'});
                await toolCall('pipeline_probe', {});
                sendIntermediateResult({phase: 'last'});
                return 'finished';
            };
            "#),
        }];
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        let mut fixture = PipelineFixture::with_package_assets(Some(ASSETS)).await;
        fixture.handler.editState(|state| state.context.systemOperationHost = Some(Arc::new(LanguageHost)));
        let context = fixture.handler.getContext();
        operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(context.runtimeStorageHost.unwrap());
        operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(context.runtimeSqliteHost.unwrap());
        fixture.handler.getToolPermissionSystem().saveAiPermissionMode(AiPermissionMode::Full).await.unwrap();
        let packages = fixture.handler.getOrCreatePackageManager();
        load_registry(&packages).await;
        {
            let registry = packages.load_full();
            assert!(registry.isPackageEnabled("execution_probe").await);
        }
        fixture.handler.registerAsyncTool("execution_probe:run".into(), Box::new(
            crate::tools::PackageToolExecutor::PackageToolExecutor::new("execution_probe".into(), packages)));
        fixture.handler.registerBuiltinTool(BuiltinToolName::PackageWait,
            RegisteredToolExecutor::Shared(Arc::new(crate::PackageExecution::PackageWaitExecutor)),
            ToolRegistrationVisibility::PUBLIC);
        let started = Arc::new(tokio::sync::Notify::new());
        let release = Arc::new(tokio::sync::Notify::new());
        let began = started.clone();
        let gate = release.clone();
        fixture.handler.registerAsyncTool("pipeline_probe".into(), Box::new(AsyncFnToolExecutor {
            effect: ToolEffect::READ,
            validate: Arc::new(|_| ToolValidationResult { valid: true, errorMessage: String::new() }),
            invoke: Arc::new(move |tool, _| {
                let began = began.clone();
                let gate = gate.clone();
                Box::pin(async move {
                    began.notify_one();
                    gate.notified().await;
                    ToolResult { toolName: tool.name, success: true, result: stringResultData("dependency"), error: None }
                })
            }),
        }));
        let turn = ToolRuntimeContext {
            callerName: None, callerChatId: Some("javascript-output-chat".into()), callerParticipantId: None,
            workspacePath: None, workspaceFolders: Vec::new(),
            extensionOwner: "config-owner".into(), executionData: Default::default(),
        };
        let proxy = ToolCall { name: "package_proxy".into(), parameters: BTreeMap::from([
            ("tool_name".into(), json!("execution_probe:run")), ("params".into(), json!({})), ("timeout_ms".into(), json!(0)),
        ]) };
        let result = ToolExecutionManager::scopeToolRuntimeContext(turn.clone(), fixture.handler.executeToolInvocation(
            &proxy, ToolExecutionPolicy::Ai)).await.unwrap();
        let first: Value = serde_json::from_str(&result[0].result.toString()).unwrap();
        assert_eq!(first["status"], "running");
        let id = first["execution_id"].clone();
        hostTimeout(5_000, started.notified()).await.unwrap();
        let wait = ToolCall { name: "package_wait".into(), parameters: BTreeMap::from([
            ("execution_id".into(), id), ("timeout_ms".into(), json!(0)),
        ]) };
        let result = ToolExecutionManager::scopeToolRuntimeContext(turn.clone(), fixture.handler.executeToolInvocation(
            &wait, ToolExecutionPolicy::Ai)).await.unwrap();
        let progress: Value = serde_json::from_str(&result[0].result.toString()).unwrap();
        let output = first["output"].as_array().into_iter().flatten()
            .chain(progress["output"].as_array().into_iter().flatten()).collect::<Vec<_>>();
        assert_eq!(output.len(), 1);
        assert_eq!(serde_json::from_str::<Value>(output[0].as_str().unwrap()).unwrap(), json!({"phase":"first"}));
        let wait = ToolCall { parameters: BTreeMap::from([
            ("execution_id".into(), first["execution_id"].clone()),
        ]), ..wait };
        release.notify_one();
        let mut later = Vec::new();
        let completed = hostTimeout(5_000, async {
            loop {
                let result = ToolExecutionManager::scopeToolRuntimeContext(turn.clone(), fixture.handler.executeToolInvocation(
                    &wait, ToolExecutionPolicy::Ai)).await.unwrap();
                let value: Value = serde_json::from_str(&result[0].result.toString()).unwrap();
                later.extend(value["output"].as_array().into_iter().flatten().cloned());
                if value["status"] != "running" { break value; }
            }
        }).await.unwrap();
        assert_eq!(completed["status"], "completed", "{completed}");
        assert_eq!(completed["result"], "finished");
        assert_eq!(later.len(), 1);
        assert_eq!(serde_json::from_str::<Value>(later[0].as_str().unwrap()).unwrap(), json!({"phase":"last"}));
    }

    /// Package proxy calls preserve typed JSON objects and legacy JSON text.
    #[tokio::test]
    async fn proxy_json_objects_and_legacy_text_resolve_to_identical_parameters() {
        let fixture = PipelineFixture::new().await;
        let expected = json!({"content": "print(\"\\d+\")\n\n", "enabled": true, "nested": {"items": [1, null]}});
        for name in ["package_proxy"] {
            let turn = ToolRuntimeContext {
                callerName: None,
                callerChatId: Some("chat".into()), callerParticipantId: None,
                workspacePath: None, workspaceFolders: Vec::new(),

                extensionOwner: "config-owner".into(), executionData: Default::default(),
            };
            for payload in [expected.clone(), Value::String(expected.to_string())] {
                let request = ToolCall { name: name.into(), parameters: BTreeMap::from([
                    ("tool_name".into(), json!("files:write")), ("params".into(), payload),
                ]) };
                let resolved = ToolExecutionManager::scopeToolRuntimeContext(turn.clone(), async {
                    request.resolveTarget()
                }).await.unwrap();
                assert_eq!(resolved.name, "files:write");
                assert_eq!(serde_json::to_value(resolved.parameters).unwrap(), expected);
            }
        }
    }

    /// Returns invalid proxy envelopes as tool results and accepts a corrected JSON call afterward.
    #[tokio::test]
    async fn proxy_validation_errors_are_results_and_allow_corrected_json_calls() {
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        let mut fixture = PipelineFixture::with_package_assets(Some(&[])).await;
        let context = fixture.handler.getContext();
        operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(context.runtimeStorageHost.unwrap());
        operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(context.runtimeSqliteHost.unwrap());

        load_registry(&fixture.handler.getOrCreatePackageManager()).await;
        let hooks = Arc::new(LifecycleProbe::default());
        let probe = Arc::new(SharedProbe::default());
        fixture.handler.addToolHook(hooks.clone());
        fixture.handler.registerSharedTool("fixture:probe".into(), probe.clone(), ToolRegistrationVisibility::PUBLIC);
        fixture.handler.getToolPermissionSystem().saveAiPermissionMode(AiPermissionMode::Full).await.unwrap();
        let invalid = [
            (json!({"tool_name": "fixture:probe", "params": "command: git status", "timeoutMs": "120000"}), "Unexpected proxy parameter: timeoutMs"),
            (json!({"params": "{}"}), "Proxy tool_name must be text"),
            (json!({"tool_name": " fixture:probe", "params": "{}"}), "Proxy tool_name must be exact nonblank text"),
            (json!({"tool_name": "fixture:probe"}), "Proxy params is required"),
            (json!({"tool_name": "fixture:probe", "params": "command: [unfinished"}), "expected value"),
            (json!({"tool_name": "fixture:probe", "params": "[]"}), "invalid type: sequence"),
            (json!({"tool_name": "fixture:probe", "params": null}), "Proxy params must be a JSON object or its legacy text encoding"),
            (json!({"tool_name": "package_proxy", "params": "{}"}), "Proxy cannot target another proxy"),
        ];
        for name in ["package_proxy"] {
            let turn = ToolRuntimeContext {
                callerName: None,
                callerChatId: Some("chat".into()), callerParticipantId: None,
                workspacePath: None, workspaceFolders: Vec::new(),
                extensionOwner: "config-owner".into(),
                executionData: Default::default(),
            };
            for policy in [ToolExecutionPolicy::Ai, ToolExecutionPolicy::Direct] {
                for (parameters, expectedError) in &invalid {
                    let request = ToolCall {
                        name: name.into(),
                        parameters: parameters.as_object().unwrap().clone().into_iter().collect(),
                    };
                    let calls = probe.calls.load(Ordering::SeqCst);
                    let accessCalls = probe.accessCalls.load(Ordering::SeqCst);
                    let results = ToolExecutionManager::scopeToolRuntimeContext(turn.clone(),
                        fixture.handler.executeToolInvocation(&request, policy.clone())).await.unwrap();
                    assert_eq!(results.len(), 1);
                    assert_eq!(results[0].toolName, name);
                    assert!(!results[0].success);
                    let error = results[0].error.as_deref().unwrap();
                    assert!(error.starts_with("Invalid tool invocation: "), "{error}");
                    assert!(error.contains(expectedError), "{error}");
                    assert_eq!(probe.calls.load(Ordering::SeqCst), calls);
                    assert_eq!(probe.accessCalls.load(Ordering::SeqCst), accessCalls);
                    if matches!(policy, ToolExecutionPolicy::Ai) {
                        assert_eq!(hooks.take(), ["requested", "result", "finished"]);
                    } else {
                        assert!(hooks.take().is_empty());
                    }

                    let corrected = ToolCall { name: name.into(), parameters: BTreeMap::from([
                        ("tool_name".into(), json!("fixture:probe")),
                        ("params".into(), json!({"command": "git status", "timeoutMs": "120000"})),
                    ]) };
                    let results = ToolExecutionManager::scopeToolRuntimeContext(turn.clone(),
                        fixture.handler.executeToolInvocation(&corrected, policy.clone())).await.unwrap();
                    assert_eq!(results.len(), 1);
                    assert!(results[0].success);
                    assert_eq!(results[0].toolName, "fixture:probe");
                    let ToolResultData::JsonResultData(data) = &results[0].result else { panic!("Expected probe result") };
                    assert_eq!(data.value["parameters"], json!({"command": "git status", "timeoutMs": "120000"}));
                    assert_eq!(probe.calls.load(Ordering::SeqCst), calls + 1);
                    if matches!(policy, ToolExecutionPolicy::Ai) {
                        assert_eq!(hooks.take(), ["requested", "intercept", "started", "result", "finished"]);
                    } else {
                        assert!(hooks.take().is_empty());
                    }
                }
            }
        }
    }

    /// Invalid proxy parameters reach the model as a tool result and do not abort the batch.
    #[tokio::test]
    async fn malformed_proxy_parameters_return_tool_error_and_continue_batch() {
        use crate::ToolExecutionManager::ToolInvocation;
        use operit_store::RuntimeStorageHost::{setDefaultRuntimeStorageHost, setDefaultRuntimeSqliteHost};

        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        let command = "python3 - <<'PY'\nimport json\nprint(json.dumps({}))\nPY";
        let malformed = format!("command: |-\n  {}", command);
        let corrected = json!({"command": command}).to_string();
        for name in ["package_proxy"] {
            let mut fixture = PipelineFixture::new().await;
            let probe = Arc::new(SharedProbe::default());
            fixture.handler.registerSharedTool(
                "pipeline:probe".into(), probe.clone(), ToolRegistrationVisibility::PUBLIC,
            );
            fixture.handler.getToolPermissionSystem().setAsyncPermissionRequester(|_, _, _| async {
                crate::tools::ToolPermissionSystem::PermissionRequestResult::ALLOW
            });

            let context = fixture.handler.getContext();
            setDefaultRuntimeStorageHost(context.runtimeStorageHost.clone().unwrap());
            setDefaultRuntimeSqliteHost(context.runtimeSqliteHost.clone().unwrap());
            let invocations = [malformed.clone(), "{\"command\":".into(), corrected.clone()].into_iter().map(|params| {
                ToolInvocation {
                    tool: AITool {
                        name: name.into(),
                        parameters: vec![
                            ToolParameter { name: "tool_name".into(), value: "pipeline:probe".into() },
                            ToolParameter { name: "params".into(), value: params },
                        ],
                    },
                    callId: "test-call".into(),
                    partId: "test-part".into(),
                }
            }).collect::<Vec<_>>();
            let batch = ToolExecutionManager::executeInvocations(
                &invocations, &mut fixture.handler,
                None, Some("chat".into()), None, None, Vec::new(),
                "config-owner".into(), Default::default(),
            ).await.expect("Malformed model parameters must not terminate the chat round");

            assert_eq!(batch.results.len(), 3);
            for result in &batch.results[..2] {
                assert!(!result.success);
                let error = result.error.as_deref().unwrap();
                assert!(error.starts_with("Invalid tool invocation:"), "{error}");
            }
            assert_eq!(batch.parts[0].attributes["status"], "error");
            assert!(batch.parts[0].content.contains("Invalid tool invocation:"));
            assert!(batch.results[2].success);
            let result: Value = serde_json::from_str(&batch.results[2].result.toString()).unwrap();
            assert_eq!(result["parameters"]["command"], command);
            assert_eq!(probe.calls.load(Ordering::SeqCst), 1);
            assert_eq!(probe.accessCalls.load(Ordering::SeqCst), 1);
        }
    }

    /// Builds a file-path access declaration for workspace boundary tests.
    fn filePathAccessSpec(effect: ToolEffect) -> ToolAccessSpec {
        ToolAccessSpec {
            effect,
            boundary: ToolBoundary::FilePath { effect },
        }
    }

    /// Builds a file tool invocation with one VFS path parameter.
    fn pathTool(path: &str) -> AITool {
        AITool {
            name: "list_files".to_string(),
            parameters: vec![ToolParameter {
                name: "path".to_string(),
                value: path.to_string(),
            }],
        }
    }

    /// Confirms Full mode does not require a runtime workspace for file paths.
    #[test]
    fn fullModeDoesNotRequireRuntimeWorkspaceForFilePaths() {
        let result = AIToolHandler::checkWorkspaceBoundary(
            &AiPermissionMode::Full,
            &pathTool("/virtual/android/sdcard"),
            &filePathAccessSpec(ToolEffect::READ),
            None,
        );

        assert_eq!(result, Ok(()));
    }

    /// Confirms workspace-scoped modes allow external file reads without a runtime workspace.
    #[test]
    fn workspaceScopedModesAllowExternalFileReadsWithoutRuntimeWorkspace() {
        let readOnlyResult = AIToolHandler::checkWorkspaceBoundary(
            &AiPermissionMode::ReadOnly,
            &pathTool("/virtual/android/sdcard"),
            &filePathAccessSpec(ToolEffect::READ),
            None,
        );
        let workspaceWriteResult = AIToolHandler::checkWorkspaceBoundary(
            &AiPermissionMode::WorkspaceWrite,
            &pathTool("/virtual/android/sdcard"),
            &filePathAccessSpec(ToolEffect::READ),
            None,
        );

        assert_eq!(readOnlyResult, Ok(()));
        assert_eq!(workspaceWriteResult, Ok(()));
    }

    /// Confirms WorkspaceWrite still requires a runtime workspace for file writes.
    #[test]
    fn workspaceWriteRequiresRuntimeWorkspaceForFileWrites() {
        let result = AIToolHandler::checkWorkspaceBoundary(
            &AiPermissionMode::WorkspaceWrite,
            &pathTool("/virtual/android/sdcard"),
            &filePathAccessSpec(ToolEffect::WRITE),
            None,
        );

        assert_eq!(
            result,
            Err(WorkspaceBoundaryError::RequiresApproval(
                "File tool execution requires tool runtime context".to_string()
            ))
        );
    }

    /// Drives the review gate through real preflight for each toggle, verdict and mode branch.
    #[tokio::test(flavor = "current_thread")]
    async fn ai_tool_review_gates_preflight_for_scopes_verdicts_and_modes() {
        use crate::tools::ToolPermissionSystem::{PermissionRequestResult, ToolReviewSettings};
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        let file_write = ToolAccessSpec {
            effect: ToolEffect::WRITE,
            boundary: ToolBoundary::FilePath { effect: ToolEffect::WRITE },
        };
        let high_risk = ToolAccessSpec { effect: ToolEffect::WRITE, boundary: ToolBoundary::None };
        let turn = || ToolRuntimeContext {
            callerName: None,
            callerChatId: Some("review-chat".into()),
            callerParticipantId: None,
            workspacePath: Some("/operitapp/workspaces/project".into()),
            workspaceFolders: vec!["/operitapp/workspaces/project".into()],
            extensionOwner: "config-owner".into(),
            executionData: Default::default(),
        };
        let inside_tool = pathTool("/operitapp/workspaces/project/file.txt");
        let outside_tool = pathTool("/operitapp/outputs/report.txt");

        // Preflight emits lifecycle hooks, so drive it under the native invocation and runtime scope.
        macro_rules! preflight {
            ($handler:expr, $tool:expr, $access:expr) => {{
                let handler_ref = &$handler;
                let context = ToolInvocationContext::capture(handler_ref.clone())
                    .withPolicy(&ToolExecutionPolicy::Ai);
                context.scope(ToolExecutionManager::scopeToolRuntimeContext(
                    turn(),
                    handler_ref.executeAccessPreflightAsync($tool, $access),
                ))
            }};
        }

        // Toggle off: the review model is never consulted and existing policy proceeds unchanged.
        let (fixture, calls) = PipelineFixture::with_review(Ok(r#"{"compliant": true, "reason": "ok"}"#)).await;
        let permissions = fixture.handler.getToolPermissionSystem();
        permissions.saveAiPermissionMode(AiPermissionMode::WorkspaceWrite).await.unwrap();
        let result = preflight!(fixture.handler, &inside_tool, file_write.clone()).await;
        assert!(result.is_ok());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        drop(permissions);
        drop(fixture);

        // Inside-workspace toggle: a compliant verdict approves a workspace file and consults review once.
        let (fixture, calls) = PipelineFixture::with_review(Ok(r#"{"compliant": true, "reason": "safe edit"}"#)).await;
        let permissions = fixture.handler.getToolPermissionSystem();
        permissions.saveAiPermissionMode(AiPermissionMode::WorkspaceWrite).await.unwrap();
        permissions.saveToolReviewSettings(ToolReviewSettings {
            insideWorkspace: true,
            outsideWorkspace: false,
            highRiskTools: false,
        }).await.unwrap();
        let requested = Arc::new(AtomicUsize::new(0));
        let counter = requested.clone();
        permissions.setAsyncPermissionRequester(move |_, _, _| {
            counter.fetch_add(1, Ordering::SeqCst);
            async { PermissionRequestResult::DENY }
        });
        let result = preflight!(fixture.handler, &inside_tool, file_write.clone()).await;
        assert!(result.is_ok());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(requested.load(Ordering::SeqCst), 0);
        drop(permissions);
        drop(fixture);

        // Compliant review supersedes policy approval for an enabled toggle, including outside the workspace.
        let (fixture, calls) = PipelineFixture::with_review(Ok(r#"{"compliant": true, "reason": "safe write"}"#)).await;
        let permissions = fixture.handler.getToolPermissionSystem();
        permissions.saveAiPermissionMode(AiPermissionMode::WorkspaceWrite).await.unwrap();
        permissions.saveToolReviewSettings(ToolReviewSettings {
            insideWorkspace: false,
            outsideWorkspace: true,
            highRiskTools: false,
        }).await.unwrap();
        let requested = Arc::new(AtomicUsize::new(0));
        let counter = requested.clone();
        permissions.setAsyncPermissionRequester(move |_, _, _| {
            counter.fetch_add(1, Ordering::SeqCst);
            async { PermissionRequestResult::DENY }
        });
        let result = preflight!(fixture.handler, &outside_tool, file_write.clone()).await;
        assert!(result.is_ok());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(requested.load(Ordering::SeqCst), 0);
        drop(permissions);
        drop(fixture);

        // Non-compliant review forces manual approval with the review reason; denial blocks execution.
        let (fixture, calls) = PipelineFixture::with_review(Ok(r#"{"compliant": false, "reason": "writes outside task scope"}"#)).await;
        let permissions = fixture.handler.getToolPermissionSystem();
        permissions.saveAiPermissionMode(AiPermissionMode::WorkspaceWrite).await.unwrap();
        permissions.saveToolReviewSettings(ToolReviewSettings {
            insideWorkspace: false,
            outsideWorkspace: true,
            highRiskTools: false,
        }).await.unwrap();
        let descriptions = Arc::new(Mutex::new(Vec::<String>::new()));
        let captured = descriptions.clone();
        permissions.setAsyncPermissionRequester(move |_, description, _| {
            captured.lock().unwrap().push(description);
            async { PermissionRequestResult::DENY }
        });
        let denied = preflight!(fixture.handler, &outside_tool, file_write.clone()).await.unwrap_err();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(denied.error.unwrap().contains("flagged non-compliant by AI review: writes outside task scope"));
        let captured_text = descriptions.lock().unwrap().join("\n");
        assert!(captured_text.contains("flagged this call as non-compliant: writes outside task scope"), "{captured_text}");
        drop(permissions);
        drop(fixture);

        // High-risk review failure (here a model error) falls back to manual approval, and approval lets it run.
        let (fixture, calls) = PipelineFixture::with_review(Err("model offline")).await;
        let permissions = fixture.handler.getToolPermissionSystem();
        permissions.saveAiPermissionMode(AiPermissionMode::Full).await.unwrap();
        permissions.saveToolReviewSettings(ToolReviewSettings {
            insideWorkspace: false,
            outsideWorkspace: false,
            highRiskTools: true,
        }).await.unwrap();
        let descriptions = Arc::new(Mutex::new(Vec::<String>::new()));
        let captured = descriptions.clone();
        permissions.setAsyncPermissionRequester(move |_, description, _| {
            captured.lock().unwrap().push(description);
            async { PermissionRequestResult::ALLOW }
        });
        let high_risk_tool = AITool { name: "execute_cli_command".into(), parameters: Vec::new() };
        let result = preflight!(fixture.handler, &high_risk_tool, high_risk.clone()).await;
        assert!(result.is_ok());
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let captured_text = descriptions.lock().unwrap().join("\n");
        assert!(captured_text.contains("AI review could not complete: Tool review failed: model offline"), "{captured_text}");
        drop(permissions);
        drop(fixture);

        // A mode that denies the effect never consults review; existing approval policy still runs.
        let (fixture, calls) = PipelineFixture::with_review(Ok(r#"{"compliant": true, "reason": "ok"}"#)).await;
        let permissions = fixture.handler.getToolPermissionSystem();
        permissions.saveAiPermissionMode(AiPermissionMode::ReadOnly).await.unwrap();
        permissions.saveToolReviewSettings(ToolReviewSettings {
            insideWorkspace: true,
            outsideWorkspace: true,
            highRiskTools: true,
        }).await.unwrap();
        let descriptions = Arc::new(Mutex::new(Vec::<String>::new()));
        let captured = descriptions.clone();
        permissions.setAsyncPermissionRequester(move |_, description, _| {
            captured.lock().unwrap().push(description);
            async { PermissionRequestResult::DENY }
        });
        let denied = preflight!(fixture.handler, &inside_tool, file_write).await.unwrap_err();
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(denied.error.as_deref(), Some("User denied the tool execution."));
        let captured_text = descriptions.lock().unwrap().join("\n");
        assert!(captured_text.contains("list_files"), "{captured_text}");
        drop(permissions);
        drop(fixture);
    }
}
