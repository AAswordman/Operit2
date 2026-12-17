use std::sync::Arc;

use serde_json::Value;

use crate::data::preferences::ApiPreferences::ApiPreferences;
use crate::plugins::toolpkg::ToolPkgHookBridgeSupport::ToolPkgBridgeRuntime;
use operit_plugin_sdk::toolpkg::ToolPkgCommonPluginConstants::TOOLPKG_EVENT_TOOL_LIFECYCLE;
use operit_plugin_sdk::toolpkg::ToolPkgHooks::ToolPkgToolLifecycleHookRegistration;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use operit_tools::tools::AIToolHook::{AIToolHook, AIToolHookDecision};
use operit_tools::ConversationMarkupManager::ToolResult;
use operit_tools::ToolExecutionManager::{AITool, ToolExecutionManager, ToolRuntimeContext};
use operit_util::ChainLogger::{self, PLUGIN_CHAIN};

pub struct ToolPkgToolLifecycleBridge;

impl ToolPkgToolLifecycleBridge {
    /// Requires the exact registered, enabled package identity before exposing any execution data.
    fn requireExecutionOwner(manager: &RuntimePackageManager, owner: &str) -> Result<(), String> {
        if owner.trim().is_empty() || owner.trim() != owner {
            return Err("Tool execution owner must be exact nonblank text".to_string());
        }
        let runtime = manager.getToolPkgContainerRuntime(owner)
            .ok_or_else(|| format!("Unknown tool execution owner: {owner}"))?;
        if runtime.packageName != owner {
            return Err(format!("Tool execution owner is not its canonical registered identity: {owner}"));
        }
        let count = manager.getEnabledToolPkgContainerRuntimes().into_iter()
            .filter(|runtime| runtime.packageName == owner).count();
        match count {
            1 => Ok(()),
            0 => Err(format!("Tool execution owner is disabled: {owner}")),
            _ => Err(format!("Duplicate enabled tool execution owner: {owner}")),
        }
    }

    /// Validates the native execution data even when this registry has no tool-policy hooks.
    pub fn validateExecutionContext(
        manager: &RuntimePackageManager,
        context: Option<&ToolRuntimeContext>,
    ) -> Result<(), String> {
        if let Some(context) = context {
            context.validateExecutionContext()?;
            if context.extensionOwner == crate::services::ProviderRuntimeSupportService::MODEL_CONFIGURATION_OWNER {
                crate::services::ProviderRuntimeSupportService::validateNativeModelExecutionData(
                    &context.executionData, context.callerParticipantId.as_deref(),
                )?;
            } else {
                Self::requireExecutionOwner(manager, &context.extensionOwner)?;
            }
        }
        Ok(())
    }

    /// Projects only the receiving registered owner's namespace; non-participation is explicit null.
    pub fn executionContextForOwner(
        manager: &RuntimePackageManager,
        context: Option<&ToolRuntimeContext>,
        registeredOwner: &str,
    ) -> Result<Value, String> {
        Self::requireExecutionOwner(manager, registeredOwner)?;
        Self::validateExecutionContext(manager, context)?;
        match context {
            Some(context) => {
                let executionData = if context.extensionOwner == registeredOwner {
                    Value::Object(context.executionData.clone())
                } else {
                    Value::Null
                };
                Ok(serde_json::json!({
                    "chatId": context.callerChatId,
                    "participantId": context.callerParticipantId,
                    "extensionOwner": registeredOwner,
                    "executionData": executionData,
                }))
            }
            None => Ok(Value::Null),
        }
    }

    /// Registers tool lifecycle hooks for one application runtime.
    /// Installs this runtime's lifecycle listener into its own tool handler.
    ///
    /// Dispatch iterates the runtime's own committed package containers, so every
    /// application runtime in the process installs this listener into its own handler.
    pub fn register(runtime: ToolPkgBridgeRuntime) {
        let mut handler = runtime.tool_handler();
        handler.addToolHook(Arc::new(ToolLifecycleBridge { runtime }));
    }
}

struct ToolLifecycleBridge {
    runtime: ToolPkgBridgeRuntime,
}

impl AIToolHook for ToolLifecycleBridge {
    fn id(&self) -> &str {
        "builtin.toolpkg.tool-lifecycle-bridge"
    }

