use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, OnceLock};
use arc_swap::ArcSwapOption;

#[path = "compat/v1/ChatArchive.rs"]
mod v1_chat_archive;
#[path = "MossTaskRouting.rs"]
mod moss_task_routing;
#[path = "MossUsageDiagnostics.rs"]
mod moss_usage_diagnostics;
#[path = "McpInputs.rs"]
mod mcp_inputs;
use operit_tools::tools::mcp_runtime::plugins::MCPBridge::McpInputHandler;

use operit_host_api::{BrowserAutomationRequest, HostEnvironmentDescriptor};
use operit_model::FunctionType::FunctionType;
use operit_model::PromptFunctionType::PromptFunctionType;
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_model::ToolPrompt::{SystemToolPromptCategory, ToolParameterSchema, ToolPrompt};
use operit_plugin_sdk::js_sdk::{results::TtsSpeakResultData, tts::TtsSpeakRequest};
use operit_plugin_sdk::javascript::JsToolCallResultData;
use operit_providers::chat::config::FunctionalPrompts::FunctionalPrompts;
use operit_providers::chat::config::SystemToolPrompts as ProviderToolPrompts;
use operit_providers::chat::llmprovider::AIService::{ensure_response_completed, SendMessageRequest};
use operit_providers::chat::llmprovider::ThinkingDialect::RequestThinking;
use operit_providers::chat::EnhancedAIService::EnhancedAIService;
use operit_providers::runtime_support::ProviderRuntimeContext;
use operit_tools::runtime_support::{
    CoreNodeToolRuntime, CoreRouteChangeHandler, CoreRouteResumeContext,
    RuntimeBundledExternalSkillAsset,
    RuntimeChatCallRequest, RuntimeChatSendRequest,
    RuntimeChatSlot, RuntimeCoreNodeRouteState, RuntimePluginAsset,
    ToolRuntimeSupport,
    ToolRuntimeSupportFuture,
};
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use operit_tools::tools::skill::SkillManager::SkillManager;
use operit_tools::tools::AIToolHandler::AIToolHandler;
use operit_util::stream::Stream::Stream;
use tokio::sync::Mutex as AsyncMutex;
use serde_json::{json, Value};

use crate::services::core::ChatTurnTransport::{
    AdmittedChatTurn, AdmittedChatTurnWork, ChatTurnTransport, SharedChatTurnTransport,
};
use crate::core::chat::ChatRuntimeHolder::{ChatRuntimeHolder, ChatRuntimeProcessingState};
use crate::core::chat::ChatRuntimeSlot::ChatRuntimeSlot;
use crate::data::preferences::EnvPreferences::EnvPreferences;
use crate::data::preferences::SkillVisibilityPreferences::SkillVisibilityPreferences;
use crate::plugins::BuiltinPluginAssets::{BUILTIN_PLUGIN_ASSETS, BUNDLED_EXTERNAL_PLUGIN_ASSETS};
use crate::plugins::BundledExternalSkillAssets::{
    BUILTIN_SKILL_NAMES, BUNDLED_EXTERNAL_SKILL_ASSETS,
};
use crate::services::TtsPlaybackService::TtsPlaybackService;

/// Creates runtime-backed services required by the tools crate.
pub struct ToolRuntimeSupportService;

impl ToolRuntimeSupportService {
    /// Creates tool runtime support for one application instance.
    pub fn create(
        hostManager: operit_host_api::HostManager::HostManager,
        chatRuntimeHolder: Arc<AsyncMutex<ChatRuntimeHolder>>,
    ) -> Arc<RuntimeToolSupport> {
        Arc::new(RuntimeToolSupport {
            hostManager,
            chatRuntimeHolder,
            preparedChatDelivery: Default::default(),
            mossWorkers: Default::default(),
            mossPrograms: Default::default(),
            avatarMotion: Default::default(),
            chatTurnTransport: Arc::new(ChatTurnTransport::default()),
            runtimeBindings: OnceLock::new(),
            chatProcessingState: OnceLock::new(),
            chatHistoryManager: OnceLock::new(),
            coreNodeToolRuntime: ArcSwapOption::empty(),
            deviceToolRuntime: OnceLock::new(),
            coreRouteChangeHandler: ArcSwapOption::empty(),
            coreLinkCommandHandler: OnceLock::new(),
        })
    }
}

#[derive(Clone)]
struct RuntimeToolBindings {
    toolHandler: AIToolHandler,
    providerRuntimeContext: ProviderRuntimeContext,
}

/// Executes Moss browser steps through the target node's managed Chromium CDP host.
async fn executeMossBrowserCdp(
    hostManager: &operit_host_api::HostManager::HostManager,
    command: operit_tools::tools::MossBrowserTool::MossBrowserCommand,
) -> Result<JsToolCallResultData, String> {
    let host = hostManager.managedBrowserHost.as_ref().ok_or("Desktop Chrome is unavailable")?;
    let response = host.executeBrowserTool(BrowserAutomationRequest {
        requestId: uuid::Uuid::new_v4().to_string(),
        toolName: "moss_browser".into(),
        parametersJson: serde_json::to_string(&command).map_err(|e| e.to_string())?,
    }).await.map_err(|error| error.message)?;
    let value: Value = serde_json::from_str(&response.output).map_err(|e| e.to_string())?;
    Ok(JsToolCallResultData::Value(value))
}

/// Bridges tool-owned interfaces to runtime-owned managers and registries.
pub struct RuntimeToolSupport {
    coreLinkCommandHandler: OnceLock<operit_tools::runtime_support::CoreLinkCommandHandler>,
    preparedChatDelivery: crate::services::PreparedChatDeliveryService::PreparedChatDeliveryService,
    pub(crate) mossWorkers: super::MossScheduleService::Workers,
    mossPrograms: Arc<operit_tools::moss_execution::ProgramCache>,
    pub(crate) avatarMotion: super::MossAvatar::MotionJobs,
    hostManager: operit_host_api::HostManager::HostManager,
    chatRuntimeHolder: Arc<AsyncMutex<ChatRuntimeHolder>>,
    chatTurnTransport: SharedChatTurnTransport,
    runtimeBindings: OnceLock<RuntimeToolBindings>,
    chatProcessingState: OnceLock<ChatRuntimeProcessingState>,
    chatHistoryManager: OnceLock<operit_store::repository::ChatHistoryManager::ChatHistoryManager>,
    coreNodeToolRuntime: ArcSwapOption<Arc<dyn CoreNodeToolRuntime>>,
    deviceToolRuntime: OnceLock<Arc<dyn operit_tools::tools::DeviceTools::DeviceToolRuntime>>,
    coreRouteChangeHandler: ArcSwapOption<CoreRouteChangeHandler>,
}

impl RuntimeToolSupport {
    /// Opens text-to-speech configuration through this runtime's storage host.
    fn ttsConfigManager(&self) -> crate::data::preferences::TtsConfigManager::TtsConfigManager {
        let storage = self
            .hostManager
            .runtimeStorageHost
            .clone()
            .expect("Tool runtime support requires runtime storage");
        crate::data::preferences::TtsConfigManager::TtsConfigManager::newWithStorage(
            operit_store::RuntimeStorePaths::RuntimeStorePaths::default(),
            storage,
        )
    }

    /// Opens model configuration through this runtime's storage host.
    fn modelConfigManager(&self) -> crate::data::preferences::ModelConfigManager::ModelConfigManager {
        let storage = self
            .hostManager
            .runtimeStorageHost
            .clone()
            .expect("Tool runtime support requires runtime storage");
        crate::data::preferences::ModelConfigManager::ModelConfigManager::withStorage(storage)
    }
    /// Opens package environments through this runtime's own storage host.
    fn envPreferences(&self) -> EnvPreferences {
        EnvPreferences::withStorage(
            self.hostManager
                .runtimeStorageHost
                .clone()
                .expect("Package environments require the runtime storage host"),
        )
    }

    /// Applies the same owner-response contract as the embedded WebView host adapter.
    fn validateComposeFilePickerResult(
        &self,
        result: serde_json::Value,
        directory: bool,
    ) -> Result<serde_json::Value, String> {
        let cancelled = result
            .get("cancelled")
            .and_then(serde_json::Value::as_bool)
            .ok_or("File-picker response requires a cancellation flag")?;
        let files = result
            .get("files")
            .and_then(serde_json::Value::as_array)
            .ok_or("File-picker response requires a files array")?;
        if cancelled != files.is_empty() {
            return Err("File-picker cancellation does not match its selection".into());
        }
        let vfs = self.hostManager.vfs().map_err(|error| error.to_string())?;
        for file in files {
            let path = file
                .get("path")
                .and_then(serde_json::Value::as_str)
                .ok_or("Selected resource requires a VFS path")?;
            if file.get("uri").and_then(serde_json::Value::as_str) != Some(path) {
                return Err("Selected resource URI must identify its VFS path".into());
            }
            let canonical = operit_vfs::VfsPath::canonicalizeVfsPath(path)?;
            if canonical != path {
                return Err("Selected resource requires a canonical VFS path".into());
            }
            let entry = vfs.fileExists(path).map_err(|error| error.to_string())?;
            if !entry.exists || entry.isDirectory != directory {
                return Err("Selected resource is not accessible through its VFS path".into());
            }
            if !directory
                && file.get("size").and_then(serde_json::Value::as_i64) != Some(entry.size)
            {
                return Err("Selected file size does not match its VFS resource".into());
            }
        }
        Ok(result)
    }

