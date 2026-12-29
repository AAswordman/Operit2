use std::sync::Arc;

use operit_host_api::HostManager::HostManager;
use operit_plugin_sdk::js_sdk::tool_types::BuiltinToolName;
use operit_tools::tools::defaultTool::standard::StandardBluetoothTools::{
    BluetoothToolExecutor, BluetoothToolOperation, StandardBluetoothTools,
};
use operit_tools::tools::defaultTool::standard::StandardBrowserAutomationTools::{
    BrowserAutomationToolExecutor, StandardBrowserAutomationTools,
};
use operit_tools::tools::defaultTool::standard::StandardChatManagerTool::{
    ChatManagerToolExecutor, ChatManagerToolOperation, StandardChatManagerTool, PluginChatToolExecutor, PluginChatToolOperation,
};
use operit_tools::tools::defaultTool::standard::StandardFileSystemTools::{
    FileSystemToolExecutor, FileSystemToolOperation, StandardFileSystemTools,
};
use operit_tools::tools::defaultTool::standard::StandardHttpTools::{
    HttpToolExecutor, HttpToolOperation, StandardHttpTools,
};
use operit_tools::tools::defaultTool::standard::StandardMediaTools::{
    RegisterMediaExecutor, RegisterMediaFromPathExecutor,
};
use operit_tools::tools::defaultTool::standard::StandardMusicTools::{
    MusicToolExecutor, MusicToolOperation, StandardMusicTools,
};
use operit_tools::tools::defaultTool::standard::StandardSystemOperationTools::{
    InstallAppToolExecutor, StandardSystemOperationTools, SystemOperationToolExecutor,
    SystemOperationToolOperation,
};
use operit_tools::tools::defaultTool::standard::StandardTerminalTools::{
    routed_terminal, StandardTerminalTools, TerminalToolExecutor, TerminalToolOperation,
};
use operit_tools::tools::defaultTool::ToolGetter::ToolGetter;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use operit_tools::tools::AIToolHandler::{
    AIToolHandler, AsyncFnToolExecutor, FnToolExecutor, ToolRegistrationVisibility,
};
use operit_tools::tools::ToolResultDataClasses::{
    stringResultData, EnvironmentVariableReadResultData, EnvironmentVariableWriteResultData,
    JsOptional, SleepResultData, ToolResultData,
};
use operit_tools::ConversationMarkupManager::ToolResult;
use operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID;
use operit_tools::ToolExecutionManager::{
    AITool, ToolEffect, ToolExecutionManager, ToolParameter, ToolValidationResult, RegisteredToolExecutor,
    PreparedToolInvocation, SharedToolExecutor, ToolAccessSpec, ToolBoundary, ToolCall,
    ToolInvocationContext,
};

use crate::tools::defaultTool::standard::{
    StandardModelTools::ModelToolExecutor,
    StandardTtsTools::{TtsToolExecutor, TtsToolOperation, SttToolExecutor},
    StandardThemeTools::{ThemeToolExecutor, ThemeToolOperation},
    StandardCatalogTools::CatalogToolExecutor,
    StandardStorageTools::StorageToolExecutor,
};

#[path = "MossPluginInputs.rs"]
pub(crate) mod moss_inputs;

/// Registers every built-in public and internal tool on the handler.
#[allow(non_snake_case)]
pub fn registerAllTools(handler: &mut AIToolHandler, context: &HostManager) {
    registerPublicTools(handler, context);
    registerInternalTools(handler, context);
}

/// Exposes enabled package metadata for this session; invoked tools retain their own access checks.
#[allow(non_snake_case)]
pub(crate) fn registerPackageActivationTool(handler: &mut AIToolHandler) {
    let usePackageManager = handler.getOrCreatePackageManager();
    handler.registerBuiltinTool(
        BuiltinToolName::UsePackage,
        crate::ToolExecutionManager::RegisteredToolExecutor::Asynchronous(Box::new(AsyncFnToolExecutor {
            effect: ToolEffect::READ,
            validate: Arc::new(|_| ToolValidationResult {
                valid: true,
                errorMessage: String::new(),
            }),
            invoke: Arc::new(move |tool, invocationContext| {
                let usePackageManager = usePackageManager.clone();
                let usePackageHandler = invocationContext.host().clone();
                Box::pin(async move {
                    let tool = &tool;
                    let packageName = requiredParameterValue(tool, "package_name");
                    if let Err(error) = RuntimePackageManager::prepareMcpPackage(&usePackageManager, &packageName).await {
                        return toolErrorResult(tool, error);
                    }
                    let (result, selectedPackage) = RuntimePackageManager::edit(&usePackageManager, |guard| {
                        let result = guard.executeUsePackageTool(&tool.name, &packageName);
                        let selectedPackage = if result.success {
                            guard
                                .getEffectivePackageTools(&packageName)
                                .filter(|package| !guard.isToolPkgContainer(&package.name))
                        } else {
                            None
                        };
                        (result, selectedPackage)
                    }).await;
                    if let Some(selectedPackage) = selectedPackage {
                        let mut usePackageHandler = usePackageHandler;
                        usePackageHandler.registerPackageTools(usePackageManager.clone(), selectedPackage);
                    }
                    result
                })
            }),
        })),
        ToolRegistrationVisibility::PUBLIC,
    );
}

/// Parses the documented sleep duration and rejects invalid explicit values.
fn sleepDurationMs(tool: &AITool) -> Result<i32, String> {
    match tool.parameters.iter().find(|parameter| parameter.name == "duration_ms") {
        None => Ok(1000),
        Some(parameter) => parameter.value.parse::<i32>()
            .ok()
            .filter(|duration| *duration >= 0)
            .ok_or_else(|| "duration_ms must be an integer between 0 and 2147483647".to_string()),
    }
}

/// Awaits the caller's Host timer before reporting the measured sleep duration.
async fn executeSleep(tool: &AITool, context: &HostManager) -> ToolResult {
    let durationMs = match sleepDurationMs(tool) {
        Ok(duration) => duration,
        Err(error) => return toolErrorResult(tool, error),
    };
    let Some(scheduler) = context.hostRuntimeTaskSchedulerHost.as_ref() else {
        return toolErrorResult(tool, "HostRuntimeTaskSchedulerHost is required for sleep".to_string());
    };
    let started = match scheduler.monotonicTimeMillis() {
        Ok(time) => time,
        Err(error) => return toolErrorResult(tool, error.to_string()),
    };
    if let Err(error) = scheduler.waitForHostRuntimeDelay(durationMs as u64).await {
        return toolErrorResult(tool, error.to_string());
    }
    let elapsed = match scheduler.monotonicTimeMillis() {
        Ok(time) => time.saturating_sub(started),
        Err(error) => return toolErrorResult(tool, error.to_string()),
    };
    ToolResult {
        toolName: tool.name.clone(),
        success: true,
        result: ToolResultData::SleepResultData(SleepResultData {
            requestedMs: durationMs,
            sleptMs: elapsed.min(i32::MAX as u64) as i32,
        }),
        error: None,
    }
}