    fn onToolCallRequested(&self, tool: &AITool) {
        deliver(
            &self.runtime,
            "tool_call_requested",
            build_base_payload(tool),
        );
    }

    /// Awaits enabled owner-isolated policies and propagates invoked failures without converting them to denials.
    fn onToolCallInterceptAsync<'a>(
        &'a self,
        tool: &'a AITool,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<AIToolHookDecision, String>> + Send + 'a>> {
        let executionContext = ToolExecutionManager::currentToolRuntimeContext();
        Box::pin(async move {
            let manager = RuntimePackageManager::readySnapshot(
                self.runtime.tool_handler().getOrCreatePackageManager(),
            )
            .await?;
            ToolPkgToolLifecycleBridge::validateExecutionContext(
                &manager,
                executionContext.as_ref(),
            )?;
            let timeoutSeconds = ApiPreferences::withStorage(manager.storageHost())
                .getToolPkgPreHookTimeoutSeconds()
                .map_err(|error| error.to_string())?;
            for container in manager.getEnabledToolPkgContainerRuntimes() {
                let ownerContext = ToolPkgToolLifecycleBridge::executionContextForOwner(
                    &manager, executionContext.as_ref(), &container.packageName,
                )?;
                let budget = super::ToolPkgPreHookTimeout::ToolPkgPreHookTimeout::fromSeconds(timeoutSeconds);
                for hook in container.toolLifecycleHooks {
                    let mut payload = build_base_payload(tool);
                    payload["runtimeContext"] = ownerContext.clone();
                    let raw = super::ToolPkgPreHookTimeout::ToolPkgPreHookTimeout::runHook(
                        Some(&budget), &manager, &container.packageName, &hook.function,
                        TOOLPKG_EVENT_TOOL_LIFECYCLE, "tool_call_intercept", &hook.id,
                        hook.functionSource.as_deref(), payload,
                    ).await?;
                    let decision = decode_intercept_result(raw)?;
                    if let AIToolHookDecision::Block(_) = decision {
                        return Ok(decision);
                    }
                }
            }
            Ok(AIToolHookDecision::Allow)
        })
    }

    fn onToolPermissionChecked(&self, tool: &AITool, granted: bool, reason: Option<&str>) {
        let mut payload = build_base_payload(tool);
        payload["granted"] = Value::Bool(granted);
        payload["reason"] = reason
            .map(|value| Value::String(value.to_string()))
            .unwrap_or(Value::Null);
        deliver(&self.runtime, "tool_permission_checked", payload);
    }

    fn onToolExecutionStarted(&self, tool: &AITool) {
        deliver(
            &self.runtime,
            "tool_execution_started",
            build_base_payload(tool),
        );
    }

    fn onToolExecutionResult(&self, tool: &AITool, result: &ToolResult) {
        let mut payload = build_base_payload(tool);
        payload["success"] = Value::Bool(result.success);
        payload["errorMessage"] = result
            .error
            .as_ref()
            .map(|value| Value::String(value.clone()))
            .unwrap_or(Value::Null);
        payload["resultText"] = Value::String(result.result.toString());
        payload["resultJson"] =
            serde_json::from_str::<Value>(&result.result.toJson()).unwrap_or(Value::Null);
        deliver(&self.runtime, "tool_execution_result", payload);
    }

    fn onToolExecutionError(&self, tool: &AITool, message: &str) {
        let mut payload = build_base_payload(tool);
        payload["success"] = Value::Bool(false);
        payload["errorMessage"] = Value::String(message.to_string());
        deliver(&self.runtime, "tool_execution_error", payload);
    }

    fn onToolExecutionFinished(&self, tool: &AITool) {
        deliver(
            &self.runtime,
            "tool_execution_finished",
            build_base_payload(tool),
        );
    }
}

/// Serializes actual tool arguments and their host-owned chat execution context.
fn build_base_payload(tool: &AITool) -> Value {
    let parameters = tool
        .parameters
        .iter()
        .map(|parameter| {
            (
                parameter.name.clone(),
                Value::String(parameter.value.clone()),
            )
        })
        .collect::<serde_json::Map<_, _>>();
    serde_json::json!({
        "toolName": tool.name,
        "parameters": parameters,
        "description": null
    })
}