    /// Starts one host-owned delivery worker. It survives plugin unload and restores persisted plans.
    pub fn startScheduledChatDelivery(self: &Arc<Self>) -> Result<(), String> {
        if self.hostManager.runtimeStorageHost.is_none() { return Ok(()); }
        let manager = self.runtimeBindings()?.toolHandler.getOrCreatePackageManager();
        let readiness = manager.load_full().packageRegistryReadiness();
        let scheduler = self.hostManager.hostRuntimeTaskSchedulerHost.clone().ok_or("Scheduled chat scheduler is unavailable")?;
        let memoryReady = readiness.clone();
        let memoryTimer = scheduler.clone();
        let memoryRuntime = Arc::downgrade(self);
        scheduler.scheduleHostRuntimeAsyncTask("moss-memory-review", Box::new(move || Box::pin(async move {
            if let Err(error) = memoryReady.wait_until_ready().await {
                operit_util::AppLogger::AppLogger::e("MossMemory", &error);
                return;
            }
            let mut scan = 0;
            let mut observed = None;
            loop {
                let Some(runtime) = memoryRuntime.upgrade() else { break; };
                let result = async {
                    let storage = runtime.hostManager.runtimeStorageHost.clone().ok_or("Missing memory storage")?;
                    if let Err(error) = super::MossMemoryService::observe_growth(&storage, &mut observed) {
                        operit_util::AppLogger::AppLogger::w("MossGrowth", &error);
                    }
                    super::MossMemoryService::review(storage, runtime.runtimeChatHistoryManager()?, &runtime, &mut scan).await
                }.await;
                let interval = match result {
                    Ok(()) => 15_000,
                    Err(error) => {
                        operit_util::AppLogger::AppLogger::w("MossMemory", &error);
                        120_000
                    }
                };
                drop(runtime);
                if memoryTimer.waitForHostRuntimeDelay(interval).await.is_err() { break; }
            }
        }))).map_err(|error| error.to_string())?;
        use super::MossScheduleService::Lane;
        self.start_moss_plans()?;
        let observer = Arc::downgrade(self);
        let clock = scheduler.clone();
        let tasksReady = readiness.clone();
        let updates = self.mossWorkers.changed.clone();
        scheduler.scheduleHostRuntimeAsyncTask("moss-task-sync", Box::new(move || Box::pin(async move {
            if let Err(error) = tasksReady.wait_until_ready().await {
                operit_util::AppLogger::AppLogger::e("MossTaskSync", &error);
                return;
            }
            let mut retry_after = BTreeMap::new();
            loop {
                let Some(runtime) = observer.upgrade() else { break; };
                if let Err(error) = super::MossScheduleService::observe_tasks(
                    &runtime.mossWorkers, &runtime.hostManager, runtime.as_ref(), &mut retry_after,
                ).await {
                    operit_util::AppLogger::AppLogger::w("MossTaskSync", &error);
                }
                drop(runtime);
                tokio::select! {
                    _ = updates.notified() => {
                        // Coalesce a burst of individual tool completions.
                        if clock.waitForHostRuntimeDelay(150).await.is_err() { break; }
                    },
                    delay = clock.waitForHostRuntimeDelay(3000) => if delay.is_err() { break; }
                }
            }
        }))).map_err(|error| error.to_string())?;
        let lanes = [
            (Lane::Scheduled, "moss-scheduled-tasks"),
            (Lane::Publish, "moss-task-summaries"),
            (Lane::Observation, "moss-observe-terminal"),
            (Lane::Observation, "moss-observe-terminal"),
        ].into_iter().chain((0..super::MossScheduleService::MAX_BACKGROUND_WORKERS)
            .map(|_| (Lane::Background, "moss-background-tasks")));
        for (lane, name) in lanes {
            let ready = readiness.clone();
            let timer = scheduler.clone();
            let signal = self.mossWorkers.signal(lane).clone();
            let weak = Arc::downgrade(self);
            scheduler.scheduleHostRuntimeAsyncTask(name, Box::new(move || Box::pin(async move {
                if let Err(error) = ready.wait_until_ready().await {
                    operit_util::AppLogger::AppLogger::e("MossSchedule", &error);
                    return;
                }
                loop {
                    let Some(runtime) = weak.upgrade() else { break; };
                    let result = async {
                        let storage = runtime.hostManager.runtimeStorageHost.clone().ok_or("Moss task storage is unavailable")?;
                        let bindings = runtime.runtimeBindings()?;
                        super::MossScheduleService::runNext(
                            &runtime.mossWorkers, lane, storage, &runtime.chatRuntimeHolder,
                            || EnhancedAIService::new(bindings.toolHandler.clone(), bindings.providerRuntimeContext.clone()),
                        ).await
                    }.await;
                    if let Err(error) = result {
                        operit_util::AppLogger::AppLogger::w("MossSchedule", &error);
                    }
                    drop(runtime);
                    tokio::select! {
                        _ = signal.notified() => {},
                        delay = timer.waitForHostRuntimeDelay(if matches!(lane, Lane::Background | Lane::Observation) { 60_000 } else { 1_000 }) => {
                            if delay.is_err() { break; }
                        }
                    }
                }
            }))).map_err(|error| error.to_string())?;
        }
        let timer = scheduler.clone();
        let weak = Arc::downgrade(self);
        scheduler.scheduleHostRuntimeAsyncTask("scheduled-chat-messages", Box::new(move || Box::pin(async move {
            if let Err(error) = readiness.wait_until_ready().await {
                operit_util::AppLogger::AppLogger::e("ScheduledChatMessages", &error);
                return;
            }
            loop {
                let Some(runtime) = weak.upgrade() else { break; };
                if let Err(error) = runtime.preparedChatDelivery.reconcile(&runtime.hostManager, &runtime.chatRuntimeHolder).await {
                    operit_util::AppLogger::AppLogger::e("ScheduledChatMessages", &error);
                }
                drop(runtime);
                if timer.waitForHostRuntimeDelay(1000).await.is_err() { break; }
            }
        }))).map_err(|e| e.message)
    }

    /// Binds services that depend on the tool runtime support instance itself.
    pub fn bindRuntimeServices(
        &self,
        toolHandler: AIToolHandler,
        providerRuntimeContext: ProviderRuntimeContext,
    ) -> Result<(), String> {
        self.runtimeBindings
            .set(RuntimeToolBindings {
                toolHandler,
                providerRuntimeContext,
            })
            .map_err(|_| "Tool runtime services are already bound".to_string())
    }

    /// Captures live execution-flow readers before publishing the initialized chat runtime.
    #[allow(non_snake_case)]
    pub(crate) fn bindChatProcessingState(
        &self,
        state: ChatRuntimeProcessingState,
    ) -> Result<(), String> {
        self.chatProcessingState
            .set(state)
            .map_err(|_| "Tool runtime chat processing state is already bound".to_string())
    }

    /// Captures the canonical manager shared with this runtime's chat delegates and execution leases.
    pub fn bindChatHistoryManager(
        &self,
        manager: operit_store::repository::ChatHistoryManager::ChatHistoryManager,
    ) -> Result<(), String> {
        self.chatHistoryManager
            .set(manager)
            .map_err(|_| "Tool runtime chat record store is already bound".to_string())
    }

    /// Returns the captured record manager without reacquiring a chat holder or resolving global store roots.
    fn runtimeChatHistoryManager(
        &self,
    ) -> Result<&operit_store::repository::ChatHistoryManager::ChatHistoryManager, String> {
        self.chatHistoryManager
            .get()
            .ok_or_else(|| "Tool runtime chat record store is not bound".to_string())
    }

    /// Opens the canonical ordinary appearance manager with this runtime's actual preference-storage host.
    fn runtimeThemeConfigManager(&self) -> Result<crate::data::preferences::ThemeConfigManager::ThemeConfigManager, String> {
        let storageHost = self.hostManager.runtimeStorageHost.clone()
            .ok_or_else(|| "RuntimeStorageHost is not registered for theme configuration".to_string())?;
        Ok(crate::data::preferences::ThemeConfigManager::ThemeConfigManager::new(storageHost))
    }

    /// Returns services bound to this runtime support instance.
    fn runtimeBindings(&self) -> Result<&RuntimeToolBindings, String> {
        self.runtimeBindings
            .get()
            .ok_or_else(|| "Tool runtime services are not bound".to_string())
    }
}

/// Keep the non-Send Link future on its Host executor. The tool only awaits the reply.
async fn route_remote_moss_schedule(
    scheduler: &dyn operit_host_api::HostRuntimeTaskSchedulerHost,
    router: Arc<dyn operit_link::CoreRouteRuntime>,
    worker: &str,
    command: Value,
) -> Result<Value, String> {
    use operit_rslink_runtime::{
        core_route_call_response, decode_core_call_response, to_core_arg_value,
    };

    let args = to_core_arg_value(json!({"targetNodeId": worker, "command": command}))
        .map_err(|error| error.to_string())?;
    let (mut sender, receiver) = tokio::sync::oneshot::channel();
    scheduler
        .scheduleHostRuntimeAsyncTask(
            "moss-schedule-route",
            Box::new(move || {
                Box::pin(async move {
                    let call = core_route_call_response(router.as_ref(), "manageMossSchedules", args);
                    let response = tokio::select! {
                        biased;
                        _ = sender.closed() => return,
                        response = call => response,
                    };
                    let _ = sender.send(decode_core_call_response::<Value>(response));
                })
            }),
        )
        .map_err(|error| format!("Could not schedule Moss request for {worker}: {error}"))?;
    let reply = tokio::select! {
        reply = receiver => reply,
        _ = scheduler.waitForHostRuntimeDelay(12_000) => {
            return Err(format!("No receipt from {worker}. Verify the same task ID before retrying."));
        }
    };
    reply
        .map_err(|_| format!("Moss route to {worker} closed without a response"))?
        .map_err(|error| format!("Moss background node {worker}: {error}"))
}

impl ToolRuntimeSupport for RuntimeToolSupport {
    fn media_generation_enabled(&self, kind: &str) -> bool {
        use operit_providers::chat::llmprovider::MediaGeneration::MediaKind;
        let kind = match kind {
            "generate_image" => MediaKind::Image,
            "generate_video" => MediaKind::Video,
            _ => return false,
        };
        self.modelConfigManager().generationTarget(kind).is_ok_and(|target| target.is_some())
    }