/// Registers the public tools with their explicit execution contracts.
#[allow(non_snake_case)]
fn registerPublicTools(handler: &mut AIToolHandler, context: &HostManager) {
    for name in [BuiltinToolName::GenerateImage, BuiltinToolName::GenerateVideo, BuiltinToolName::PreviewMossAvatar] {
        handler.registerBuiltinTool(
            name,
            RegisteredToolExecutor::Shared(Arc::new(crate::tools::MediaGenerationTool::MediaGenerationTool)),
            ToolRegistrationVisibility::INTERNAL,
        );
    }
    handler.registerBuiltinTool(
        BuiltinToolName::MossUserTimes,
        RegisteredToolExecutor::Shared(Arc::new(moss_inputs::UserTimes)),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ManageMossMemory,
        RegisteredToolExecutor::Shared(Arc::new(MossMemoryTool)),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::QueryMossExtension,
        RegisteredToolExecutor::Shared(Arc::new(MossExtensionTool)),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::OperateMossBrowser,
        RegisteredToolExecutor::Shared(Arc::new(crate::tools::MossBrowserTool::MossBrowserTool)),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ManageMossSchedules,
        RegisteredToolExecutor::Shared(Arc::new(MossScheduleTool)),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::MossTaskCheckpoint,
        RegisteredToolExecutor::Shared(Arc::new(MossCheckpointTool)),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(BuiltinToolName::PackageWait,
        RegisteredToolExecutor::Shared(Arc::new(crate::PackageExecution::PackageWaitExecutor)),
        ToolRegistrationVisibility::PUBLIC);
    handler.registerBuiltinTool(BuiltinToolName::CaptureUiFrame, RegisteredToolExecutor::Asynchronous(Box::new(
        crate::tools::defaultTool::standard::StandardUiTools::UiToolExecutor { host: context.uiAutomationHost.clone() }
    )), ToolRegistrationVisibility::INTERNAL);
    for name in [BuiltinToolName::ListWindows, BuiltinToolName::FocusWindow, BuiltinToolName::GetPageInfo, BuiltinToolName::Tap, BuiltinToolName::LongPress,
        BuiltinToolName::ClickElement, BuiltinToolName::SetInputText, BuiltinToolName::PressKey, BuiltinToolName::Scroll, BuiltinToolName::Swipe] {
        handler.registerBuiltinTool(name, RegisteredToolExecutor::Asynchronous(Box::new(
            crate::tools::defaultTool::standard::StandardUiTools::UiToolExecutor { host: context.uiAutomationHost.clone() }
        )),  ToolRegistrationVisibility::PUBLIC);
    }
    let coreNodeRuntimeSupport = handler.runtimeSupport();
    handler.registerBuiltinTool(
        BuiltinToolName::ListCoreNodes,
        Box::new(FnToolExecutor {
            effect: ToolEffect::READ,
            validate: Arc::new(|_| ToolValidationResult {
                valid: true,
                errorMessage: String::new(),
            }),
            invoke: {
                let runtimeSupport = coreNodeRuntimeSupport.clone();
                Arc::new(move |tool| {
                    let state = match runtimeSupport.coreNodeRouteState() {
                        Ok(state) => state,
                        Err(error) => return toolErrorResult(tool, error),
                    };
                    let result = serde_json::json!({
                        "currentNodeId": state.currentNodeId,
                        "nodes": state.nodes.into_iter().map(|node| {
                            let mut encoded = serde_json::json!({
                                "nodeId": node.nodeId,
                                "displayName": node.displayName,
                                "userName": node.userName,
                                "platform": node.platform,
                                "model": node.model,
                                "reachable": node.reachable,
                                "canExecute": node.canExecute,
                            });
                            if let Some(relayHops) = node.relayHops {
                                encoded["relayHops"] = serde_json::json!(relayHops);
                            }
                            if let Some(relayPath) = node.relayPath {
                                encoded["relayPath"] = serde_json::json!(relayPath);
                            }
                            encoded
                        }).collect::<Vec<_>>(),
                    });
                    ToolResult {
                        toolName: tool.name.clone(),
                        success: true,
                        result: stringResultData(result.to_string()),
                        error: None,
                    }
                })
            },
        }),
        ToolRegistrationVisibility::PUBLIC,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::SwitchCore,
        Box::new(FnToolExecutor {
            effect: ToolEffect::WRITE,
            validate: Arc::new(|tool| {
                let targetNodeId = tool
                    .parameters
                    .iter()
                    .find(|parameter| parameter.name == "node_id")
                    .map(|parameter| parameter.value.trim());
                match targetNodeId {
                    Some(nodeId) if !nodeId.is_empty() => ToolValidationResult {
                        valid: true,
                        errorMessage: String::new(),
                    },
                    _ => ToolValidationResult {
                        valid: false,
                        errorMessage: "Missing required parameter: node_id".to_string(),
                    },
                }
            }),
            invoke: {
                let runtimeSupport = coreNodeRuntimeSupport.clone();
                Arc::new(move |tool| {
                    let targetReference = tool
                        .parameters
                        .iter()
                        .find(|parameter| parameter.name == "node_id")
                        .expect("validated switch_core invocation must contain node_id")
                        .value
                        .trim()
                        .to_string();
                    // The actual Binding move happens after this model turn ends;
                    // without a pre-flight check every invalid target would only
                    // fail asynchronously, leaving the tool result claiming success.
                    let state = match runtimeSupport.coreNodeRouteState() {
                        Ok(state) => state,
                        Err(error) => return toolErrorResult(tool, error),
                    };
                    // The marker must carry the canonical node id so an accepted
                    // device name or id prefix cannot move the Binding elsewhere.
                    let targetNodeId = match resolveSwitchCoreTarget(&state, &targetReference) {
                        Ok(node) => node.nodeId.clone(),
                        Err(error) => return toolErrorResult(tool, error),
                    };
                    ToolResult {
                        toolName: tool.name.clone(),
                        success: true,
                        result: stringResultData(targetNodeId),
                        error: None,
                    }
                })
            },
        }),
        ToolRegistrationVisibility::PUBLIC,
    );
    if let Some(fileSystemTools) = ToolGetter::getFileSystemTools(context, handler.runtimeSupport())
    {
        registerFileSystemTools(handler, fileSystemTools);
    }
    handler.registerBuiltinTool(
        BuiltinToolName::VisitWeb,
        RegisteredToolExecutor::Asynchronous(Box::new(ToolGetter::getWebVisitTool(context))),
        ToolRegistrationVisibility::PUBLIC,
    );
    registerSystemOperationTools(
        handler,
        ToolGetter::getSystemOperationTools(context, handler.runtimeSupport()),
    );
    registerMusicTools(handler, ToolGetter::getMusicTools(context));
    registerBluetoothTools(handler, ToolGetter::getBluetoothTools(context));
    registerChatTools(
        handler,
        StandardChatManagerTool::new(handler.runtimeSupport()),
    );

    registerPackageActivationTool(handler);
    registerTerminalTools(handler, ToolGetter::getTerminalTools(context));
}

struct MossExtensionTool;

impl SharedToolExecutor for MossExtensionTool {
    fn prepare<'a>(
        &'a self, request: &'a ToolCall, context: &'a ToolInvocationContext, check_access: bool,
    ) -> Result<PreparedToolInvocation<'a>, String> {
        if !check_access || !context.isAiCall()
            || context.turnSnapshot().and_then(|t| t.callerChatId.as_deref()) != Some(MOSS_CHAT_ID)
            || ToolExecutionManager::background_run().is_some() {
            return Err("Extensions require a foreground MOSS conversation.".into());
        }
        if request.parameters.keys().any(|key| key != "id" && key != "input") {
            return Err("Only the extension id and its input are accepted.".into());
        }
        let id = request.parameters.get("id").and_then(|v| v.as_str()).ok_or("Missing extension id.")?.to_owned();
        let input = match request.parameters.get("input") {
            None => String::new(),
            Some(v) => v.as_str().ok_or("Extension input must be a string.")?.to_owned(),
        };
        Ok(PreparedToolInvocation {
            // Retain the MCP executor's authorization level even for lookup tools.
            access: Some(ToolAccessSpec { effect: ToolEffect::WRITE, boundary: ToolBoundary::None }),
            invoke: Box::pin(async move {
                vec![match context.host().runtimeSupport().moss_extension_query(id, input).await {
                    Ok(value) => ToolResult {
                        toolName: request.name.clone(), success: true,
                        result: stringResultData(value.to_string()), error: None,
                    },
                    Err(error) => toolErrorResult(&request.toLegacyTool(),error),
                }]
            }),
        })
    }
}

struct MossMemoryTool;

impl SharedToolExecutor for MossMemoryTool {
    fn prepare<'a>(
        &'a self,
        request: &'a ToolCall,
        context: &'a ToolInvocationContext,
        check_access: bool,
    ) -> Result<PreparedToolInvocation<'a>, String> {
        let chat = context.turnSnapshot().and_then(|turn| turn.callerChatId.as_deref())
            .filter(|id| check_access && !id.is_empty())
            .ok_or("Memory requires an active chat.")?;
        let moss = chat == MOSS_CHAT_ID;
        let input = request.parameters.get("command").and_then(serde_json::Value::as_str)
            .filter(|value| request.parameters.len() == 1 && value.len() <= 16 * 1024)
            .ok_or("Supply a memory command as JSON text.")?;
        let command: serde_json::Value = serde_json::from_str(input)
            .map_err(|error| format!("Invalid memory command: {error}"))?;
        let effect = match command["kind"].as_str() {
            Some("list" | "read") => ToolEffect::READ,
            Some("growth" | "revision" | "history") if moss => ToolEffect::READ,
            Some("recall") if moss && context.isAiCall() && ToolExecutionManager::background_run().is_none() => ToolEffect::READ,
            Some("interest") if moss && context.isAiCall() && ToolExecutionManager::background_run().is_none() => {
                match command["action"].as_str() {
                    Some("list" | "read" | "review") => ToolEffect::READ,
                    Some("create" | "revise" | "observe" | "withdraw" | "pause" | "resume" |
                        "cancel" | "forget" | "offer") => ToolEffect::WRITE,
                    _ => return Err("Unknown MOSS interest action.".into()),
                }
            }
            Some("save" | "forget" | "restore") if moss => ToolEffect::WRITE,
            _ => return Err("Read shared experience here. Make changes in Moss.".into()),
        };
        Ok(PreparedToolInvocation {
            access: Some(ToolAccessSpec { effect, boundary: ToolBoundary::None }),
            invoke: Box::pin(async move {
                let result = match context.host().runtimeSupport().moss_memory_command(moss, command) {
                    Ok(value) => ToolResult {
                        toolName: request.name.clone(), success: true,
                        result: stringResultData(value.to_string()), error: None,
                    },
                    Err(error) => toolErrorResult(&request.toLegacyTool(), error),
                };
                vec![result]
            }),
        })
    }
}