#[path = "observer_lanes.rs"]
mod observer_lanes;
#[path = "tool_observers.rs"]
mod tool_observers;

/// Delivers lifecycle notifications to their actual registered main-runtime handlers.
fn deliver(runtime: &ToolPkgBridgeRuntime, eventName: &str, eventPayload: Value) {
    static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    let notificationId = NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let payloadBytes = tool_observers::payload_bytes(&eventPayload);
    let Some(ingress) = tool_observers::reserve(payloadBytes, notificationId) else { return };
    let registry = runtime.tool_handler().getOrCreatePackageManager();
    let instance = Arc::as_ptr(&registry) as usize;
    let eventName = eventName.to_owned();
    // The shared pipeline enters this hook's scope before dispatching its notification.
    let invocationContext = ToolExecutionManager::currentToolInvocationContext()
        .expect("Tool lifecycle notifications require the native invocation context");
    let executionContext = invocationContext.turnSnapshot().cloned();
    let caller = invocationContext.clone();
    super::ToolPkgHookBridgeSupport::scheduleToolPkgNotification(
        "operit-toolpkg-notification",
        move || {
            Box::pin(invocationContext.scope(async move {
                let _reservation = ingress;
                let eventName = &eventName;
                let manager = match RuntimePackageManager::readySnapshot(
                    registry.clone(),
                ).await {
                    Ok(manager) => manager,
                    Err(error) => {
                        ChainLogger::error(PLUGIN_CHAIN, "plugin.toolpkg.tool_lifecycle.snapshot.error", &[("error", error)]);
                        return;
                    }
                };
                let hooks = manager.getEnabledToolPkgContainerRuntimes().into_iter()
                    .flat_map(|container| container.toolLifecycleHooks.into_iter().map(move |hook| ToolPkgToolLifecycleHookRegistration {
                        containerPackageName: container.packageName.clone(),
                        hookId: hook.id,
                        functionName: hook.function,
                        functionSource: hook.functionSource,
                    }));
                let generation = manager.observer_registry_generation();
                let shared = Arc::new(eventPayload);
                for hook in hooks {
                    let ownerContext = match ToolPkgToolLifecycleBridge::executionContextForOwner(
                        &manager, executionContext.as_ref(), &hook.containerPackageName,
                    ) {
                        Ok(context) => context,
                        Err(error) => {
                            ChainLogger::error(PLUGIN_CHAIN, "plugin.toolpkg.tool_lifecycle.context.error", &[("error", error)]);
                            return;
                        }
                    };
                    let bytes = payloadBytes.saturating_add(tool_observers::payload_bytes(&ownerContext))
                        .saturating_add(hook.functionSource.as_ref().map_or(0, String::len));
                    let data = shared.clone();
                    let event = eventName.to_owned();
                    let registry = registry.clone();
                    let context = caller.clone();
                    tool_observers::enqueue(instance, hook.containerPackageName.clone(), notificationId, bytes, move || {
                        Box::pin(context.scope(async move {
                            let eventName = &event;
                            let manager = match RuntimePackageManager::readySnapshot(registry).await {
                                Ok(manager) => manager,
                                Err(error) => {
                                    ChainLogger::error(PLUGIN_CHAIN, "plugin.toolpkg.observer.snapshot.error", &[("error", error)]);
                                    return;
                                }
                            };
                            if manager.observer_registry_generation() != generation
                                || !manager.getEnabledToolPkgContainerRuntimes().iter().any(|r| {
                                    r.packageName == hook.containerPackageName && r.toolLifecycleHooks.iter().any(|h| {
                                        h.id == hook.hookId && h.function == hook.functionName && h.functionSource == hook.functionSource
                                    })
                                })
                            {
                                ChainLogger::error(PLUGIN_CHAIN, "plugin.toolpkg.observer.stale", &[("id", notificationId.to_string())]);
                                return;
                            }
                            let mut payload = (*data).clone();
                            payload["runtimeContext"] = ownerContext;
                            ChainLogger::verbose_with_level(
                                PLUGIN_CHAIN,
                                "plugin.toolpkg.tool_lifecycle.run.start",
                                &[
                                    ("event", eventName.to_string()),
                                    ("package", hook.containerPackageName.clone()),
                                    ("hookId", hook.hookId.clone()),
                                    ("function", hook.functionName.clone()),
                                ],
                                operit_util::AppLogger::VERBOSE_LEVEL_3,
                            );
                            match manager
                                .runToolPkgMainHook(
                                    &hook.containerPackageName,
                                    &hook.functionName,
                                    TOOLPKG_EVENT_TOOL_LIFECYCLE,
                                    Some(eventName),
                                    Some(&hook.hookId),
                                    hook.functionSource.as_deref(),
                                    payload,
                                    None,
                                    None,
                                    None,
                                )
                                .await
                            {
                                Ok(_) => ChainLogger::verbose_with_level(
                                    PLUGIN_CHAIN,
                                    "plugin.toolpkg.tool_lifecycle.run.done",
                                    &[
                                        ("event", eventName.to_string()),
                                        ("package", hook.containerPackageName.clone()),
                                        ("hookId", hook.hookId.clone()),
                                    ],
                                    operit_util::AppLogger::VERBOSE_LEVEL_3,
                                ),
                                Err(error) => ChainLogger::error(
                                    PLUGIN_CHAIN,
                                    "plugin.toolpkg.tool_lifecycle.run.error",
                                    &[
                                        ("event", eventName.to_string()),
                                        ("package", hook.containerPackageName.clone()),
                                        ("hookId", hook.hookId.clone()),
                                        ("function", hook.functionName.clone()),
                                        ("error", error),
                                    ],
                                ),
                            }
                        }))
                    });
                }
            }))
        },
    );
}