    fn generate_chat_media(&self, request: operit_tools::tools::MediaGenerationTool::GenerationRequest)
        -> futures_util::future::BoxFuture<'_, Result<Value, String>> {
        Box::pin(async move {
            super::MossAvatar::chat_media(
                self.modelConfigManager(), self.runtimeChatHistoryManager()?, request,
                self.runtimeBindings()?.toolHandler.runtimeSupport(), &self.avatarMotion,
            ).await
        })
    }
    fn moss_file_receipt(&self, path: &str) -> Result<Option<operit_tools::ToolExecutionManager::MossFileReceipt>, String> {
        super::MossArtifacts::file_receipt(&self.hostManager, path)
    }

    /// Advertises interactive inputs only while an owner is listening.
    fn mcpInputHandler(&self) -> Option<&dyn McpInputHandler> {
        crate::services::RuntimeHostInteractionService::hasSystemCollector(
            &self.hostManager.ownerInteractionScope,
        ).then_some(self)
    }

    /// Installs the live command handler once when the owning Core is composed.
    fn bindCoreLinkCommandHandler(&self, handler: operit_tools::runtime_support::CoreLinkCommandHandler) -> Result<(), String> {
        self.coreLinkCommandHandler.set(handler).map_err(|_| "Core network command handler is already installed".into())
    }

    /// Keeps network mutations on the same Core services used by the UI and routing.
    fn executeCoreLinkCommand(&self, args: Vec<String>, json: bool) -> ToolRuntimeSupportFuture<'_, Result<String, String>> {
        Box::pin(async move {
            let handler = self.coreLinkCommandHandler.get().ok_or("Core network commands are not initialized")?;
            handler(args, json).await
        })
    }

    fn moss_extension_routes(&self) -> Result<RuntimeCoreNodeRouteState, String> {
        self.raw_routes()
    }

    fn moss_routes(&self) -> Result<RuntimeCoreNodeRouteState, String> {
        let routes = self.raw_routes()?;
        let host = self.hostManager.runtimeStorageHost.as_deref().ok_or("Missing MOSS storage.")?;
        super::MossDeployment::restrict(host, routes)
    }

    fn moss_tool_directory(&self, need_catalog: bool) -> Result<operit_tools::moss_execution::Directory, String> {
        let routes = self.moss_routes()?;
        // Bound tools without a program declaration only need live membership.
        // Avoid reading every device record and terminal profile on that path.
        let features = if need_catalog {
            let storage = self.hostManager.runtimeStorageHost.clone().ok_or("Missing MOSS storage.")?;
            let mut catalog = super::MossScheduleService::catalog(storage)?;
            catalog[routes.currentNodeId.as_str()] =
                super::MossScheduleService::directory_features(&self.hostManager);
            catalog
        } else { Value::Null };
        Ok(operit_tools::moss_execution::Directory {
            routes, features, cache: self.mossPrograms.clone(),
        })
    }

    fn moss_browser_node(&self, state: &RuntimeCoreNodeRouteState) -> Result<String, String> {
        let storage = self.hostManager.runtimeStorageHost.clone().ok_or("Memory storage is unavailable.")?;
        super::MossMemoryService::browser_node(storage, state)
    }

    fn record_moss_browser(&self, node: &str, success: bool, elapsed_ms: i64) {
        let Some(storage) = self.hostManager.runtimeStorageHost.clone() else { return; };
        if let Err(error) = super::MossMemoryService::record_browser(storage, node, success, elapsed_ms) {
            operit_util::AppLogger::AppLogger::w("MossMemory", &error);
        }
    }

    fn moss_memory_context(&self, moss: bool, task: bool, query: &str) -> Result<String, String> {
        let Some(storage) = self.hostManager.runtimeStorageHost.clone() else { return Ok(String::new()); };
        let history = if moss && !task { Some(self.runtimeChatHistoryManager()?) } else { None };
        let mut result = super::MossMemoryService::context(storage.clone(), moss, task, query, history)?;
        if let Some(history) = history {
            super::MossExtensions::enrich(&mut result, storage.as_ref(), history)?;
        }
        Ok(result)
    }

    fn moss_memory_command(&self, moss: bool, command: Value) -> Result<Value, String> {
        let storage = self.hostManager.runtimeStorageHost.clone().ok_or("Memory storage is unavailable.")?;
        super::MossMemoryService::tool(storage, self.runtimeChatHistoryManager()?, moss, command)
    }

    fn moss_user_times(&self) -> Result<Vec<i64>, String> {
        let storage = self.hostManager.runtimeStorageHost.as_deref().ok_or("Missing MOSS storage.")?;
        let modules = super::MossExtensions::modules(storage)?;
        if !modules.time_anchor { return Err("本机 MOSS 时间感已关闭。".into()); }
        let times = self.runtimeChatHistoryManager()?.mossPluginUserTimes(modules.time_anchor_since)
            .map_err(|err|err.to_string())?;
        let current = super::MossExtensions::modules(storage)?;
        if !current.time_anchor || current.time_anchor_since != modules.time_anchor_since {
            return Err("读取期间 MOSS 时间感设置已变化。".into());
        }
        Ok(times)
    }

    fn moss_memory_kinds(&self) -> Result<Vec<&'static str>, String> {
        let storage = self.hostManager.runtimeStorageHost.as_deref().ok_or("Missing MOSS storage.")?;
        let modules = super::MossExtensions::modules(storage)?;
        let mut kinds = Vec::new();
        if modules.interests { kinds.push("interest"); }
        if modules.episodes { kinds.push("recall"); }
        Ok(kinds)
    }

    fn moss_extension_catalog(&self) -> Result<Vec<String>,String> {
        let storage = self.hostManager.runtimeStorageHost.as_deref().ok_or("Missing MOSS storage.")?;
        super::MossExtensions::advertised(storage)
    }

    fn moss_disabled_tools(&self) -> Result<Vec<&'static str>,String> {
        let storage = self.hostManager.runtimeStorageHost.as_deref().ok_or("Missing MOSS storage.")?;
        Ok(super::MossExtensions::modules(storage)?.disabled_tools())
    }

    fn moss_extension_query(&self, id: String, input: String)
        -> futures_util::future::BoxFuture<'_, Result<Value,String>> {
        Box::pin(async move {
            super::MossExtensions::query(&self.runtimeBindings()?.toolHandler, &id, input).await
        })
    }

    fn executeMossBrowserWindow(
        &self,
        command: operit_tools::tools::MossBrowserTool::MossBrowserCommand,
    ) -> ToolRuntimeSupportFuture<'_, Result<operit_plugin_sdk::javascript::JsToolCallResultData, String>> {
        let service = super::RuntimeDeviceSurfaceService::RuntimeDeviceSurfaceService::getInstance(&self.hostManager);
        let hostManager = self.hostManager.clone();
        Box::pin(async move {
            let storage = self.hostManager.runtimeStorageHost.clone()
                .ok_or("Browser window automation requires runtime storage")?;
            let node = operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(storage.clone())
                .identity()?.nodeId;
            let policy = operit_store::NetworkControlStore::NetworkControlStore::new(storage)?;
            if !policy.nodeHasCapability(&node, "runtime.execute", None)? {
                return Err("This device has not granted runtime execution access".into());
            }
            command.validate()?;
            if hostManager.managedBrowserHost.is_some() {
                executeMossBrowserCdp(&hostManager, command).await
            } else {
                service.executeMossBrowserWindow(command).await
            }
        })
    }

    fn executeMossNodeSettings<'a>(
        &'a self, origin: &'a str, command: Value,
    ) -> ToolRuntimeSupportFuture<'a, Result<Value, String>> {
        Box::pin(async move {
            super::MossNodeSettings::receive(&self.runtimeBindings()?.toolHandler, origin, command).await
        })
    }

    fn routeMossScheduleCommand(&self, command: Value)
        -> futures_util::future::BoxFuture<'_, Result<Value, String>> {
        Box::pin(self.route_moss_tool(command))
    }

    fn mossScheduleCommand(&self, command: Value) -> futures_util::future::BoxFuture<'_, Result<Value, String>> {
        Box::pin(self.receive_moss_command(command))
    }

    /// Shares the same identity-bound repository used by chat execution.
    fn chatHistoryManager(&self) -> Result<operit_store::repository::ChatHistoryManager::ChatHistoryManager, String> {
        self.runtimeChatHistoryManager().cloned()
    }

    /// Routes plugin approval decisions to the same broker used by inline chat controls.
    fn toolPermissionCommand(&self, payload: serde_json::Value) -> Result<serde_json::Value, String> {
        use crate::services::RuntimeHostInteractionService::{pendingToolPermissions, respondChatToolPermission};
        #[derive(serde::Deserialize)]
        #[serde(tag = "operation", deny_unknown_fields)]
        enum Command {
            #[serde(rename = "list")]
            List,
            #[serde(rename = "respond", rename_all = "camelCase")]
            Respond { chat_id: String, request_id: String, result: operit_plugin_sdk::js_sdk::toolpkg::ToolPkgToolPermissionDecision },
        }
        match serde_json::from_value(payload).map_err(|error| error.to_string())? {
            Command::List => serde_json::to_value(pendingToolPermissions(&self.hostManager.ownerInteractionScope)).map_err(|error| error.to_string()),
            Command::Respond { chat_id, request_id, result } => {
                let decision = match result {
                    operit_plugin_sdk::js_sdk::toolpkg::ToolPkgToolPermissionDecision::Allow => "allow",
                    operit_plugin_sdk::js_sdk::toolpkg::ToolPkgToolPermissionDecision::Deny => "deny",
                    operit_plugin_sdk::js_sdk::toolpkg::ToolPkgToolPermissionDecision::AllowSession => "allow_session",
                };
                respondChatToolPermission(&self.hostManager.ownerInteractionScope, chat_id, request_id, decision.into())?;
                Ok(serde_json::Value::Null)
            }
        }
    }

    /// Imports the v1 migrator's archive through the runtime's bound chat store.
    fn importV1MigratorArchive(&self, path: String) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<serde_json::Value, String>> + Send + '_>> {
        Box::pin(v1_chat_archive::import(self, path))
    }

    /// Executes one Compose DSL WebView controller command through the attached UI owner.
    fn composeWebViewControllerCommand(&self, payload: serde_json::Value) -> operit_tools::runtime_support::ToolRuntimeSupportFuture<'_, Result<serde_json::Value, String>> {
        Box::pin(async move {
            use crate::services::RuntimeHostInteractionService::{
                requestOwnerComposeWebViewControllerScoped, RuntimeHostInteractionComposeWebViewControllerPayload,
            };
            let response = requestOwnerComposeWebViewControllerScoped(&self.hostManager.ownerInteractionScope,
                RuntimeHostInteractionComposeWebViewControllerPayload {
                    commandJson: payload.to_string(),
                },
                std::time::Duration::from_secs(60),
            ).await?;
            serde_json::from_str(&response.result)
                .map_err(|error| format!("Invalid Compose controller owner response: {error}"))
        })
    }

    /// Opens one Compose DSL file picker through the attached UI owner.
    fn composeFilePickerCommand(&self, request: operit_host_api::ComposeDslFilePickerRequest) -> operit_tools::runtime_support::ToolRuntimeSupportFuture<'_, Result<serde_json::Value, String>> {
        Box::pin(async move {
            use crate::services::RuntimeHostInteractionService::{
                requestOwnerComposeFilePickerScoped, RuntimeHostInteractionComposeFilePickerPayload,
            };
            let directory = request.picker == operit_host_api::ComposeDslFilePickerMode::Directory;
            let requestJson = serde_json::to_string(&request)
                .map_err(|error| format!("Compose DSL file picker request encode failed: {error}"))?;
            let response = requestOwnerComposeFilePickerScoped(&self.hostManager.ownerInteractionScope,
                RuntimeHostInteractionComposeFilePickerPayload { requestJson },
                std::time::Duration::from_secs(600),
            ).await?;
            let result: serde_json::Value = serde_json::from_str(&response.resultJson)
                .map_err(|error| format!("Invalid Compose file-picker owner response: {error}"))?;
            self.validateComposeFilePickerResult(result, directory)
        })
    }

    /// Saves a Compose DSL export through the attached UI owner.
    fn composeFileSaveCommand(&self, request: operit_host_api::ComposeDslFileSaveRequest) -> operit_tools::runtime_support::ToolRuntimeSupportFuture<'_, Result<serde_json::Value, String>> {
        Box::pin(async move {
            use crate::services::RuntimeHostInteractionService::{
                requestOwnerComposeFileSaveScoped, RuntimeHostInteractionComposeFileSavePayload,
            };
            let requestJson = serde_json::to_string(&request)
                .map_err(|error| format!("Compose DSL file save request encode failed: {error}"))?;
            let response = requestOwnerComposeFileSaveScoped(&self.hostManager.ownerInteractionScope,
                RuntimeHostInteractionComposeFileSavePayload { requestJson },
                std::time::Duration::from_secs(600),
            ).await?;
            serde_json::from_str(&response.resultJson)
                .map_err(|error| format!("Invalid Compose file-save owner response: {error}"))
        })
    }

    fn bindDeviceToolRuntime(&self, runtime: Arc<dyn operit_tools::tools::DeviceTools::DeviceToolRuntime>) -> Result<(), String> {
        self.deviceToolRuntime.set(runtime).map_err(|_| "Device tool routing is already initialized".into())
    }
    fn closeDeviceTransports(&self, owner: &str) {
        if let Some(runtime)=self.deviceToolRuntime.get() {runtime.close_transports(owner);}
    }
    fn pairedDeviceSession(&self, node: &str) -> Result<String, String> {
        self.deviceToolRuntime.get().ok_or("Device tool routing is not initialized")?
            .paired_device_session(node)
    }

    fn executeDeviceTool(&self, request: operit_plugin_sdk::javascript::JsToolCallRequest)
        -> operit_plugin_sdk::javascript::JsExecutionCompletion<operit_plugin_sdk::javascript::JsToolCallResult> {
        if let Some(device) = request.device.as_ref().filter(|device|
            device.action != operit_plugin_sdk::javascript::JsDeviceToolAction::Cancel
                && super::MossDeployment::in_turn()
        ) {
            // Only the native, addressed extension query uses the connector's own target scope.
            let extension = super::MossExtensions::is_extension_request(&request, &device.node_id);
            let directory = if extension { self.moss_extension_routes() } else { self.moss_routes() };
            let check = directory.and_then(|routes| {
                if routes.nodes.iter().any(|node| node.nodeId == device.node_id
                    && (!extension || node.canExecute || node.nodeId == routes.currentNodeId)) {
                    Ok(())
                } else if extension {
                    Err("The extension device is no longer available in this Space.".to_string())
                } else {
                    Err("This device is not selected for MOSS. Review device selection.".to_string())
                }
            });
            if let Err(error) = check {
                return Box::pin(async move { operit_tools::tools::DeviceTools::failure(error) });
            }
        }
        match self.deviceToolRuntime.get() {
            Some(runtime) => runtime.dispatch(request),
            None => Box::pin(async { operit_tools::tools::DeviceTools::failure("Device tool routing is not initialized") }),
        }
    }

    /// Installs the live routing capability provided by the outer Core proxy.
    #[allow(non_snake_case)]
    fn bindCoreNodeToolRuntime(&self, runtime: Arc<dyn CoreNodeToolRuntime>) -> Result<(), String> {
        self.coreNodeToolRuntime.store(Some(Arc::new(runtime)));
        Ok(())
    }

    /// Reads the current routing state from the installed outer Core proxy.
    #[allow(non_snake_case)]
    fn coreNodeRouteState(&self) -> Result<RuntimeCoreNodeRouteState, String> {
        if super::MossDeployment::in_turn() {
            self.moss_routes()
        } else {
            self.raw_routes()
        }
    }

    /// Installs the route change controller supplied by the owning Core application.
    #[allow(non_snake_case)]
    fn bindCoreRouteChangeHandler(&self, handler: CoreRouteChangeHandler) -> Result<(), String> {
        let previous = self.coreRouteChangeHandler.compare_and_swap(
            &None::<Arc<CoreRouteChangeHandler>>, Some(Arc::new(handler)),
        );
        if previous.is_some() {
            return Err("Core route change handler is already bound".to_string());
        }
        Ok(())
    }

    /// Requests a route change through the installed Core application controller.
    #[allow(non_snake_case)]
    fn requestCoreRouteChange<'a>(
        &'a self,
        chatId: String,
        targetNodeId: String,
        resumeContext: CoreRouteResumeContext,
    ) -> ToolRuntimeSupportFuture<'a, Result<(), String>> {
        let handler = self.coreRouteChangeHandler.load_full();
        Box::pin(async move {
            let handler =
                handler.ok_or_else(|| "Core route change handler is not bound".to_string())?;
            handler(chatId, targetNodeId, resumeContext).await
        })
    }

    /// Reads complete real configured model records and validates the public SDK shape.
    #[allow(non_snake_case)]
    fn listModelSummaries(
        &self,
    ) -> Result<Vec<operit_plugin_sdk::js_sdk::models::ModelsSummary>, String>
    {
        let manager = self.modelConfigManager();
        let bindings = crate::data::preferences::FunctionalConfigManager::FunctionalConfigManager::forModelConfig(manager.clone())
            .effectiveBindings().map_err(|error| error.to_string())?;
        let summaries = manager
            .getAllModelSummaries()
            .map_err(|error| error.to_string())?;
        let mut models: Vec<operit_plugin_sdk::js_sdk::models::ModelsSummary> =
            serde_json::from_value(serde_json::to_value(summaries).map_err(|error| error.to_string())?)
                .map_err(|error| error.to_string())?;
        for model in &mut models {
            model.functions = Some(bindings.iter().filter(|(_, binding)| {
                model.providerId == binding.providerId && model.modelId == binding.modelId
            }).map(|(role, _)| (*role).to_owned()).collect());
        }
        Ok(models)
    }

    /// Synthesizes speech with the selected provider and waits for its audio.
    fn synthesizeSpeech(&self, request: operit_plugin_sdk::js_sdk::tts::TtsSynthesizeRequest)
        -> futures_util::future::BoxFuture<'_, Result<operit_plugin_sdk::js_sdk::results::TtsSynthesizeResultData, String>> {
        Box::pin(async move {
            let id = match request.configId {
                Some(id) => id,
                None => self.getCurrentTtsConfigId()?,
            };
            crate::services::TtsSynthesisService::TtsSynthesisService::getInstance(&self.hostManager)
                .synthesizeAudioWithConfig(&id, &request.text).await
        })
    }

    /// Resolves the selected voice and starts configured speech with utterance-only overrides.
    #[allow(non_snake_case)]
    fn speakSpeech(
        &self,
        request: TtsSpeakRequest,
        owner: Option<String>,
    ) -> futures_util::future::BoxFuture<'_, Result<TtsSpeakResultData, String>> {
        Box::pin(async move {
            let playbackKey = match request.playbackId {
                Some(id) => {
                    if id.is_empty() || id.trim() != id || id.len() > 128 {
                        return Err("Speech playback ID must be 1–128 bytes of trimmed text".into());
                    }
                    Some((owner.ok_or("Named speech requires an authenticated plugin")?, id))
                }
                None => None,
            };
            let manager = self.ttsConfigManager();
            let id = match request.configId {
                Some(id) => id,
                None => manager.getCurrentTtsConfigId()?,
            };
            let mut config = manager.getTtsConfig(&id)?;
            if let Some(speed) = request.speed {
                config.speed = speed;
            }
            let interrupt = request.interrupt.unwrap_or(true);
            let pitch = request.pitch.unwrap_or(1.0);
            let providerType =
                operit_model::TtsConfig::TtsProviderType::normalize(&config.providerType);
            let speed = config.speed;
            let status = TtsPlaybackService::speakConfigured(
                &self.hostManager,
                config,
                request.text,
                interrupt,
                pitch,
                request.waitForCompletion.unwrap_or(false),
                playbackKey,
            )
            .await?;
            Ok(TtsSpeakResultData {
                providerType,
                started: status.active,
                interrupt,
                speed,
                pitch,
            })
        })
    }

    /// Cancels a queued or playing utterance owned by this plugin.
    fn cancelSpeech<'a>(&'a self, owner: &'a str, id: &'a str)
        -> futures_util::future::BoxFuture<'a, Result<bool, String>> {
        Box::pin(async move {
            TtsPlaybackService::getInstance(&self.hostManager)?.cancelConfigured(owner, id).await
        })
    }

    fn transcribeSpeech(&self, request: operit_plugin_sdk::js_sdk::stt::SttTranscribeRequest)
        -> futures_util::future::BoxFuture<'_, Result<operit_plugin_sdk::js_sdk::results::SttTranscribeResultData, String>> {
        Box::pin(async move {
            let service = crate::services::SttRecognitionService::SttRecognitionService::getInstance(&self.hostManager);
            let result = match request.configId {
                Some(id) => service.transcribeWithConfigId(id, request.audio, request.fileName, request.contentType, request.language).await?,
                None => service.transcribeCurrent(request.audio, request.fileName, request.contentType, request.language).await?,
            };
            Ok(operit_plugin_sdk::js_sdk::results::SttTranscribeResultData { text: result.text })
        })
    }

    /// Reads complete real configured speech records without consulting character preferences.
    #[allow(non_snake_case)]
    fn listTtsConfigs(
        &self,
    ) -> Result<Vec<operit_plugin_sdk::js_sdk::tts::TtsConfig>, String> {
        let configs = self.ttsConfigManager()
            .getAllTtsConfigs()?;
        serde_json::from_value(serde_json::to_value(configs).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())
    }

    /// Reads full named appearance records from the canonical ordinary preference ledger.
    #[allow(non_snake_case)]
    fn listThemeConfigs(&self) -> Result<Vec<operit_plugin_sdk::js_sdk::theme::ThemeConfig>, String> {
        let configs = self.runtimeThemeConfigManager()?.list().map_err(|error| error.to_string())?;
        serde_json::from_value(serde_json::to_value(configs).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())
    }

    /// Applies only an exact existing named theme using the canonical ordinary appearance transaction.
    #[allow(non_snake_case)]
    fn applyThemeConfig(&self, id: String) -> Result<operit_plugin_sdk::js_sdk::theme::ThemeConfig, String> {
        if id.trim().is_empty() || id.trim() != id {
            return Err("Theme configuration ID must be exact nonblank text".to_string());
        }
        let config = self.runtimeThemeConfigManager()?.apply(id).map_err(|error| error.to_string())?;
        serde_json::from_value(serde_json::to_value(config).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())
    }

    /// Reads the current canonical speech ID without interpreting role references or plugin ownership.
    #[allow(non_snake_case)]
    fn getCurrentTtsConfigId(&self) -> Result<String, String> {
        self.ttsConfigManager().getCurrentTtsConfigId()
    }

    /// Validates the exact speech identity before calling the existing canonical persistence setter.
    #[allow(non_snake_case)]
    fn setCurrentTtsConfigId(&self, id: String) -> Result<String, String> {
        if id.trim().is_empty() || id.trim() != id {
            return Err("TTS configuration ID must be exact nonblank text".to_string());
        }
        self.ttsConfigManager().setCurrentTtsConfigId(&id)
    }

    /// Reads each actual canonical tool-source registry after readiness, without heuristic name classification.
    #[allow(non_snake_case)]
    fn readToolSourceCatalog<'a>(
        &'a self,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<
                        operit_plugin_sdk::js_sdk::catalog::CatalogToolSources,
                        String,
                    >,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            use operit_plugin_sdk::js_sdk::catalog::{CatalogToolSource, CatalogToolSources};
            let mut handler = self.runtimeBindings()?.toolHandler.clone();
            let manager =
                RuntimePackageManager::readySnapshot(handler.getOrCreatePackageManager()).await?;
            handler.registerDefaultTools();
            let registered = handler
                .getAllToolNames()
                .into_iter()
                .collect::<std::collections::HashSet<_>>();
            let categories =
                self.buildBuiltinAndInternalCategories(false, &self.hostManager.hostEnvironment);
            let mut builtinTools = BTreeMap::new();
            for category in categories {
                for tool in category.tools {
                    if !registered.contains(&tool.name) {
                        continue;
                    }
                    let entry = CatalogToolSource {
                        name: tool.name.clone(),
                        displayName: tool.name.clone(),
                        description: tool.description,
                    };
                    if builtinTools.insert(tool.name.clone(), entry).is_some() {
                        return Err(format!(
                            "Duplicate builtin tool catalog entry: {}",
                            tool.name
                        ));
                    }
                }
            }
            let packages = manager
                .getAvailablePackages()
                .into_iter()
                .filter(|(name, _)| !manager.isToolPkgContainer(name))
                .map(|(name, package)| CatalogToolSource {
                    name,
                    displayName: package.display_name.resolve(false),
                    description: package.description.resolve(false),
                })
                .collect();
            let (skillPackages, errors) = SkillManager::fromDefaultPaths(
                manager.filesystem(),
                self.hostManager
                    .runtimeStorageHost
                    .clone()
                    .expect("Skill catalog requires the runtime storage host"),
            )
            .getAvailableSkillsSnapshot();
            if !errors.is_empty() {
                return Err(serde_json::to_string(&errors).map_err(|error| error.to_string())?);
            }
            let skills = skillPackages
                .into_iter()
                .map(|(name, skill)| CatalogToolSource {
                    displayName: name.clone(),
                    name,
                    description: skill.description,
                })
                .collect();
            let mcpServers = manager
                .getAvailableServerPackages()
                .into_iter()
                .map(|(name, server)| CatalogToolSource {
                    displayName: server.name,
                    name,
                    description: server.description,
                })
                .collect();
            Ok(CatalogToolSources {
                builtinTools: builtinTools.into_values().collect(),
                packages,
                skills,
                mcpServers,
            })
        })
    }

    /// Reads one stored environment variable.
    #[allow(non_snake_case)]
    fn readEnvironmentVariable(&self, packageName: &str, key: &str) -> Result<Option<String>, String> {
        self.envPreferences()
            .getEnv(packageName, key)
    }

    /// Writes one stored environment variable.
    #[allow(non_snake_case)]
    fn writeEnvironmentVariable(&self, packageName: &str, key: &str, value: &str) -> Result<(), String> {
        self.envPreferences()
            .setEnv(packageName, key, value)
    }

    /// Removes one stored environment variable.
    #[allow(non_snake_case)]
    fn removeEnvironmentVariable(&self, packageName: &str, key: &str) -> Result<(), String> {
        self.envPreferences()
            .removeEnv(packageName, key)
    }

    /// Returns built-in and internal tool prompt categories.
    #[allow(non_snake_case)]
    fn buildBuiltinAndInternalCategories(
        &self,
        useEnglish: bool,
        hostEnvironment: &HostEnvironmentDescriptor,
    ) -> Vec<SystemToolPromptCategory> {
        let categories = if useEnglish {
            ProviderToolPrompts::SystemToolPrompts::getAllCategoriesEnForHost(
                false,
                false,
                false,
                false,
                false,
                false,
                &[],
                hostEnvironment,
            )
        } else {
            ProviderToolPrompts::SystemToolPrompts::getAllCategoriesCnForHost(
                false,
                false,
                false,
                false,
                false,
                false,
                &[],
                hostEnvironment,
            )
        };
        categories
            .into_iter()
            .map(providerCategoryToModel)
            .collect()
    }

    /// Returns built-in package assets owned by the runtime.
    #[allow(non_snake_case)]
    fn builtinPluginAssets(&self) -> &'static [RuntimePluginAsset] {
        BUILTIN_PLUGIN_ASSETS
    }

    /// Returns bundled external package assets owned by the runtime.
    #[allow(non_snake_case)]
    fn bundledExternalPluginAssets(&self) -> &'static [RuntimePluginAsset] {
        BUNDLED_EXTERNAL_PLUGIN_ASSETS
    }

    /// Returns built-in skills that are installed without enabling AI visibility.
    #[allow(non_snake_case)]
    fn builtinSkillNames(&self) -> &'static [&'static str] {
        BUILTIN_SKILL_NAMES
    }

    /// Returns bundled skill assets owned by the runtime.
    #[allow(non_snake_case)]
    fn bundledExternalSkillAssets(&self) -> &'static [RuntimeBundledExternalSkillAsset] {
        runtimeBundledExternalSkillAssets()
    }

    /// Returns whether a skill is visible to AI package activation.
    #[allow(non_snake_case)]
    fn isSkillVisibleToAi(&self, skillName: &str) -> bool {
        SkillVisibilityPreferences::withStorage(self.hostManager.runtimeStorageHost.clone().expect("Skill visibility requires runtime storage")).isSkillVisibleToAi(skillName)
    }

    /// Updates AI visibility for a skill package.
    #[allow(non_snake_case)]
    fn setSkillVisibleToAi(&self, skillName: &str, visible: bool) -> Result<(), String> {
        SkillVisibilityPreferences::withStorage(self.hostManager.runtimeStorageHost.clone().expect("Skill visibility requires runtime storage"))
            .setSkillVisibleToAi(skillName, visible)
            .map_err(|error| error.to_string())
    }

    /// Generates an MCP description through the functional-model capability without a conversation profile.
    #[allow(non_snake_case)]
    fn generateMcpPluginDescription<'a>(
        &'a self,
        pluginName: &'a str,
        toolDescriptions: &'a [String],
    ) -> ToolRuntimeSupportFuture<'a, Result<String, String>> {
        Box::pin(async move {
            let output = self
                .callChatModel(RuntimeChatCallRequest {
                    snapshots: None,
                    functionType: FunctionType::CHAT,
                    turns: vec![
                        PromptTurn { parts: Vec::new(),
                            kind: PromptTurnKind::SYSTEM,
                            content: FunctionalPrompts::packageDescriptionSystemPrompt(true)
                                .to_string(),
                            tool_name: None,
                            metadata: HashMap::new(),
                        },
                        PromptTurn { parts: Vec::new(),
                            kind: PromptTurnKind::USER,
                            content: FunctionalPrompts::packageDescriptionUserPrompt(
                                pluginName,
                                &toolDescriptions.join("\n"),
                                true,
                            ),
                            tool_name: None,
                            metadata: HashMap::new(),
                        },
                    ],
                    recordTokenUsage: true,
                    enableThinking: false,
                })
                .await?;
            if output.trim().is_empty() {
                return Err("MCP description generation returned no content".to_string());
            }
            Ok(output.trim().to_string())
        })
    }

    /// Starts parent-owned chat services.
    #[allow(non_snake_case)]
    fn startChatServices(&self) -> Result<(), String> {
        let mut holder = self
            .chatRuntimeHolder
            .try_lock()
            .map_err(|_| "Chat runtime holder is busy".to_string())?;
        holder.getCore(ChatRuntimeSlot::MAIN);
        holder.getCore(ChatRuntimeSlot::FLOATING);
        holder.observeStats();
        Ok(())
    }

    /// Stops parent-owned chat services.
    #[allow(non_snake_case)]
    fn stopChatServices(&self) -> Result<(), String> {
        let mut holder = self
            .chatRuntimeHolder
            .try_lock()
            .map_err(|_| "Chat runtime holder is busy".to_string())?;
        holder.clearCores();
        Ok(())
    }

    fn chatAgentStatus(&self, chatId: &str) -> Result<operit_plugin_sdk::js_sdk::results::AgentStatusResultData, String> {
        self.chatProcessingState.get()
            .ok_or_else(|| "Tool runtime chat processing state is not bound".to_string())?
            .agentStatus(chatId)
    }

    /// Switches the main chat only after its registered configuration owner has resolved the actual binding.
    #[allow(non_snake_case)]
    fn switchMainChat<'a>(
        &'a self,
        chatId: &'a str,
    ) -> ToolRuntimeSupportFuture<'a, Result<(), String>> {
        Box::pin(async move {
            let pending = {
                let mut holder = operit_host_api::tracked_lock!("chatRuntimeHolder", self.chatRuntimeHolder);
                holder
                    .getCore(ChatRuntimeSlot::MAIN)
                    .switchChat(chatId.to_string())
            };
            pending.await?;
            operit_host_api::tracked_lock!("chatRuntimeHolder", self.chatRuntimeHolder).observeStats();
            Ok(())
        })
    }

    /// Creates a workspace conversation through its explicit source and creation-hook input.
    #[allow(non_snake_case)]
    fn createChatRuntime<'a>(
        &'a self,
        setAsCurrentChat: bool,
        sourceChatId: Option<String>,
        parentChatId: Option<String>,
        input: Option<serde_json::Value>,
    ) -> ToolRuntimeSupportFuture<'a, Result<String, String>> {
        Box::pin(async move {
            // Creating an unopened conversation only needs the shared record manager
            // and publication flows. Do not reserve every chat runtime while plugins run.
            if !setAsCurrentChat {
                let (mut history, service) = {
                    let mut holder = operit_host_api::tracked_lock!("chatRuntimeHolder", self.chatRuntimeHolder);
                    let core = holder.getCore(ChatRuntimeSlot::MAIN);
                    let service = core.enhancedAiService.clone()
                        .ok_or_else(|| "Chat creation requires an initialized AI runtime".to_string())?;
                    (core.chatHistoryDelegate.clone_for_core(), service)
                };
                return history
                    .createNewChat(
                        &service,
                        false,
                        sourceChatId,
                        parentChatId,
                        None,
                        input,
                    )
                    .await;
            }
            let pending = {
                let mut holder = operit_host_api::tracked_lock!("chatRuntimeHolder", self.chatRuntimeHolder);
                holder
                    .getCore(ChatRuntimeSlot::MAIN)
                    .createNewChat(setAsCurrentChat, sourceChatId, parentChatId, None, input)
            };
            let chatId = pending.await?;
            operit_host_api::tracked_lock!("chatRuntimeHolder", self.chatRuntimeHolder).observeStats();
            Ok(chatId)
        })
    }

    fn listScheduledChatMessages<'a>(&'a self, owner: &'a str)
        -> futures_util::future::BoxFuture<'a, Result<operit_plugin_sdk::js_sdk::results::ChatScheduledMessagesResultData, String>> {
        Box::pin(self.preparedChatDelivery.list(&self.hostManager, owner))
    }
    fn setScheduledChatForeground(&self, foreground: bool) { self.preparedChatDelivery.setForeground(foreground); }
    fn deliverPreparedChatMessage<'a>(&'a self, request: operit_plugin_sdk::js_sdk::chat::ChatPreparedMessageRequest)
        -> futures_util::future::BoxFuture<'a, Result<operit_plugin_sdk::js_sdk::results::ChatPreparedDeliveryResultData, String>> {
        Box::pin(crate::services::PreparedChatDeliveryService::PreparedChatDeliveryService::deliver(
            &self.hostManager, &self.chatRuntimeHolder, request))
    }
    fn scheduleChatMessage<'a>(&'a self, owner: &'a str, request: operit_plugin_sdk::js_sdk::chat::ChatScheduledMessageRequest)
        -> futures_util::future::BoxFuture<'a, Result<operit_plugin_sdk::js_sdk::results::ChatScheduleMessageResultData, String>> {
        Box::pin(async move {
            let service = match &request.generation {
                Some(_) => {
                    let bindings = self.runtimeBindings()?.clone();
                    Some(EnhancedAIService::new(bindings.toolHandler, bindings.providerRuntimeContext))
                }
                None => None,
            };
            self.preparedChatDelivery.schedule(&self.hostManager, self.runtimeChatHistoryManager()?, owner, request, &self.chatRuntimeHolder, service).await
        })
    }
    fn cancelScheduledChatMessage<'a>(&'a self, owner: &'a str, id: String)
        -> futures_util::future::BoxFuture<'a, Result<operit_plugin_sdk::js_sdk::results::ChatCancelScheduledMessageResultData, String>> {
        Box::pin(self.preparedChatDelivery.cancel(&self.hostManager, owner, id))
    }

    /// Reads one owner's extension directly from the canonical record without acquiring a chat holder lock.
    fn readChatExtension(
        &self,
        owner: &str,
        target: &operit_plugin_sdk::js_sdk::chat::ChatExtensionTarget,
    ) -> Result<Option<operit_plugin_sdk::js_sdk::core::JsonObject>, String> {
        let target = canonicalExtensionTarget(target)?;
        let value = self
            .runtimeChatHistoryManager()?
            .readPluginExtension(owner, &target)
            .map_err(|error| error.to_string())?;
        value
            .map(|value| match value {
                serde_json::Value::Object(fields) => Ok(fields.into_iter().collect()),
                _ => Err("Stored chat extension must be a JSON object".to_string()),
            })
            .transpose()
    }

    /// Replaces only one owner namespace through the record transaction and its execution guard.
    fn writeChatExtension(
        &self,
        owner: &str,
        target: &operit_plugin_sdk::js_sdk::chat::ChatExtensionTarget,
        value: operit_plugin_sdk::js_sdk::core::JsonObject,
    ) -> Result<operit_plugin_sdk::js_sdk::core::JsonObject, String> {
        let target = canonicalExtensionTarget(target)?;
        let persistedValue = serde_json::Value::Object(
            value
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        );
        self.runtimeChatHistoryManager()?
            .writePluginExtension(owner, &target, persistedValue)
            .map_err(|error| error.to_string())?;
        Ok(value)
    }

    /// Deletes only one owner namespace through the record transaction and its execution guard.
    fn deleteChatExtension(
        &self,
        owner: &str,
        target: &operit_plugin_sdk::js_sdk::chat::ChatExtensionTarget,
    ) -> Result<bool, String> {
        let target = canonicalExtensionTarget(target)?;
        self.runtimeChatHistoryManager()?
            .deletePluginExtension(owner, &target)
            .map_err(|error| error.to_string())
    }

    /// Admits exactly one authenticated send and owns its generation, finalized receipt and cleanup.
    fn openPluginChatMessage(
        &self, owner: &str, request: operit_plugin_sdk::js_sdk::chat::ChatSendRequest, observeParts: bool,
    ) -> Result<operit_plugin_sdk::js_sdk::JsAsyncIterable<operit_plugin_sdk::js_sdk::chat::ChatSendEvent>, String> {
        use operit_plugin_sdk::js_sdk::chat::ChatSendRequest;
        use crate::services::core::ChatSendStream::ChatSendObservation;
        let chatId = match &request { ChatSendRequest::Submit { chatId, .. } | ChatSendRequest::Continue { chatId, .. } => chatId.clone() };
        let (observation, iterator) = ChatSendObservation::create(chatId);
        let admitted = self.chatTurnTransport
            .admit(owner, request, self.runtimeChatHistoryManager()?, if observeParts { Some(observation.clone()) } else { None })?;
        let executionId = admitted.handle.executionId.clone();
        let owner = owner.to_string();
        let taskOwner = owner.clone();
        let holder = self.chatRuntimeHolder.clone();
        let transport = self.chatTurnTransport.clone();
        let schedule = operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeAsyncTask("native-chat-send", Box::new(move || Box::pin(async move {
                // Keep native lease cleanup armed even when finalization returns an actual error.
                let _executionGuard = admitted.lease.requestGuard();
                let result = runAdmittedChatTurn(holder.clone(), &admitted).await;
                let captured = {
                    let mut runtime = operit_host_api::tracked_lock!("chatRuntimeHolder", holder);
                    runtime.getCore(admitted.slot.clone()).messageProcessingDelegate
                        .nativeCommittedTurnReceipt(&admitted.handle.chatId, &admitted.handle.executionId)
                };
                let (result, captured) = match captured {
                    Ok(captured) => (result, captured),
                    Err(capture) => (Err(match result { Ok(_) => capture,
                        Err(error) => format!("{error}; native commit receipt capture failed: {capture}") }), None),
                };
                let finalized = finalizeAdmittedChatSend(&taskOwner, holder, transport, &admitted, result, captured).await;
                if let Err(error) = &finalized { operit_util::AppLogger::AppLogger::e("NativeChatSend", error); }
                observation.finish(finalized);
            })));
        if let Err(error) = schedule {
            let message = format!("Native chat send scheduling failed: {error}");
            self.chatTurnTransport
                .rejectScheduling(&owner, &executionId, message.clone())?;
            return Err(message);
        }
        Ok(iterator)
    }

    /// Captures exact ownership synchronously so queued cancellation cannot target a later execution.
    fn requestPluginChatCancellation(
        &self, owner: &str, chatId: &str,
    ) -> Result<operit_plugin_sdk::js_sdk::chat::ChatCancelResult, String> {
        use operit_plugin_sdk::js_sdk::chat::ChatCancelResult;
        let captured = self.chatTurnTransport.cancelOwnedActiveExecution(owner, chatId)?;
        let Some((executionId, capturedChatId, slot)) = captured else {
            return Ok(ChatCancelResult { chatId: chatId.to_string(), cancelRequested: false });
        };
        let holder = self.chatRuntimeHolder.clone();
        operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeAsyncTask("native-chat-cancel", Box::new(move || Box::pin(async move {
                let pending = {
                    let mut runtime = operit_host_api::tracked_lock!("chatRuntimeHolder", holder);
                    runtime.getCore(slot).cancelNativeChatExecution(&capturedChatId, &executionId)
                };
                if let Err(error) = pending.await {
                    operit_util::AppLogger::AppLogger::e("NativeChatCancel", &error);
                }
                operit_host_api::tracked_lock!("chatRuntimeHolder", holder).observeStats();
            }))).map_err(|error| format!("Native chat cancellation scheduling failed: {error}"))?;
        Ok(ChatCancelResult { chatId: chatId.to_string(), cancelRequested: true })
    }

    /// Invokes authoritative submit hooks outside Holder and awaits only the originating turn's actual commit receipt.
    #[allow(non_snake_case)]
    fn sendChatMessage<'a>(
        &'a self, mut request: RuntimeChatSendRequest,
    ) -> ToolRuntimeSupportFuture<'a, Result<operit_plugin_sdk::js_sdk::results::MessageSendResultData, String>> {
        Box::pin(async move {
            use crate::plugins::toolpkg::ToolPkgChatInputHookBridge::{ToolPkgChatInputHookBridge, CHAT_INPUT_EVENT_SUBMITTED,
                CHAT_INPUT_SUBMIT_ACTION_BLOCK, CHAT_INPUT_SUBMIT_ACTION_CONSUME, CHAT_INPUT_SUBMIT_ACTION_ALLOW, CHAT_INPUT_SUBMIT_ACTION_REPLACE};
            use operit_plugin_sdk::js_sdk::results::{JsOptional, MessageSendOutcome, MessageSendResultData};
            let slot = runtimeChatSlotToRuntimeSlot(request.slot);
            let (mut context, chatInputHandler) = {
                let mut holder = operit_host_api::tracked_lock!("chatRuntimeHolder", self.chatRuntimeHolder);
                let core = holder.getCore(slot.clone());
                let chatId = match request.chatId.clone() {
                    Some(chatId) => chatId,
                    None => core.chatHistoryDelegate.currentChatIdFlow.value()
                        .ok_or_else(|| "Chat send has no selected conversation".to_string())?,
                };
                let chatInputHandler = core.toolPkgHandlerForPluginHooks()?;
                let context = core.prepareChatInputSubmit(chatId, request.message.clone(), request.attachments.clone(), request.replyToMessageTimestamp)?;
                (context, chatInputHandler)
            };
            context.source = "Tool".to_string();
            context.notifyReply = request.turnOptions.notifyReply != Some(false);
            request.chatId = Some(context.chatId.clone());
            if request.turnOptions.continuation.is_none() {
                if let Some(decision) = ToolPkgChatInputHookBridge::dispatchRegisteredChatInputHooks(&chatInputHandler, context.clone()).await? {
                    match decision.action.as_str() {
                        CHAT_INPUT_SUBMIT_ACTION_BLOCK | CHAT_INPUT_SUBMIT_ACTION_CONSUME => {
                            let outcome = if decision.action == CHAT_INPUT_SUBMIT_ACTION_CONSUME {
                                MessageSendOutcome::Consumed { metadata: decision.metadata.into_iter().collect() }
                            } else { MessageSendOutcome::Blocked { message: decision.message } };
                            return Ok(MessageSendResultData { chatId: context.chatId, message: request.message,
                                aiResponse: JsOptional::Null, receivedAt: JsOptional::Null,
                                sentAt: operit_host_api::TimeUtils::currentTimeMillis(), outcome });
                        }
                        CHAT_INPUT_SUBMIT_ACTION_ALLOW | CHAT_INPUT_SUBMIT_ACTION_REPLACE => {
                            if let Some(text) = decision.text { request.message = text; }
                        }
                        _ => return Err("Chat input returned an unvalidated submit action".to_string()),
                    }
                }
                context.eventName = CHAT_INPUT_EVENT_SUBMITTED.to_string();
                context.text = request.message.clone();
                context.selectionStart = context.text.chars().count() as i32;
                context.selectionEnd = context.selectionStart;
                ToolPkgChatInputHookBridge::dispatchRegisteredChatInputHooks(&chatInputHandler, context.clone()).await?;
            }
            // Only this native, successfully awaited dispatch may mark the submit as handled.
            request.turnOptions.chatInputSubmitRequestedHandled = true;
            request.turnOptions.chatInputSubmittedHandled = true;
            let pending = {
                let mut holder = operit_host_api::tracked_lock!("chatRuntimeHolder", self.chatRuntimeHolder);
                let core = holder.getCore(slot.clone());
                let reply = request.replyToMessageTimestamp.map(|timestamp| core.chatHistoryDelegate.chatHistoryManager
                    .loadChatMessageVariant(&context.chatId, timestamp, 0).map_err(|error| error.to_string())).transpose()?;
                core.startUserMessage(PromptFunctionType::CHAT, request.participantId,
                    Some(context.chatId), request.message, request.proxySenderName, None, None,
                    request.attachments, reply, request.turnOptions, None)
            };
            let submission = pending.await?;
            operit_host_api::tracked_lock!("chatRuntimeHolder", self.chatRuntimeHolder).observeStats();
            submission.wait().await
        })
    }

    /// Calls the configured functional model directly and keeps the request outside chat history.
    #[allow(non_snake_case)]
    fn callChatModel<'a>(
        &'a self,
        request: RuntimeChatCallRequest,
    ) -> ToolRuntimeSupportFuture<'a, Result<String, String>> {
        Box::pin(async move { self.prepareFunctionalModel(request, None)().await.map(|(_, text)| text) })
    }
}