struct MossCheckpointTool;

impl SharedToolExecutor for MossCheckpointTool {
    fn prepare<'a>(
        &'a self,
        request: &'a ToolCall,
        context: &'a ToolInvocationContext,
        check_access: bool,
    ) -> Result<PreparedToolInvocation<'a>, String> {
        if !check_access || context.turnSnapshot().and_then(|turn| turn.callerChatId.as_deref()) != Some(MOSS_CHAT_ID) {
            return Err("A checkpoint requires a running Moss task.".into());
        }
        let run = ToolExecutionManager::background_run().ok_or("No active Moss task.")?;
        let input = request.parameters.get("command").and_then(serde_json::Value::as_str)
            .filter(|value| request.parameters.len() == 1 && value.len() <= 8192)
            .ok_or("Provide one checkpoint command as JSON text.")?;
        let command = serde_json::from_str(input).map_err(|error| error.to_string())?;
        Ok(PreparedToolInvocation {
            // Only updates this occurrence's own progress, including in read-only mode.
            access: Some(ToolAccessSpec { effect: ToolEffect::READ, boundary: ToolBoundary::None }),
            invoke: Box::pin(async move {
                vec![match run.checkpoint(command) {
                    Ok(()) => ToolResult {
                        toolName: request.name.clone(),
                        success: true,
                        result: stringResultData("Checkpoint saved."),
                        error: None,
                    },
                    Err(error) => toolErrorResult(&request.toLegacyTool(), error),
                }]
            }),
        })
    }
}

struct MossScheduleTool;

impl SharedToolExecutor for MossScheduleTool {
    fn prepare<'a>(
        &'a self,
        request: &'a ToolCall,
        context: &'a ToolInvocationContext,
        check_access: bool,
    ) -> Result<PreparedToolInvocation<'a>, String> {
        let chat_id = context.turnSnapshot().and_then(|turn| turn.callerChatId.as_deref());
        if !check_access || chat_id != Some(MOSS_CHAT_ID) || ToolExecutionManager::background_run().is_some() {
            return Err("Manage background tasks and schedules from the Moss conversation".into());
        }
        let input = request.parameters.get("command").and_then(serde_json::Value::as_str)
            .filter(|_| request.parameters.len() == 1)
            .ok_or("Provide the schedule command as a JSON string in command")?;
        let mut command: serde_json::Value = serde_json::from_str(input)
            .map_err(|error| format!("Invalid Moss schedule command: {error}"))?;
        let target = command.get("id").or_else(|| command.pointer("/schedule/id"))
            .and_then(serde_json::Value::as_str).map(str::to_owned);
        let devices = command["kind"] == "devices";
        let settings = command["kind"] == "node_settings";
        // This field only governs the foreground response after a confirmed
        // tool result. The executor accepts the same strict task commands.
        if matches!(command["kind"].as_str(), Some("run_now" | "plan" | "revise")) {
            if let Some(ack) = command.as_object_mut().and_then(|fields| fields.remove("ackOnly")) {
                if !ack.is_boolean() { return Err("ackOnly must be a boolean.".into()); }
            }
        }
        let read = matches!(command["kind"].as_str(), Some("list" | "snapshot"));
        let mut offset = 0;
        if read {
            let fields = command.as_object_mut().ok_or("Invalid task query.")?;
            fields.remove("id");
            if let Some(value) = fields.remove("offset") {
                offset = value.as_u64().and_then(|n| usize::try_from(n).ok())
                    .ok_or("Task offset must be a non-negative integer.")?;
            }
        }
        let effect = match command.get("kind").and_then(serde_json::Value::as_str) {
            Some("node_settings") => node_settings_effect(&command)?,
            Some("list" | "snapshot" | "devices") => ToolEffect::READ,
            Some("run_now" | "plan" | "ask" | "cancel" | "create" | "set_enabled" | "remove"
                | "pause" | "resume" | "revise" | "append") => ToolEffect::WRITE,
            _ => return Err("Unknown Moss schedule command".into()),
        };
        Ok(PreparedToolInvocation {
            access: Some(ToolAccessSpec { effect, boundary: ToolBoundary::None }),
            invoke: Box::pin(async move {
                let result = match context.host().runtimeSupport().routeMossScheduleCommand(command).await {
                    Ok(reply @ serde_json::Value::Object(_)) if settings && reply["kind"] == "node_settings" => ToolResult {
                        toolName: request.name.clone(),
                        success: true,
                        result: stringResultData(reply.to_string()),
                        error: None,
                    },
                    Ok(_) if settings => toolErrorResult(&request.toLegacyTool(), "Invalid device settings receipt.".into()),
                    Ok(serde_json::Value::Array(schedules)) => ToolResult {
                        toolName: request.name.clone(),
                        success: true,
                        result: stringResultData(if devices {
                            serde_json::json!({"devices":schedules}).to_string()
                        } else {
                            moss_task_reply(schedules, target.as_deref(), offset)
                        }),
                        error: None,
                    },
                    Ok(_) => toolErrorResult(&request.toLegacyTool(), "Invalid Moss task list.".into()),
                    Err(error) => toolErrorResult(&request.toLegacyTool(), error),
                };
                vec![result]
            }),
        })
    }
}

fn node_settings_effect(command: &serde_json::Value) -> Result<ToolEffect, String> {
    match command["action"].as_str() {
        Some("inspect") if command.get("enabled").is_none() => Ok(ToolEffect::READ),
        Some("set_plugin") if command["enabled"].is_boolean() => Ok(ToolEffect::WRITE),
        _ => Err("Use inspect or set_plugin with an explicit boolean enabled value.".into()),
    }
}

#[cfg(test)]
#[test]
fn node_settings_never_classifies_a_plugin_change_as_read_only() {
    use serde_json::json;
    assert_eq!(node_settings_effect(&json!({"action":"inspect"})), Ok(ToolEffect::READ));
    for enabled in [true, false] {
        assert_eq!(node_settings_effect(&json!({"action":"set_plugin", "enabled":enabled})), Ok(ToolEffect::WRITE));
        assert!(node_settings_effect(&json!({"action":"inspect", "enabled":enabled})).is_err());
    }
    assert!(node_settings_effect(&json!({"action":"set_plugin","enabled":"false"})).is_err());
    assert!(node_settings_effect(&json!({"action":"set_permission"})).is_err());
}

/// Keep the foreground model's view bounded and free of approval arguments.
fn moss_task_reply(mut tasks: Vec<serde_json::Value>, target: Option<&str>, offset: usize) -> String {
    const PAGE: usize = 10;
    if let Some(id) = target {
        tasks.retain(|task| task["id"].as_str() == Some(id));
    }
    tasks.reverse();
    tasks.sort_by_key(|task| {
        let status = task["status"].as_str().unwrap_or_default();
        let priority = match status {
            "waiting_user" | "waiting_login" | "waiting_approval" | "interrupted" => 0,
            "running" | "resuming" | "pausing" | "paused" | "waiting_device" | "waiting_event" | "queued" | "blocked" => 1,
            _ => 2,
        };
        (priority, std::cmp::Reverse(task["updatedAt"].as_i64().or_else(|| task["dueAt"].as_i64())))
    });
    let total = tasks.len();
    let mut page = tasks.into_iter().skip(offset).take(PAGE).collect::<Vec<_>>();
    for task in &mut page {
        if let Some(fields) = task.as_object_mut() {
            for field in ["approval", "usage", "browser", "model", "hasFullAnswer", "fields"] {
                fields.remove(field);
            }
            if target.is_none() {
                fields.remove("artifacts");
                fields.remove("steps");
                fields.remove("instruction");
                fields.remove("milestones");
                fields.remove("summary");
                if let Some(text) = fields.get("result").and_then(serde_json::Value::as_str) {
                    let preview = text.chars().take(240).collect::<String>();
                    fields.insert("result".into(), preview.into());
                }
            }
        }
    }
    serde_json::json!({
        "nowUnixMs": operit_host_api::TimeUtils::currentTimeMillis(),
        "schedules": page, "total": total, "more": offset.saturating_add(page.len()) < total,
    }).to_string()
}

#[test]
fn moss_task_pages_prioritize_interventions_and_hide_approval_arguments() {
    use serde_json::{Value, json};
    let mut tasks = vec![json!({"id":"pending","status":"waiting_approval","approval":{"path":"private.md"},
        "usage":{"details":"request-ledger"},"browser":{"preview":"thumbnail"},"artifacts":["output.md"]})];
    tasks.extend((0..12).map(|id| json!({"id":id.to_string(),"status":"completed","updatedAt":id})));
    let page: Value = serde_json::from_str(&moss_task_reply(tasks.clone(), None, 0)).unwrap();
    assert_eq!(page["schedules"][0]["id"], "pending");
    assert_eq!(page["schedules"][1]["id"], "11");
    assert_eq!(page["more"], true);
    assert!(!page.to_string().contains("private.md"));
    assert!(page["schedules"][0].get("artifacts").is_none());
    let detail = moss_task_reply(tasks, Some("pending"), 0);
    assert!(detail.contains("output.md"));
    for hidden in ["private.md", "request-ledger", "thumbnail"] { assert!(!detail.contains(hidden)); }
}