/// Decodes an explicit SDK interception result and rejects malformed output rather than permitting it.
fn decode_intercept_result(raw: Option<String>) -> Result<AIToolHookDecision, String> {
    let Some(raw) = raw else {
        return Ok(AIToolHookDecision::Allow);
    };
    // The native JS completion ABI encodes a void return as an empty string.
    if raw.is_empty() {
        return Ok(AIToolHookDecision::Allow);
    }
    let value: Value = serde_json::from_str(&raw).map_err(|error| error.to_string())?;
    if value.is_null() {
        return Ok(AIToolHookDecision::Allow);
    }
    let object = value.as_object().ok_or_else(|| {
        "Tool lifecycle interception result must be an object or void".to_string()
    })?;
    match object.get("action").and_then(Value::as_str) {
        Some("allow") => Ok(AIToolHookDecision::Allow),
        Some("block") => {
            let reason = object
                .get("reason")
                .and_then(Value::as_str)
                .filter(|reason| !reason.trim().is_empty())
                .ok_or_else(|| {
                    "Blocked tool lifecycle result requires a nonblank reason".to_string()
                })?;
            Ok(AIToolHookDecision::Block(reason.to_string()))
        }
        _ => Err("Tool lifecycle interception action must be exactly allow or block".to_string()),
    }
}

#[cfg(test)]
mod interception_tests {
    use super::*;
    /// Accepts the actual native void encoding without treating malformed decisions as success.
    #[test]
    fn permits_native_void_interception_results() {
        for raw in [None, Some(String::new()), Some("null".to_string()), Some(r#"{"action":"allow"}"#.to_string())] {
            assert!(matches!(decode_intercept_result(raw), Ok(AIToolHookDecision::Allow)));
        }
        assert!(decode_intercept_result(Some(" ".to_string())).is_err());
    }

    /// Verifies malformed or incomplete decisions do not silently allow execution.
    #[test]
    fn rejects_malformed_interception_decisions() {
        for raw in [
            "not-json",
            "17",
            "{}",
            r#"{"action":"BLOCK","reason":"denied"}"#,
            r#"{"action":"block"}"#,
        ] {
            assert!(decode_intercept_result(Some(raw.to_string())).is_err());
        }
    }
    /// Preserves the exact plugin-provided denial message.
    #[test]
    fn preserves_interception_reason() {
        let decision = decode_intercept_result(Some(
            r#"{"action":"block","reason":" exact failure "}"#.to_string(),
        ))
        .unwrap();
        assert!(
            matches!(decision, AIToolHookDecision::Block(reason) if reason == " exact failure ")
        );
    }
}