impl RuntimeToolSupport {
    pub(super) fn call_model(&self, request: RuntimeChatCallRequest, notify: bool)
        -> ToolRuntimeSupportFuture<'_, Result<String, String>> {
        let prepare = self.prepareModelCall(request, None, notify);
        Box::pin(async move { prepare().await.map(|(_, text)| text) })
    }

    pub(super) fn raw_routes(&self) -> Result<RuntimeCoreNodeRouteState, String> {
        let runtime = self
            .coreNodeToolRuntime
            .load_full()
            .ok_or_else(|| "CoreNode routing is not initialized".to_string())?;
        runtime.coreNodeRouteState()
    }

    /// Captures the originating chat before creating the local provider future on its executor.
    fn prepareFunctionalModel(
        &self,
        request: RuntimeChatCallRequest,
        sampling: Option<mcp_inputs::SamplingOptions>,
    ) -> impl FnOnce() -> ToolRuntimeSupportFuture<'static, Result<(String, String), String>> + Send + 'static {
        self.prepareModelCall(request, sampling, true)
    }

    fn prepareModelCall(
        &self, request: RuntimeChatCallRequest, sampling: Option<mcp_inputs::SamplingOptions>, notify: bool,
    ) -> impl FnOnce() -> ToolRuntimeSupportFuture<'static, Result<(String, String), String>> + Send + 'static {
        let chatId = operit_tools::ToolExecutionManager::ToolExecutionManager::currentToolRuntimeContext()
            .and_then(|context| context.callerChatId);
        let bindings = self.runtimeBindings().cloned();
        let hostManager = self.hostManager.clone();
        let chatRuntimeHolder = self.chatRuntimeHolder.clone();
        move || Box::pin(async move {
            let modelErrors = if notify { Some(operit_host_api::tracked_lock!("chatRuntimeHolder", chatRuntimeHolder)
                .getCore(ChatRuntimeSlot::MAIN).messageProcessingDelegate.toastEventFlow.clone()) } else { None };
            let providerErrors = modelErrors.clone();
            let bindings = bindings?;
            let mut service =
                EnhancedAIService::new(bindings.toolHandler, bindings.providerRuntimeContext);
            let (modelConfig, mut modelParameters, aiService) = service
                .multi_service_manager
                .getServiceBundleForFunction(request.functionType.clone())
                .map_err(|error| error.to_string())?;
            if let Some(options) = &sampling {
                options.approve(
                    &hostManager.ownerInteractionScope,
                    &modelConfig,
                    &mut modelParameters,
                    &request.turns,
                ).await?;
            }
            let providerModel = {
                let provider = aiService.lock().await;
                provider.provider_model()
            };
            let startedAtMs = operit_host_api::TimeUtils::currentTimeMillis();
            // Snapshots control delivery to the caller, independently of provider streaming.
            let stream = true;
            let mut firstOutputAtMs = None::<i64>;
            let mut response = {
                let mut provider = aiService.lock().await;
                provider
                    .send_message(SendMessageRequest {
                        chat_history: request.turns,
                        model_parameters: modelParameters,
                        thinking: RequestThinking::for_model(
                            &modelConfig.thinking,
                            modelConfig.thinkingLevel,
                            request.enableThinking,
                        ),
                        stream,
                        available_tools: Vec::new(),
                        preserve_think_in_history: true,
                        enable_retry: false,
                        on_non_fatal_error: Some(Arc::new(move |error| {
                            if let Some(events) = &providerErrors { events.set_value(Some(error.to_string())); }
                        })),
                        on_tool_invocation: None,
                    })
                    .await
                    .map_err(|error| {
                        let message = error.to_string();
                        if let Some(events) = &modelErrors { events.set_value(Some(message.clone())); }
                        message
                    })?
            };
            let mut state = operit_model::AiResponseStream::AiResponseState::default();
            let mut eventError = None;
            response.collect(&mut |event| {
                if event.has_model_output() && firstOutputAtMs.is_none() { firstOutputAtMs = Some(operit_host_api::TimeUtils::currentTimeMillis()); }
                if eventError.is_some() { return; }
                eventError = state.apply(&event).err();
                if let Some(snapshots) = &request.snapshots {
                    if eventError.is_some() { return; }
                    let text: String = state.parts().iter()
                        .filter(|part| part.kind == operit_model::MessagePart::MessagePartKind::Markdown)
                        .map(|part| part.content.as_str()).collect();
                    if snapshots.borrow().as_ref() != Ok(&text) {
                        let _ = snapshots.send_replace(Ok(text));
                    }
                }
            }).await;
            if let Some(error) = eventError { return Err(error); }
            let output = if sampling.is_some() {
                operit_model::MessagePartCodec::MessagePartCodec::visibleText(state.parts())
            } else {
                operit_model::MessagePartCodec::MessagePartCodec::assistantMarkup(state.parts())
            };
            ensure_response_completed(response.as_ref()).map_err(|error| {
                let message = error.to_string();
                if let Some(events) = &modelErrors { events.set_value(Some(message.clone())); }
                message
            })?;
            let completedAtMs = operit_host_api::TimeUtils::currentTimeMillis();
            if request.recordTokenUsage {
                let (inputTokens, cachedInputTokens, cacheWriteTokens, reasoningTokens, outputTokens, reportedUsage) = {
                    let provider = aiService.lock().await;
                    (
                        provider.input_token_count(),
                        provider.cached_input_token_count(),
                        provider.cache_write_input_token_count(),
                        provider.reasoning_token_count(),
                        provider.output_token_count(),
                        provider.reported_token_usage(),
                    )
                };
                if let Some(reported) = &reportedUsage {
                    service.provider_runtime_context.support().updateTokensForProviderModel(
                        &providerModel,
                        reported.totalInputTokens.unwrap_or(0),
                        reported.billed_output_tokens().unwrap_or(0),
                        reported.cachedInputTokens.unwrap_or(0),
                    ).map_err(|error| error.to_string())?;
                }
                let totalDurationMs = (completedAtMs - startedAtMs).max(0);
                let waitDurationMs = firstOutputAtMs
                    .map(|first| (first - startedAtMs).max(0))
                    .unwrap_or(totalDurationMs);
                let outputDurationMs = firstOutputAtMs
                    .map(|first| (completedAtMs - first).max(0))
                    .unwrap_or(0);
                let effectivePricing = operit_model::ProviderQuota::resolve_effective_model_pricing_now(
                    &modelConfig,
                );
                let (estimatedCost, currency) = match effectivePricing.as_ref().and_then(|pricing| {
                    reportedUsage.as_ref().and_then(|usage| usage.estimated_cost(pricing))
                        .map(|cost| (cost, operit_model::ProviderQuota::pricing_currency_code(&pricing.currency).to_string()))
                }) {
                    Some(cost) => cost,
                    None => (0.0, String::new()),
                };
                operit_store::repository::UsageStatisticsStore::UsageStatisticsStore::new(hostManager.runtimeStorageHost.clone().ok_or("Runtime storage is unavailable")?, hostManager.runtimeSqliteHost.clone().ok_or("Runtime SQLite is unavailable")?)
                    .recordProviderModelRequestDetailed(
                        operit_store::repository::UsageStatisticsStore::UsageRequestCapture {
                            reportedUsage,
                            providerModel,
                            functionType: request.functionType,
                            source: operit_store::repository::UsageStatisticsStore::UsageRequestSource::CHAT_RESPONSE,
                            chatId,
                            inputTokens,
                            outputTokens,
                            cachedInputTokens,
                            cacheWriteTokens,
                            reasoningTokens,
                            waitDurationMs,
                            outputDurationMs,
                            totalDurationMs,
                            status: operit_model::ProviderQuota::UsageRequestStatus::COMPLETED,
                            originNodeId: String::new(),
                            providerId: modelConfig.providerId.clone(),
                            keyId: String::new(),
                            keyFingerprint: operit_model::ProviderQuota::mask_api_key_fingerprint(
                                &modelConfig.apiKey,
                            ),
                            estimatedCost,
                            currency,
                            stream,
                        },
                    )
                    .map_err(|error| error.to_string())?;
            }
            Ok((modelConfig.modelId, output))
        })
    }

}