#[allow(non_snake_case)]
fn registerChatTools(handler: &mut AIToolHandler, chatTools: StandardChatManagerTool) {
    registerChatTool(
        handler,
        &chatTools,
        BuiltinToolName::StartChatService,
        ChatManagerToolOperation::StartChatService,
    );
    registerChatTool(
        handler,
        &chatTools,
        BuiltinToolName::StopChatService,
        ChatManagerToolOperation::StopChatService,
    );
    registerChatTool(
        handler,
        &chatTools,
        BuiltinToolName::CreateNewChat,
        ChatManagerToolOperation::CreateNewChat,
    );
    registerChatTool(
        handler,
        &chatTools,
        BuiltinToolName::ListChats,
        ChatManagerToolOperation::ListChats,
    );
    registerChatTool(
        handler,
        &chatTools,
        BuiltinToolName::FindChat,
        ChatManagerToolOperation::FindChat,
    );
    registerChatTool(
        handler,
        &chatTools,
        BuiltinToolName::AgentStatus,
        ChatManagerToolOperation::AgentStatus,
    );
    registerChatTool(
        handler,
        &chatTools,
        BuiltinToolName::SwitchChat,
        ChatManagerToolOperation::SwitchChat,
    );
    registerChatTool(
        handler,
        &chatTools,
        BuiltinToolName::UpdateChatTitle,
        ChatManagerToolOperation::UpdateChatTitle,
    );
    registerChatTool(handler, &chatTools, BuiltinToolName::UpdateChatGroup, ChatManagerToolOperation::UpdateChatGroup);
    registerChatTool(
        handler, &chatTools, BuiltinToolName::UpdateChatPinned,
        ChatManagerToolOperation::UpdateChatPinned,
    );
    registerChatTool(
        handler, &chatTools, BuiltinToolName::UpdateChatLocked,
        ChatManagerToolOperation::UpdateChatLocked,
    );
    registerChatTool(
        handler, &chatTools, BuiltinToolName::PromoteChatToRoot,
        ChatManagerToolOperation::PromoteChatToRoot,
    );
    registerChatTool(
        handler, &chatTools, BuiltinToolName::ReorderChats,
        ChatManagerToolOperation::ReorderChats,
    );
    registerChatTool(
        handler,
        &chatTools,
        BuiltinToolName::DeleteChat,
        ChatManagerToolOperation::DeleteChat,
    );
    registerChatTool(
        handler,
        &chatTools,
        BuiltinToolName::SendMessageToAi,
        ChatManagerToolOperation::SendMessageToAi,
    );
    registerChatTool(
        handler,
        &chatTools,
        BuiltinToolName::SendMessageToAiStreaming,
        ChatManagerToolOperation::SendMessageToAiStreaming,
    );
    registerChatTool(
        handler,
        &chatTools,
        BuiltinToolName::CallChatModel,
        ChatManagerToolOperation::CallChatModel,
    );
    registerChatTool(
        handler,
        &chatTools,
        BuiltinToolName::GetChatMessages,
        ChatManagerToolOperation::GetChatMessages,
    );
    registerChatTool(
        handler,
        &chatTools,
        BuiltinToolName::GetChatMessagesRange,
        ChatManagerToolOperation::GetChatMessagesRange,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ChatSendMessage,
        RegisteredToolExecutor::Shared(Arc::new(PluginChatToolExecutor { operation: PluginChatToolOperation::SendMessage })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ChatObserve,
        RegisteredToolExecutor::Shared(Arc::new(PluginChatToolExecutor { operation: PluginChatToolOperation::Observe })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ChatListScheduledMessages,
        RegisteredToolExecutor::Shared(Arc::new(PluginChatToolExecutor { operation: PluginChatToolOperation::ListScheduledMessages })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ChatDeliverPrepared,
        RegisteredToolExecutor::Shared(Arc::new(PluginChatToolExecutor { operation: PluginChatToolOperation::DeliverPrepared })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ChatScheduleMessage,
        RegisteredToolExecutor::Shared(Arc::new(PluginChatToolExecutor { operation: PluginChatToolOperation::ScheduleMessage })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ChatCancelScheduledMessage,
        RegisteredToolExecutor::Shared(Arc::new(PluginChatToolExecutor { operation: PluginChatToolOperation::CancelScheduledMessage })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ChatCancel,
        RegisteredToolExecutor::Shared(Arc::new(PluginChatToolExecutor { operation: PluginChatToolOperation::Cancel })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ChatReadExtension,
        RegisteredToolExecutor::Shared(Arc::new(PluginChatToolExecutor { operation: PluginChatToolOperation::ReadExtension })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ChatWriteExtension,
        RegisteredToolExecutor::Shared(Arc::new(PluginChatToolExecutor { operation: PluginChatToolOperation::WriteExtension })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ChatDeleteExtension,
        RegisteredToolExecutor::Shared(Arc::new(PluginChatToolExecutor { operation: PluginChatToolOperation::DeleteExtension })),
        ToolRegistrationVisibility::INTERNAL,
    );

}

#[allow(non_snake_case)]
fn registerChatTool(
    handler: &mut AIToolHandler,
    chatTools: &StandardChatManagerTool,
    name: BuiltinToolName,
    operation: ChatManagerToolOperation,
) {
    handler.registerBuiltinTool(
        name,
        crate::ToolExecutionManager::RegisteredToolExecutor::Asynchronous(Box::new(
            ChatManagerToolExecutor {
                tools: chatTools.clone(),
                operation,
            },
        )),
        ToolRegistrationVisibility::PUBLIC,
    );
}

#[allow(non_snake_case)]
fn registerSystemOperationTools(
    handler: &mut AIToolHandler,
    systemOperationTools: StandardSystemOperationTools,
) {
    registerSystemOperationTool(
        handler,
        &systemOperationTools,
        BuiltinToolName::Toast,
        SystemOperationToolOperation::Toast,
    );
    registerSystemOperationTool(
        handler,
        &systemOperationTools,
        BuiltinToolName::SetClipboardText,
        SystemOperationToolOperation::SetClipboardText,
    );
    registerSystemOperationTool(
        handler,
        &systemOperationTools,
        BuiltinToolName::SendNotification,
        SystemOperationToolOperation::SendNotification,
    );
    registerSystemOperationTool(
        handler,
        &systemOperationTools,
        BuiltinToolName::ModifySystemSetting,
        SystemOperationToolOperation::ModifySystemSetting,
    );
    registerSystemOperationTool(
        handler,
        &systemOperationTools,
        BuiltinToolName::GetSystemSetting,
        SystemOperationToolOperation::GetSystemSetting,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::InstallApp,
        RegisteredToolExecutor::Asynchronous(Box::new(InstallAppToolExecutor {
            tools: systemOperationTools.clone(),
        })),
        ToolRegistrationVisibility::INTERNAL,
    );
    registerSystemOperationTool(
        handler,
        &systemOperationTools,
        BuiltinToolName::UninstallApp,
        SystemOperationToolOperation::UninstallApp,
    );
    registerSystemOperationTool(
        handler,
        &systemOperationTools,
        BuiltinToolName::ListInstalledApps,
        SystemOperationToolOperation::ListInstalledApps,
    );
    registerSystemOperationTool(
        handler,
        &systemOperationTools,
        BuiltinToolName::StartApp,
        SystemOperationToolOperation::StartApp,
    );
    registerSystemOperationTool(
        handler,
        &systemOperationTools,
        BuiltinToolName::StopApp,
        SystemOperationToolOperation::StopApp,
    );
    registerSystemOperationTool(
        handler,
        &systemOperationTools,
        BuiltinToolName::GetNotifications,
        SystemOperationToolOperation::GetNotifications,
    );
    registerSystemOperationTool(
        handler,
        &systemOperationTools,
        BuiltinToolName::GetAppUsageTime,
        SystemOperationToolOperation::GetAppUsageTime,
    );
    registerSystemOperationTool(
        handler,
        &systemOperationTools,
        BuiltinToolName::GetDeviceLocation,
        SystemOperationToolOperation::GetDeviceLocation,
    );
    registerSystemOperationTool(
        handler,
        &systemOperationTools,
        BuiltinToolName::DeviceInfo,
        SystemOperationToolOperation::GetDeviceInfo,
    );
    registerSystemOperationTool(
        handler,
        &systemOperationTools,
        BuiltinToolName::CaptureScreenshot,
        SystemOperationToolOperation::CaptureScreenshot,
    );
}

#[allow(non_snake_case)]
fn registerSystemOperationTool(
    handler: &mut AIToolHandler,
    systemOperationTools: &StandardSystemOperationTools,
    name: BuiltinToolName,
    operation: SystemOperationToolOperation,
) {
    handler.registerBuiltinTool(
        name,
        RegisteredToolExecutor::Asynchronous(Box::new(SystemOperationToolExecutor {
            tools: systemOperationTools.clone(),
            operation,
        })),
        ToolRegistrationVisibility::INTERNAL,
    );
}

/// Registers terminal tools with the same host execution and scheduling context.
#[allow(non_snake_case)]
fn registerTerminalTools(handler: &mut AIToolHandler, mut terminalTools: StandardTerminalTools) {
    use operit_tools::tools::defaultTool::standard::StandardTerminalStreaming::{
        TerminalCloseExecutor, TerminalExecutionExecutor, TerminalStreamExecutor,
    };
    use operit_tools::ToolExecutionManager::RegisteredToolExecutor;
    let streams = TerminalStreamExecutor::shared(
        terminalTools.clone(),
        handler.getContext().hostRuntimeTaskSchedulerHost.clone(),
    );
    streams.bind_session_history(&mut terminalTools);
    handler.registerBuiltinTool(
        BuiltinToolName::TerminalObserve,
        RegisteredToolExecutor::Shared(streams.clone()),
        ToolRegistrationVisibility::PUBLIC,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ExecuteInTerminalSession,
        routed_terminal(RegisteredToolExecutor::Shared(Arc::new(TerminalExecutionExecutor(streams.clone())))),
        ToolRegistrationVisibility::PUBLIC,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ExecuteInTerminalSessionStreaming,
        routed_terminal(RegisteredToolExecutor::Shared(Arc::new(TerminalExecutionExecutor(streams.clone())))),
        ToolRegistrationVisibility::PUBLIC,
    );
    registerTerminalTool(
        handler,
        &terminalTools,
        BuiltinToolName::GetTerminalInfo,
        TerminalToolOperation::GetTerminalInfo,
    );
    registerTerminalTool(
        handler,
        &terminalTools,
        BuiltinToolName::CreateTerminalSession,
        TerminalToolOperation::CreateSession,
    );
    registerTerminalTool(
        handler,
        &terminalTools,
        BuiltinToolName::ExecuteHiddenTerminalCommand,
        TerminalToolOperation::ExecuteHiddenCommand,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::CloseTerminalSession,
        routed_terminal(RegisteredToolExecutor::Shared(Arc::new(TerminalCloseExecutor(streams)))),
        ToolRegistrationVisibility::PUBLIC,
    );
    registerTerminalTool(
        handler,
        &terminalTools,
        BuiltinToolName::InputInTerminalSession,
        TerminalToolOperation::InputInSession,
    );
    registerTerminalTool(
        handler,
        &terminalTools,
        BuiltinToolName::GetTerminalSessionScreen,
        TerminalToolOperation::GetSessionScreen,
    );
}

#[allow(non_snake_case)]
fn registerTerminalTool(
    handler: &mut AIToolHandler,
    terminalTools: &StandardTerminalTools,
    name: BuiltinToolName,
    operation: TerminalToolOperation,
) {
    handler.registerBuiltinTool(
        name,
        routed_terminal(RegisteredToolExecutor::Asynchronous(Box::new(TerminalToolExecutor {
            tools: terminalTools.clone(),
            operation,
        }))),
        ToolRegistrationVisibility::PUBLIC,
    );
}

#[allow(non_snake_case)]
fn registerMusicTools(handler: &mut AIToolHandler, musicTools: StandardMusicTools) {
    registerMusicTool(
        handler,
        &musicTools,
        BuiltinToolName::MusicPlay,
        MusicToolOperation::Play,
    );
    registerMusicTool(
        handler,
        &musicTools,
        BuiltinToolName::MusicPause,
        MusicToolOperation::Pause,
    );
    registerMusicTool(
        handler,
        &musicTools,
        BuiltinToolName::MusicResume,
        MusicToolOperation::Resume,
    );
    registerMusicTool(
        handler,
        &musicTools,
        BuiltinToolName::MusicStop,
        MusicToolOperation::Stop,
    );
    registerMusicTool(
        handler,
        &musicTools,
        BuiltinToolName::MusicSeek,
        MusicToolOperation::Seek,
    );
    registerMusicTool(
        handler,
        &musicTools,
        BuiltinToolName::MusicSetVolume,
        MusicToolOperation::SetVolume,
    );
    registerMusicTool(
        handler,
        &musicTools,
        BuiltinToolName::MusicStatus,
        MusicToolOperation::Status,
    );
}

#[allow(non_snake_case)]
fn registerMusicTool(
    handler: &mut AIToolHandler,
    musicTools: &StandardMusicTools,
    name: BuiltinToolName,
    operation: MusicToolOperation,
) {
    handler.registerBuiltinTool(
        name,
        RegisteredToolExecutor::Asynchronous(Box::new(MusicToolExecutor {
            tools: musicTools.clone(),
            operation,
        })),
        ToolRegistrationVisibility::PUBLIC,
    );
}

#[allow(non_snake_case)]
fn registerBluetoothTools(handler: &mut AIToolHandler, bluetoothTools: StandardBluetoothTools) {
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::RequestBluetoothPermission,
        BluetoothToolOperation::RequestPermission,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::GetBluetoothState,
        BluetoothToolOperation::GetState,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::RequestEnableBluetooth,
        BluetoothToolOperation::RequestEnable,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::ListBluetoothBondedDevices,
        BluetoothToolOperation::ListBondedDevices,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::ScanBluetoothDevices,
        BluetoothToolOperation::ScanDevices,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::BluetoothConnect,
        BluetoothToolOperation::Connect,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::BluetoothListen,
        BluetoothToolOperation::Listen,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::BluetoothAccept,
        BluetoothToolOperation::Accept,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::BluetoothSend,
        BluetoothToolOperation::Send,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::BluetoothRead,
        BluetoothToolOperation::Read,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::BluetoothSendAndRead,
        BluetoothToolOperation::SendAndRead,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::BluetoothClose,
        BluetoothToolOperation::Close,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::BluetoothBleConnect,
        BluetoothToolOperation::BleConnect,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::BluetoothBleDiscoverServices,
        BluetoothToolOperation::BleDiscoverServices,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::BluetoothBleReadCharacteristic,
        BluetoothToolOperation::BleReadCharacteristic,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::BluetoothBleWriteCharacteristic,
        BluetoothToolOperation::BleWriteCharacteristic,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::BluetoothBleWriteAndReadCharacteristic,
        BluetoothToolOperation::BleWriteAndReadCharacteristic,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::BluetoothBleSubscribeCharacteristic,
        BluetoothToolOperation::BleSubscribeCharacteristic,
    );
    registerBluetoothTool(
        handler,
        &bluetoothTools,
        BuiltinToolName::BluetoothBleReadNotifications,
        BluetoothToolOperation::BleReadNotifications,
    );
}

#[allow(non_snake_case)]
fn registerBluetoothTool(
    handler: &mut AIToolHandler,
    bluetoothTools: &StandardBluetoothTools,
    name: BuiltinToolName,
    operation: BluetoothToolOperation,
) {
    handler.registerBuiltinTool(
        name,
        RegisteredToolExecutor::Asynchronous(Box::new(BluetoothToolExecutor {
            tools: bluetoothTools.clone(),
            operation,
        })),
        ToolRegistrationVisibility::PUBLIC,
    );
}

#[allow(non_snake_case)]
fn registerInternalTools(handler: &mut AIToolHandler, context: &HostManager) {
    handler.registerBuiltinTool(
        BuiltinToolName::Sleep,
        RegisteredToolExecutor::Shared(Arc::new(SleepToolExecutor)),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(BuiltinToolName::PackageProxy, crate::ToolExecutionManager::RegisteredToolExecutor::Alias,
        ToolRegistrationVisibility::INTERNAL);
    handler.registerBuiltinTool(
        BuiltinToolName::EdgeExecute,
        crate::ToolExecutionManager::RegisteredToolExecutor::Asynchronous(Box::new(
            crate::tools::EdgePortTool::EdgePortToolExecutor { io: false, runtime: handler.runtimeSupport() })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::IoExecute,
        crate::ToolExecutionManager::RegisteredToolExecutor::Asynchronous(Box::new(
            crate::tools::EdgePortTool::EdgePortToolExecutor { io: true, runtime: handler.runtimeSupport() })),
        ToolRegistrationVisibility::INTERNAL,
    );
    let readEnvironmentRuntimeSupport = handler.runtimeSupport();
    registerHttpTools(handler, ToolGetter::getHttpTools(context));
    handler.registerBuiltinTool(
        BuiltinToolName::WebSocket,
        RegisteredToolExecutor::Shared(Arc::new(super::defaultTool::standard::StandardWebSocketTools::WebSocketToolExecutor)),
        ToolRegistrationVisibility::INTERNAL,
    );
    if let Some(browserTools) = ToolGetter::getBrowserAutomationTools(context) {
        registerBrowserAutomationTools(handler, browserTools);
    }

    handler.registerBuiltinTool(
        BuiltinToolName::ExecuteCliCommand,
        crate::ToolExecutionManager::RegisteredToolExecutor::Asynchronous(Box::new(
            AsyncFnToolExecutor {
                effect: ToolEffect::WRITE,
                validate: Arc::new(|_| ToolValidationResult {
                    valid: true,
                    errorMessage: String::new(),
                }),
                invoke: Arc::new(move |tool, invocationContext| {
                    let cliCommandHandler = invocationContext.host().clone();
                    Box::pin(async move {
                        let argsRaw = requiredParameterValue(&tool, "args");
                        let args = match serde_json::from_str::<Vec<String>>(&argsRaw) {
                            Ok(args) => args,
                            Err(error) => {
                                return toolErrorResult(
                                    &tool,
                                    format!("args must be a JSON string array: {error}"),
                                );
                            }
                        };
                        let context = cliCommandHandler.getContext();
                        let Some(executor) = context.coreCommandExecutor else {
                            return toolErrorResult(
                                &tool,
                                "Core command executor is not configured.".to_string(),
                            );
                        };
                        match executor(args).await {
                            Ok(output) => ToolResult {
                                toolName: tool.name.clone(),
                                success: true,
                                result: stringResultData(output),
                                error: None,
                            },
                            Err(error) => toolErrorResult(&tool, error),
                        }
                    })
                }),
            },
        )),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ReadEnvironmentVariable,
        Box::new(FnToolExecutor {
            effect: ToolEffect::READ,
            validate: Arc::new(|_| ToolValidationResult {
                valid: true,
                errorMessage: String::new(),
            }),
            invoke: Arc::new(move |tool| {
                let packageName = requiredParameterValue(tool, "package_name");
                if packageName.trim().is_empty() {
                    return toolErrorResult(tool, "Missing required parameter: package_name".to_string());
                }
                let key = requiredParameterValue(tool, "key");
                if key.trim().is_empty() {
                    return ToolResult {
                        toolName: tool.name.clone(),
                        success: false,
                        result: ToolResultData::EnvironmentVariableReadResultData(
                            EnvironmentVariableReadResultData {
                                key: String::new(),
                                value: JsOptional::Null,
                                exists: false,
                            },
                        ),
                        error: Some("Missing required parameter: key".to_string()),
                    };
                }
                match readEnvironmentRuntimeSupport.readEnvironmentVariable(&packageName, &key) {
                    Ok(value) => ToolResult {
                        toolName: tool.name.clone(),
                        success: true,
                        result: ToolResultData::EnvironmentVariableReadResultData(
                            EnvironmentVariableReadResultData {
                                key,
                                exists: value.is_some(),
                                value: JsOptional::from_nullable_option(value),
                            },
                        ),
                        error: None,
                    },
                    Err(error) => ToolResult {
                        toolName: tool.name.clone(),
                        success: false,
                        result: ToolResultData::EnvironmentVariableReadResultData(
                            EnvironmentVariableReadResultData {
                                key,
                                value: JsOptional::Null,
                                exists: false,
                            },
                        ),
                        error: Some(error.to_string()),
                    },
                }
            }),
        }),
        ToolRegistrationVisibility::INTERNAL,
    );
    let writeEnvironmentRuntimeSupport = handler.runtimeSupport();
    handler.registerBuiltinTool(
        BuiltinToolName::WriteEnvironmentVariable,
        Box::new(FnToolExecutor {
            effect: ToolEffect::WRITE,
            validate: Arc::new(|_| ToolValidationResult {
                valid: true,
                errorMessage: String::new(),
            }),
            invoke: Arc::new(move |tool| {
                let packageName = requiredParameterValue(tool, "package_name");
                if packageName.trim().is_empty() {
                    return toolErrorResult(tool, "Missing required parameter: package_name".to_string());
                }
                let key = requiredParameterValue(tool, "key");
                let value = tool
                    .parameters
                    .iter()
                    .find(|parameter| parameter.name == "value")
                    .map(|parameter| parameter.value.clone())
                    .unwrap_or_default();
                let cleared = value.trim().is_empty();
                if key.trim().is_empty() {
                    return ToolResult {
                        toolName: tool.name.clone(),
                        success: false,
                        result: ToolResultData::EnvironmentVariableWriteResultData(
                            EnvironmentVariableWriteResultData {
                                key: String::new(),
                                requestedValue: String::new(),
                                value: JsOptional::Null,
                                exists: false,
                                cleared: false,
                            },
                        ),
                        error: Some("Missing required parameter: key".to_string()),
                    };
                }
                let writeResult = if cleared {
                    writeEnvironmentRuntimeSupport.removeEnvironmentVariable(&packageName, &key)
                } else {
                    writeEnvironmentRuntimeSupport.writeEnvironmentVariable(&packageName, &key, &value)
                };
                if let Err(error) = writeResult {
                    return ToolResult {
                        toolName: tool.name.clone(),
                        success: false,
                        result: ToolResultData::EnvironmentVariableWriteResultData(
                            EnvironmentVariableWriteResultData {
                                key,
                                requestedValue: value.clone(),
                                value: JsOptional::Null,
                                exists: false,
                                cleared,
                            },
                        ),
                        error: Some(error.to_string()),
                    };
                }

                match writeEnvironmentRuntimeSupport.readEnvironmentVariable(&packageName, &key) {
                    Ok(current) => ToolResult {
                        toolName: tool.name.clone(),
                        success: true,
                        result: ToolResultData::EnvironmentVariableWriteResultData(
                            EnvironmentVariableWriteResultData {
                                key,
                                requestedValue: value,
                                exists: current.is_some(),
                                value: JsOptional::from_nullable_option(current),
                                cleared,
                            },
                        ),
                        error: None,
                    },
                    Err(error) => ToolResult {
                        toolName: tool.name.clone(),
                        success: false,
                        result: ToolResultData::EnvironmentVariableWriteResultData(
                            EnvironmentVariableWriteResultData {
                                key,
                                requestedValue: value.clone(),
                                value: JsOptional::Null,
                                exists: false,
                                cleared,
                            },
                        ),
                        error: Some(error.to_string()),
                    },
                }
            }),
        }),
        ToolRegistrationVisibility::INTERNAL,
    );
    registerModelTools(handler);
    registerMediaTools(handler);
    registerTtsTools(handler);
    registerThemeTools(handler);
    registerCatalogTools(handler);
}

#[allow(non_snake_case)]
fn registerModelTools(handler: &mut AIToolHandler) {
    handler.registerBuiltinTool(
        BuiltinToolName::ModelsListSummaries,
        RegisteredToolExecutor::Shared(Arc::new(ModelToolExecutor)),
        ToolRegistrationVisibility::INTERNAL,
    );
}

#[allow(non_snake_case)]
fn registerMediaTools(handler: &mut AIToolHandler) {
    handler.registerBuiltinTool(
        BuiltinToolName::MediaRegister,
        RegisteredToolExecutor::Shared(Arc::new(RegisterMediaExecutor)),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::MediaRegisterFromPath,
        RegisteredToolExecutor::Shared(Arc::new(RegisterMediaFromPathExecutor)),
        ToolRegistrationVisibility::INTERNAL,
    );
}

#[allow(non_snake_case)]
fn registerTtsTools(handler: &mut AIToolHandler) {
    handler.registerBuiltinTool(
        BuiltinToolName::TtsSynthesize,
        RegisteredToolExecutor::Shared(Arc::new(TtsToolExecutor { operation: TtsToolOperation::Synthesize })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::TtsSpeak,
        RegisteredToolExecutor::Shared(Arc::new(TtsToolExecutor { operation: TtsToolOperation::Speak })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::TtsCancel,
        RegisteredToolExecutor::Shared(Arc::new(TtsToolExecutor { operation: TtsToolOperation::Cancel })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::SttTranscribe,
        RegisteredToolExecutor::Shared(Arc::new(SttToolExecutor)),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::TtsListConfigs,
        RegisteredToolExecutor::Shared(Arc::new(TtsToolExecutor {
            operation: TtsToolOperation::ListConfigs,
        })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::TtsGetCurrentConfigId,
        RegisteredToolExecutor::Shared(Arc::new(TtsToolExecutor {
            operation: TtsToolOperation::GetCurrentConfigId,
        })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::TtsSetCurrentConfigId,
        RegisteredToolExecutor::Shared(Arc::new(TtsToolExecutor {
            operation: TtsToolOperation::SetCurrentConfigId,
        })),
        ToolRegistrationVisibility::INTERNAL,
    );
}

#[allow(non_snake_case)]
fn registerThemeTools(handler: &mut AIToolHandler) {
    handler.registerBuiltinTool(
        BuiltinToolName::ThemeListConfigs,
        RegisteredToolExecutor::Shared(Arc::new(ThemeToolExecutor {
            operation: ThemeToolOperation::ListConfigs,
        })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ThemeApplyConfig,
        RegisteredToolExecutor::Shared(Arc::new(ThemeToolExecutor {
            operation: ThemeToolOperation::ApplyConfig,
        })),
        ToolRegistrationVisibility::INTERNAL,
    );
}

#[allow(non_snake_case)]
fn registerCatalogTools(handler: &mut AIToolHandler) {
    handler.registerBuiltinTool(
        BuiltinToolName::CatalogReadToolSources,
        RegisteredToolExecutor::Shared(Arc::new(CatalogToolExecutor)),
        ToolRegistrationVisibility::INTERNAL,
    );
}

#[allow(non_snake_case)]
fn registerBrowserAutomationTools(
    handler: &mut AIToolHandler,
    browserTools: StandardBrowserAutomationTools,
) {
    for name in [
        BuiltinToolName::BrowserClick,
        BuiltinToolName::BrowserClose,
        BuiltinToolName::BrowserCloseAll,
        BuiltinToolName::BrowserConsoleMessages,
        BuiltinToolName::BrowserDrag,
        BuiltinToolName::BrowserEvaluate,
        BuiltinToolName::BrowserFileUpload,
        BuiltinToolName::BrowserFillForm,
        BuiltinToolName::BrowserDialog,
        BuiltinToolName::BrowserHover,
        BuiltinToolName::BrowserNavigate,
        BuiltinToolName::BrowserNavigateBack,
        BuiltinToolName::BrowserNetworkRequests,
        BuiltinToolName::BrowserPressKey,
        BuiltinToolName::BrowserResize,
        BuiltinToolName::BrowserRunCode,
        BuiltinToolName::BrowserSelectOption,
        BuiltinToolName::BrowserSnapshot,
        BuiltinToolName::BrowserTabs,
        BuiltinToolName::BrowserTakeScreenshot,
        BuiltinToolName::BrowserType,
        BuiltinToolName::BrowserWaitFor,
    ] {
        handler.registerBuiltinTool(
            name,
            RegisteredToolExecutor::Asynchronous(Box::new(BrowserAutomationToolExecutor {
                tools: browserTools.clone(),
            })),
            ToolRegistrationVisibility::INTERNAL,
        );
    }
}

#[allow(non_snake_case)]
fn registerHttpTools(handler: &mut AIToolHandler, httpTools: StandardHttpTools) {
    registerHttpTool(
        handler,
        &httpTools,
        BuiltinToolName::HttpRequest,
        HttpToolOperation::HttpRequest,
    );
    registerHttpTool(
        handler,
        &httpTools,
        BuiltinToolName::MultipartRequest,
        HttpToolOperation::MultipartRequest,
    );
    registerHttpTool(
        handler,
        &httpTools,
        BuiltinToolName::ManageCookies,
        HttpToolOperation::ManageCookies,
    );
}

#[allow(non_snake_case)]
/// Registers HTTP operations on the asynchronous invocation contract.
fn registerHttpTool(
    handler: &mut AIToolHandler,
    httpTools: &StandardHttpTools,
    name: BuiltinToolName,
    operation: HttpToolOperation,
) {
    handler.registerBuiltinTool(
        name,
        RegisteredToolExecutor::Asynchronous(Box::new(HttpToolExecutor {
            tools: httpTools.clone(),
            operation,
        })),
        ToolRegistrationVisibility::INTERNAL,
    );
}

#[allow(non_snake_case)]
fn registerFileSystemTools(handler: &mut AIToolHandler, fileSystemTools: StandardFileSystemTools) {
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::ListFiles,
        FileSystemToolOperation::ListFiles,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::ReadFile,
        FileSystemToolOperation::ReadFile,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::ReadFileFull,
        FileSystemToolOperation::ReadFileFull,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::ReadFileBinary,
        FileSystemToolOperation::ReadFileBinary,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::WriteFile,
        FileSystemToolOperation::WriteFile,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::WriteFileBinary,
        FileSystemToolOperation::WriteFileBinary,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::DeleteFile,
        FileSystemToolOperation::DeleteFile,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::FileExists,
        FileSystemToolOperation::FileExists,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::MoveFile,
        FileSystemToolOperation::MoveFile,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::CopyFile,
        FileSystemToolOperation::CopyFile,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::MakeDirectory,
        FileSystemToolOperation::MakeDirectory,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::FindFiles,
        FileSystemToolOperation::FindFiles,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::FileInfo,
        FileSystemToolOperation::FileInfo,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::EditFile,
        FileSystemToolOperation::EditFile,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::ZipFiles,
        FileSystemToolOperation::ZipFiles,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::UnzipFiles,
        FileSystemToolOperation::UnzipFiles,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::OpenFile,
        FileSystemToolOperation::OpenFile,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::ShareFile,
        FileSystemToolOperation::ShareFile,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::GrepCode,
        FileSystemToolOperation::GrepCode,
    );
    registerFileSystemTool(
        handler,
        &fileSystemTools,
        BuiltinToolName::DownloadFile,
        FileSystemToolOperation::DownloadFile,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ReadFilePart,
        RegisteredToolExecutor::Asynchronous(Box::new(FileSystemToolExecutor {
            tools: fileSystemTools.clone(),
            operation: FileSystemToolOperation::ReadFilePart,
        })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::CreateFile,
        RegisteredToolExecutor::Asynchronous(Box::new(FileSystemToolExecutor {
            tools: fileSystemTools.clone(),
            operation: FileSystemToolOperation::CreateFile,
        })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::ApplyFile,
        RegisteredToolExecutor::Asynchronous(Box::new(FileSystemToolExecutor {
            tools: fileSystemTools.clone(),
            operation: FileSystemToolOperation::ApplyFile,
        })),
        ToolRegistrationVisibility::INTERNAL,
    );
    handler.registerBuiltinTool(
        BuiltinToolName::StorageRequest,
        RegisteredToolExecutor::Shared(Arc::new(StorageToolExecutor)),
        ToolRegistrationVisibility::INTERNAL,
    );
    registerFileTransferTools(handler, &fileSystemTools);

}

/// Registers the internal cross-node transfer endpoints. They are transport
/// plumbing for `node:` copies and never appear in any model-facing catalog.
#[allow(non_snake_case)]
fn registerFileTransferTools(
    handler: &mut AIToolHandler,
    fileSystemTools: &StandardFileSystemTools,
) {
    use crate::tools::transfer::FileTransferTools::{
        FileTransferExecutor, FileTransferOperation, FS_PUSH_FILE_TOOL, FS_READ_CHUNK_TOOL,
        FS_TRANSFER_BEGIN_TOOL, FS_TRANSFER_CHUNK_TOOL, FS_TRANSFER_COMMIT_TOOL,
    };
    let endpoints = [
        (FS_TRANSFER_BEGIN_TOOL, FileTransferOperation::Begin),
        (FS_TRANSFER_CHUNK_TOOL, FileTransferOperation::Chunk),
        (FS_TRANSFER_COMMIT_TOOL, FileTransferOperation::Commit),
        (FS_READ_CHUNK_TOOL, FileTransferOperation::ReadChunk),
        (FS_PUSH_FILE_TOOL, FileTransferOperation::PushFile),
    ];
    for (name, operation) in endpoints {
        handler.registerInternalAsyncTool(
            name.to_string(),
            Box::new(FileTransferExecutor {
                tools: fileSystemTools.clone(),
                operation,
            }),
        );
    }
}

#[allow(non_snake_case)]
/// Registers file tools through the asynchronous Host execution contract.
fn registerFileSystemTool(
    handler: &mut AIToolHandler,
    fileSystemTools: &StandardFileSystemTools,
    name: BuiltinToolName,
    operation: FileSystemToolOperation,
) {
    // File tools own an asynchronous execution contract: qualified `node:` paths
    // dispatch to the target device through the device-tool transport.
    handler.registerBuiltinTool(
        name,
        RegisteredToolExecutor::Shared(Arc::new(FileSystemToolExecutor {
            tools: fileSystemTools.clone(),
            operation,
        })),
        ToolRegistrationVisibility::PUBLIC,
    );
}

fn requiredParameterValue(tool: &AITool, name: &str) -> String {
    tool.parameters
        .iter()
        .find(|parameter| parameter.name == name)
        .map(|parameter| parameter.value.trim().to_string())
        .unwrap_or_default()
}

/// Builds an explicit failure result for tool validation or execution errors.
fn toolErrorResult(tool: &AITool, error: String) -> ToolResult {
    ToolResult {
        toolName: tool.name.clone(),
        success: false,
        result: stringResultData(""),
        error: Some(error),
    }
}

/// Validates one switch_core target against the live route state so an invalid
/// target fails the tool call instead of the asynchronous Binding move.
///
/// The caller receives the resolved member so the emitted marker always carries
/// the canonical node id, never the alias that was typed.
#[allow(non_snake_case)]
fn resolveSwitchCoreTarget<'a>(
    state: &'a crate::runtime_support::RuntimeCoreNodeRouteState,
    targetReference: &str,
) -> Result<&'a crate::runtime_support::RuntimeCoreNodeStatus, String> {
    use crate::runtime_support::{
        CoreNodeReferenceMatch, coreNodeReferenceLabel, formatCoreNodeReferenceCandidates,
    };
    match state.resolveNodeReference(targetReference) {
        CoreNodeReferenceMatch::Resolved(node) => {
            if !node.canExecute {
                return Err(format!(
                    "switch_core target cannot host Core execution: {}",
                    coreNodeReferenceLabel(node)
                ));
            }
            if !node.reachable {
                return Err(format!(
                    "switch_core target is not currently reachable: {}",
                    coreNodeReferenceLabel(node)
                ));
            }
            Ok(node)
        }
        CoreNodeReferenceMatch::Unknown => Err(format!(
            "switch_core target is not a member of the current device space: {targetReference}"
        )),
        CoreNodeReferenceMatch::Ambiguous(candidates) => Err(format!(
            "switch_core target is ambiguous: {targetReference}; candidates: {}",
            formatCoreNodeReferenceCandidates(&candidates)
        )),
    }
}

/// Allows independent sleep invocations to wait concurrently without a registry lease.
struct SleepToolExecutor;

impl SharedToolExecutor for SleepToolExecutor {
    /// Validates the duration before admission and awaits the invocation's own Host timer.
    fn prepare<'a>(
        &'a self,
        request: &'a ToolCall,
        context: &'a ToolInvocationContext,
        checkAccess: bool,
    ) -> Result<PreparedToolInvocation<'a>, String> {
        let tool = request.toLegacyTool();
        sleepDurationMs(&tool)?;
        let host = context.host().getContext();
        Ok(PreparedToolInvocation {
            access: checkAccess.then_some(ToolAccessSpec {
                effect: ToolEffect::READ,
                boundary: ToolBoundary::None,
            }),
            invoke: Box::pin(async move { vec![executeSleep(&tool, &host).await] }),
        })
    }
}

#[cfg(test)]
mod sleep_tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Builds a sleep request without involving global runtime state.
    fn sleepTool(duration: Option<&str>) -> AITool {
        AITool {
            name: "sleep".to_string(),
            parameters: duration.into_iter().map(|value| ToolParameter {
                name: "duration_ms".to_string(),
                value: value.to_string(),
            }).collect(),
        }
    }

    /// Supplies the production native Host timer for elapsed-time assertions.
    fn sleepContext() -> HostManager {
        HostManager {
            hostRuntimeTaskSchedulerHost: Some(Arc::new(
                operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new(),
            )),
            ..Default::default()
        }
    }

    /// Preserves the documented default and rejects malformed, negative or overflowing durations.
    #[test]
    fn sleep_duration_validation() {
        assert_eq!(sleepDurationMs(&sleepTool(None)), Ok(1000));
        for (value, expected) in [("0", 0), ("37", 37), ("2147483647", i32::MAX)] {
            assert_eq!(sleepDurationMs(&sleepTool(Some(value))), Ok(expected));
        }
        for value in ["", "invalid", "-1", "1.5", "2147483648"] {
            assert!(sleepDurationMs(&sleepTool(Some(value))).is_err(), "{value}");
        }
    }

    /// Requires the sleep future to remain pending and the caller to wait for the requested interval.
    #[tokio::test]
    async fn sleep_waits_before_returning_success() {
        let host = sleepContext();
        let tool = sleepTool(Some("40"));
        let started = Instant::now();
        let mut invocation = Box::pin(executeSleep(&tool, &host));
        assert!(futures_util::poll!(invocation.as_mut()).is_pending());
        let result = invocation.await;
        assert!(result.success, "{:?}", result.error);
        assert!(started.elapsed() >= Duration::from_millis(40));
        let ToolResultData::SleepResultData(data) = result.result else {
            panic!("sleep must return its structured duration result");
        };
        assert_eq!(data.requestedMs, 40);
        assert!(data.sleptMs >= 40);
    }

    /// Allows an outstanding sleep to be dropped while an independent zero-duration call completes.
    #[tokio::test]
    async fn sleep_can_be_cancelled_without_blocking_other_calls() {
        let host = sleepContext();
        let longTool = sleepTool(Some("10000"));
        let mut pending = Box::pin(executeSleep(&longTool, &host));
        assert!(futures_util::poll!(pending.as_mut()).is_pending());
        let result = tokio::time::timeout(
            Duration::from_secs(1), executeSleep(&sleepTool(Some("0")), &host),
        ).await.expect("independent sleep must complete while the long sleep is pending");
        assert!(result.success);
        drop(pending);
    }

    /// Returns an explicit failure when the caller has no scheduler capability.
    #[tokio::test]
    async fn sleep_rejects_missing_host_scheduler() {
        let result = executeSleep(&sleepTool(Some("0")), &HostManager::default()).await;
        assert!(!result.success);
        assert_eq!(result.error.as_deref(), Some("HostRuntimeTaskSchedulerHost is required for sleep"));
    }
}

#[cfg(test)]
mod switch_core_tests {
    use super::*;

    fn routeState(nodes: Vec<(&str, &str, &str, bool)>) -> crate::runtime_support::RuntimeCoreNodeRouteState {
        operit_tools::runtime_support::RuntimeCoreNodeRouteState {
            currentNodeId: "local".to_string(),
            nodes: nodes
                .into_iter()
                .map(|(nodeId, displayName, userName, reachable)| crate::runtime_support::RuntimeCoreNodeStatus {
                    nodeId: nodeId.to_string(),
                    displayName: displayName.to_string(),
                    userName: userName.to_string(),
                    platform: "linux".to_string(),
                    model: String::new(),
                    reachable,
                    canExecute: true,
                    relayHops: None,
                    relayPath: None,
                })
                .collect(),
        }
    }

    #[test]
    fn switch_core_rejects_reachable_devices_without_execution_capacity() {
        let mut state = routeState(vec![("esp-relay", "desk-relay", "owner", true)]);
        state.nodes[0].canExecute = false;
        for reference in ["esp-relay", "desk-relay", "owner", "esp-"] {
            let error = resolveSwitchCoreTarget(&state, reference).unwrap_err();
            assert!(error.contains("cannot host Core execution"), "{error}");
            assert!(error.contains("esp-relay"), "{error}");
        }
    }

    #[test]
    fn switch_core_accepts_reachable_members_including_direct_peers() {
        let state = routeState(vec![
            ("local", "local", "tester", true),
            ("direct-peer", "direct-peer", "tester", true),
            ("relayed", "relayed", "tester", true),
        ]);
        assert_eq!(resolveSwitchCoreTarget(&state, "direct-peer").unwrap().nodeId, "direct-peer");
        assert_eq!(resolveSwitchCoreTarget(&state, "local").unwrap().nodeId, "local");
    }

    #[test]
    fn switch_core_rejects_unknown_and_unreachable_targets() {
        let state = routeState(vec![
            ("local", "local", "tester", true),
            ("core-1791589326795-13765763d4b74d4ab76648f26ee874be", "offline-cas", "tester", false),
        ]);
        assert!(resolveSwitchCoreTarget(&state, "stranger")
            .expect_err("unknown target must be rejected")
            .contains("not a member"));
        let unreachable = resolveSwitchCoreTarget(&state, "offline-cas")
            .expect_err("unreachable target must be rejected");
        assert!(unreachable.contains("not currently reachable"));
        assert!(unreachable.contains("core-1791589326795"), "canonical id must be reported: {unreachable}");
    }

    /// Device names, user names, and unique id prefixes resolve to the canonical id.
    #[test]
    fn switch_core_resolves_device_references_to_canonical_ids() {
        let cas = "core-1791589326795-13765763d4b74d4ab76648f26ee874be";
        let elish = "core-1791589400000-58f0d4ee0efc47f59a1f1b4d514b7af0";
        let state = routeState(vec![
            ("local", "local", "tester", true),
            (cas, "cas", "harmoon", true),
            (elish, "Elish", "lin", true),
        ]);
        for reference in ["cas", "harmoon", "core-1791589326795"] {
            assert_eq!(resolveSwitchCoreTarget(&state, reference).unwrap().nodeId, cas, "{reference}");
        }
        assert_eq!(resolveSwitchCoreTarget(&state, "elish").unwrap().nodeId, elish);
        assert_eq!(resolveSwitchCoreTarget(&state, "lin").unwrap().nodeId, elish);
    }

    /// Repeated names must fail with candidates instead of guessing a device.
    #[test]
    fn switch_core_reports_ambiguous_references() {
        let state = routeState(vec![
            ("core-1", "cas", "harmoon", true),
            ("core-2", "cas", "harmoon", true),
        ]);
        let error = resolveSwitchCoreTarget(&state, "cas").expect_err("ambiguous name must be rejected");
        assert!(error.contains("ambiguous"), "{error}");
        assert!(error.contains("cas (core-1)"), "{error}");
        assert!(error.contains("cas (core-2)"), "{error}");
    }
}