/// Finalizes only the originating native records and always attempts the canonical lease release.
async fn finalizeAdmittedChatSend(
    owner: &str, holder: Arc<AsyncMutex<ChatRuntimeHolder>>, transport: SharedChatTurnTransport,
    admitted: &AdmittedChatTurn, result: Result<operit_plugin_sdk::js_sdk::results::MessageSendResultData, String>,
    captured: Option<operit_plugin_sdk::js_sdk::results::MessageSendResultData>,
) -> Result<operit_plugin_sdk::js_sdk::results::MessageSendResultData, String> {
    use operit_plugin_sdk::js_sdk::results::MessageSendOutcome;
    let prepared = transport.settleAndPrepareFinish(
        owner, &admitted.handle.executionId, &admitted.handle.sequenceId, result.clone(), captured,
    )?;
    let (slot, notifyReply, receipt) = prepared;
    let publication = if matches!(&result, Ok(value) if matches!(value.outcome, MessageSendOutcome::Blocked { .. } | MessageSendOutcome::Consumed { .. })) {
        Ok(())
    } else {
        let mut runtime = operit_host_api::tracked_lock!("chatRuntimeHolder", holder);
        let publication = runtime.getCore(slot).finishNativeChatSequence(&receipt, notifyReply, matches!(admitted.work, AdmittedChatTurnWork::Submit { .. }));
        runtime.observeStats();
        publication
    };
    let release = transport
        .completeFinish(owner, &admitted.handle.sequenceId);
    let cleanup = match (publication, release) {
        (Ok(()), Ok(())) => Ok(()),
        (Err(error), Ok(())) | (Ok(()), Err(error)) => Err(error),
        (Err(publication), Err(release)) => Err(format!("Chat finalization failed: {publication}; chat lease release failed: {release}")),
    };
    match (result, cleanup) {
        (Ok(result), Ok(())) => {
            if let Some(participantId) = admitted.work.summaryParticipantAfter(&result.outcome) {
                let (mut coordinator, mut service) = {
                    let mut runtime = operit_host_api::tracked_lock!("chatRuntimeHolder", holder);
                    let core = runtime.getCore(admitted.slot.clone());
                    let service = core.enhancedAiService.as_ref()
                        .ok_or("Completed chat execution has no enhanced AI service")?.clone();
                    let coordinator = crate::services::core::MessageCoordinationDelegate::MessageCoordinationDelegate::forBackgroundWork(
                        core.chatHistoryDelegate.clone_for_core(), core.messageProcessingDelegate.clone_for_core(),
                    );
                    (coordinator, service)
                };
                coordinator.checkSummaryAfterReply(&mut service, admitted.handle.chatId.clone(), participantId.to_string()).await;
            }
            Ok(result)
        },
        (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
        (Err(error), Err(cleanup)) => Err(format!("{error}; chat cleanup failed: {cleanup}")),
    }
}

/// Executes an admitted native turn through the same real pipeline while keeping hooks and terminal waits outside Holder.
async fn runAdmittedChatTurn(
    holder: Arc<AsyncMutex<ChatRuntimeHolder>>, admitted: &AdmittedChatTurn,
) -> Result<operit_plugin_sdk::js_sdk::results::MessageSendResultData, String> {
    use operit_plugin_sdk::js_sdk::chat::ChatInitialTurn;
    use operit_plugin_sdk::js_sdk::results::{JsOptional, MessageSendOutcome, MessageSendResultData};
    use operit_model::ChatTurnOptions::{ChatTurnContinuation, ChatTurnOptions};
    use crate::plugins::toolpkg::ToolPkgChatInputHookBridge::{
        ToolPkgChatInputHookBridge, CHAT_INPUT_EVENT_SUBMITTED, CHAT_INPUT_SUBMIT_ACTION_ALLOW,
        CHAT_INPUT_SUBMIT_ACTION_REPLACE, CHAT_INPUT_SUBMIT_ACTION_BLOCK, CHAT_INPUT_SUBMIT_ACTION_CONSUME,
    };
    if admitted.isCancelled() { return Ok(cancelledBeforeNativeTurn(admitted)); }
    let chatId = &admitted.handle.chatId;
    let (participantId, message, attachments, replyTimestamp, continuation, hideUserMessage, workParentChatId) = match &admitted.work {
        AdmittedChatTurnWork::Submit { input, turn } => {
            let attachments = input.attachments.iter().map(|attachment| operit_model::AttachmentInfo::AttachmentInfo {
                vfsPath: attachment.vfsPath.as_value().cloned(),
                filePath: attachment.filePath.clone(), nodeId: attachment.nodeId.as_value().cloned(), fileName: attachment.fileName.clone(),
                mimeType: attachment.mimeType.clone(), fileSize: attachment.fileSize, content: attachment.content.clone(),
            }).collect::<Vec<_>>();
            let (mut context, sequenceHandler) = {
                let mut runtime = operit_host_api::tracked_lock!("chatRuntimeHolder", holder);
                let core = runtime.getCore(admitted.slot.clone());
                let sequenceHandler = core.toolPkgHandlerForPluginHooks()?;
                let context = core.prepareChatInputSubmit(
                    chatId.clone(), input.text.clone(), attachments.clone(), input.replyToMessageTimestamp.as_value().copied())?;
                (context, sequenceHandler)
            };
            // The actual API origin is explicit; registered plugins decide their own recursive input policy.
            context.source = "Sequence".to_string();
            context.notifyReply = admitted.notifyReply;
            let mut text = input.text.clone();
            if let Some(decision) = ToolPkgChatInputHookBridge::dispatchRegisteredChatInputHooks(&sequenceHandler, context.clone()).await? {
                match decision.action.as_str() {
                    CHAT_INPUT_SUBMIT_ACTION_BLOCK | CHAT_INPUT_SUBMIT_ACTION_CONSUME => {
                        let outcome = if decision.action == CHAT_INPUT_SUBMIT_ACTION_CONSUME {
                            MessageSendOutcome::Consumed { metadata: decision.metadata.into_iter().collect() }
                        } else { MessageSendOutcome::Blocked { message: decision.message } };
                        return Ok(MessageSendResultData { chatId: chatId.clone(), message: text,
                            aiResponse: JsOptional::Null, receivedAt: JsOptional::Null,
                            sentAt: operit_host_api::TimeUtils::currentTimeMillis(), outcome });
                    }
                    CHAT_INPUT_SUBMIT_ACTION_ALLOW | CHAT_INPUT_SUBMIT_ACTION_REPLACE => {
                        if let Some(replacement) = decision.text { text = replacement; }
                    }
                    _ => return Err("Native turn input returned an unvalidated submit action".to_string()),
                }
            }
            context.eventName = CHAT_INPUT_EVENT_SUBMITTED.to_string();
            context.text = text.clone();
            context.selectionStart = context.text.chars().count() as i32;
            context.selectionEnd = context.selectionStart;
            ToolPkgChatInputHookBridge::dispatchRegisteredChatInputHooks(&sequenceHandler, context).await?;
            if admitted.isCancelled() { return Ok(cancelledBeforeNativeTurn(admitted)); }
            match turn {
                ChatInitialTurn::RecordOnly => {
                    let mut runtime = operit_host_api::tracked_lock!("chatRuntimeHolder", holder);
                    if admitted.isCancelled() { return Ok(cancelledBeforeNativeTurn(admitted)); }
                    let result = runtime.getCore(admitted.slot.clone()).recordOnlySequenceInput(chatId, &text,
                        &attachments, input.replyToMessageTimestamp.as_value().copied(), &admitted.lease);
                    runtime.observeStats();
                    return result;
                }
                ChatInitialTurn::Execute { participantId, hideUserMessage, workParentChatId } => (participantId.clone(), text, attachments, input.replyToMessageTimestamp.as_value().copied(), None, *hideUserMessage == Some(true), workParentChatId.clone()),
            }
        }
        AdmittedChatTurnWork::Continue { userMessageTimestamp, participantId, .. } =>
            (Some(participantId.clone()), String::new(), Vec::new(), None, Some(ChatTurnContinuation { userMessageTimestamp: *userMessageTimestamp }), false, None),
    };
    let submission = {
        let mut runtime = operit_host_api::tracked_lock!("chatRuntimeHolder", holder);
        if admitted.isCancelled() { return Ok(cancelledBeforeNativeTurn(admitted)); }
        let core = runtime.getCore(admitted.slot.clone());
        let reply = replyTimestamp.map(|timestamp| core.chatHistoryDelegate.chatHistoryManager
            .loadChatMessageVariant(chatId, timestamp, 0).map_err(|error| error.to_string())).transpose()?;
        let options = ChatTurnOptions {
            continuation, nativeExecutionId: Some(admitted.handle.executionId.clone()), outputObserver: admitted.outputObserver.clone(), deferSequenceCompletion: true,
            deferSummary: matches!(admitted.work, AdmittedChatTurnWork::Continue { .. }),
            chatInputSubmitRequestedHandled: true, chatInputSubmittedHandled: true,
            notifyReply: Some(false), hideUserMessage, workParentChatId, ..ChatTurnOptions::default()
        };
        core.startUserMessage(PromptFunctionType::CHAT, participantId, Some(chatId.clone()),
            message, None, None, None, attachments, reply, options, Some(admitted.lease.clone()))
    };
    let submission = submission.await?;
    let cancellation = {
        let mut runtime = operit_host_api::tracked_lock!("chatRuntimeHolder", holder);
        let cancellation = admitted.isCancelled().then(|| {
            runtime.getCore(admitted.slot.clone())
                .cancelNativeChatExecution(chatId, &admitted.handle.executionId)
        });
        runtime.observeStats();
        cancellation
    };
    if let Some(cancellation) = cancellation {
        cancellation.await?;
        operit_host_api::tracked_lock!("chatRuntimeHolder", holder).observeStats();
    }
    submission.wait().await
}

/// Reports cancellation before execution with only the existing continuation identity, never a manufactured user row.
fn cancelledBeforeNativeTurn(admitted: &AdmittedChatTurn) -> operit_plugin_sdk::js_sdk::results::MessageSendResultData {
    use operit_plugin_sdk::js_sdk::results::{JsOptional, MessageSendOutcome, MessageSendResultData, MessageSendStatus};
    let (message, outcome) = match &admitted.work {
        AdmittedChatTurnWork::Submit { input, .. } => (input.text.clone(), MessageSendOutcome::NotPersisted { status: MessageSendStatus::Cancelled }),
        AdmittedChatTurnWork::Continue { userMessageTimestamp, .. } => (String::new(), MessageSendOutcome::Committed {
            status: MessageSendStatus::Cancelled, userMessageTimestamp: Some(*userMessageTimestamp), assistant: None,
        }),
    };
    MessageSendResultData { chatId: admitted.handle.chatId.clone(), message, aiResponse: JsOptional::Null,
        receivedAt: JsOptional::Null, sentAt: operit_host_api::TimeUtils::currentTimeMillis(), outcome }
}

/// Converts provider prompt categories into the shared model shape.
fn providerCategoryToModel(
    category: ProviderToolPrompts::SystemToolPromptCategory,
) -> SystemToolPromptCategory {
    SystemToolPromptCategory {
        categoryName: category.category_name,
        categoryHeader: category.category_header,
        tools: category
            .tools
            .into_iter()
            .map(providerToolToModel)
            .collect(),
        categoryFooter: category.category_footer,
    }
}

/// Converts provider tool prompts into the shared model shape.
fn providerToolToModel(tool: ProviderToolPrompts::ToolPrompt) -> ToolPrompt {
    ToolPrompt {
        name: tool.name,
        description: tool.description,
        parameters: tool.parameters,
        parametersStructured: Some(
            tool.parameters_structured
                .into_iter()
                .map(providerParameterToModel)
                .collect(),
        ),
        details: tool.details,
        notes: tool.notes,
    }
}

/// Converts provider parameter schemas into the shared model shape.
fn providerParameterToModel(
    parameter: ProviderToolPrompts::ToolParameterSchema,
) -> ToolParameterSchema {
    ToolParameterSchema {
        name: parameter.name,
        r#type: parameter.value_type,
        description: parameter.description,
        required: parameter.required,
        default: parameter.default,
    }
}

/// Returns a static view of bundled external skill assets.
fn runtimeBundledExternalSkillAssets() -> &'static [RuntimeBundledExternalSkillAsset] {
    static ASSETS: OnceLock<Vec<RuntimeBundledExternalSkillAsset>> = OnceLock::new();
    ASSETS
        .get_or_init(|| {
            BUNDLED_EXTERNAL_SKILL_ASSETS
                .iter()
                .map(|asset| RuntimeBundledExternalSkillAsset {
                    skillName: asset.skill_name,
                    path: asset.path,
                    bytes: asset.bytes,
                })
                .collect()
        })
        .as_slice()
}

/// Converts the validated SDK target explicitly without adding or interpreting an owner namespace.
fn canonicalExtensionTarget(
    target: &operit_plugin_sdk::js_sdk::chat::ChatExtensionTarget,
) -> Result<operit_model::PluginExtensionTarget::PluginExtensionTarget, String> {
    use operit_model::PluginExtensionTarget::PluginExtensionTarget;
    use operit_plugin_sdk::js_sdk::chat::ChatExtensionTarget;
    target.validate()?;
    Ok(match target {
        ChatExtensionTarget::Chat { chatId } => PluginExtensionTarget::Chat {
            chatId: chatId.clone(),
        },
        ChatExtensionTarget::Message {
            chatId,
            messageTimestamp,
            variantIndex,
        } => PluginExtensionTarget::Message {
            chatId: chatId.clone(),
            messageTimestamp: *messageTimestamp,
            variantIndex: *variantIndex,
        },
    })
}

/// Converts a tool runtime slot into the runtime holder slot.
#[allow(non_snake_case)]
fn runtimeChatSlotToRuntimeSlot(slot: RuntimeChatSlot) -> ChatRuntimeSlot {
    match slot {
        RuntimeChatSlot::MAIN => ChatRuntimeSlot::MAIN,
        RuntimeChatSlot::FLOATING => ChatRuntimeSlot::FLOATING,
    }
}

#[cfg(test)]
#[path = "ToolRuntimeSupportService.tests.rs"]
mod tests;
