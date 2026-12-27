use crate::plugins::PluginSnapshot::PluginSnapshot;
use std::sync::Arc;

use serde_json::Value;

use crate::plugins::toolpkg::ToolPkgHookBridgeSupport::ToolPkgBridgeRuntime;
use super::ToolPkgToolLifecycleBridge::ToolPkgToolLifecycleBridge;
use crate::plugins::toolpkg::ToolPkgPreHookTimeout::ToolPkgPreHookTimeout;
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_plugin_sdk::toolpkg::ToolPkgCommonPluginConstants::{
    TOOLPKG_EVENT_PROMPT_ESTIMATE_FINALIZE, TOOLPKG_EVENT_PROMPT_ESTIMATE_HISTORY,
    TOOLPKG_EVENT_PROMPT_FINALIZE, TOOLPKG_EVENT_PROMPT_HISTORY, TOOLPKG_EVENT_PROMPT_INPUT,
    TOOLPKG_EVENT_SYSTEM_PROMPT_COMPOSE, TOOLPKG_EVENT_TOOL_PROMPT_COMPOSE,
};
use operit_plugin_sdk::toolpkg::ToolPkgHooks::{
    decodeToolPkgHookResult, ToolPkgPromptHookRegistration,
};
use operit_plugin_sdk::toolpkg::ToolPkgParser::ToolPkgContainerRuntime;
use operit_providers::chat::hooks::PromptHookRegistry::{
    PromptEstimateFinalizeHook, PromptEstimateHistoryHook, PromptFinalizeHook, PromptHistoryHook,
    PromptHookContext, PromptHookMutation, PromptHookRegistry, PromptInputHook,
    SystemPromptComposeHook, ToolPromptComposeHook, ToolPromptHookFuture,
};
use operit_tools::ToolExecutionManager::ToolExecutionManager;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use operit_util::ChainLogger::{self, PLUGIN_CHAIN};

/// Shared hook lists owned by one application runtime's prompt bridge.
///
/// Each assembled runtime carries its own lists, so a second runtime in the same process
/// syncs and dispatches only its own committed package catalog.
#[derive(Clone, Default)]
pub struct ToolPkgPromptHookLists {
    promptInput: Arc<PluginSnapshot<Vec<ToolPkgPromptHookRegistration>>>,
    promptHistory: Arc<PluginSnapshot<Vec<ToolPkgPromptHookRegistration>>>,
    promptEstimateHistory: Arc<PluginSnapshot<Vec<ToolPkgPromptHookRegistration>>>,
    systemPromptCompose: Arc<PluginSnapshot<Vec<ToolPkgPromptHookRegistration>>>,
    toolPromptCompose: Arc<PluginSnapshot<Vec<ToolPkgPromptHookRegistration>>>,
    promptFinalize: Arc<PluginSnapshot<Vec<ToolPkgPromptHookRegistration>>>,
    promptEstimateFinalize: Arc<PluginSnapshot<Vec<ToolPkgPromptHookRegistration>>>,
}

/// One application runtime's bridge across all ToolPkg prompt hook families.
#[derive(Clone)]
struct PromptHookBridge {
    runtime: ToolPkgBridgeRuntime,
    lists: ToolPkgPromptHookLists,
}

pub struct ToolPkgPromptHookBridge;

impl ToolPkgPromptHookBridge {
    /// Registers prompt hooks for one application runtime into its own hook registry.
    ///
    /// Returns the shared lists that the runtime's package catalog listener keeps fresh.
    pub fn register(
        promptHooks: &Arc<PromptHookRegistry>,
        runtime: ToolPkgBridgeRuntime,
    ) -> ToolPkgPromptHookLists {
        let lists = ToolPkgPromptHookLists::default();
        let bridge = PromptHookBridge {
            runtime,
            lists: lists.clone(),
        };
        promptHooks.registerPromptInputHook(Arc::new(BridgeInput(bridge.clone())));
        promptHooks.registerPromptHistoryHook(Arc::new(BridgeHistory(bridge.clone())));
        promptHooks.registerPromptEstimateHistoryHook(Arc::new(BridgeEstimateHistory(
            bridge.clone(),
        )));
        promptHooks.registerSystemPromptComposeHook(Arc::new(BridgeSystemCompose(
            bridge.clone(),
        )));
        promptHooks.registerToolPromptComposeHook(Arc::new(BridgeToolCompose(bridge.clone())));
        promptHooks.registerPromptFinalizeHook(Arc::new(BridgeFinalize(bridge.clone())));
        promptHooks.registerPromptEstimateFinalizeHook(Arc::new(BridgeEstimateFinalize(bridge)));
        lists
    }

    /// Synchronizes one application's bridge lists from its committed package catalog.
    #[allow(non_snake_case)]
    pub fn syncToolPkgRegistrations(
        lists: &ToolPkgPromptHookLists,
        activeContainers: &[ToolPkgContainerRuntime],
    ) {
        replace_hooks(
            &lists.promptInput,
            activeContainers
                .iter()
                .flat_map(|container| registrations(container, &container.promptInputHooks))
                .collect(),
        );
        replace_hooks(
            &lists.promptHistory,
            activeContainers
                .iter()
                .flat_map(|container| registrations(container, &container.promptHistoryHooks))
                .collect(),
        );
        replace_hooks(
            &lists.promptEstimateHistory,
            activeContainers
                .iter()
                .flat_map(|container| {
                    registrations(container, &container.promptEstimateHistoryHooks)
                })
                .collect(),
        );
        replace_hooks(
            &lists.systemPromptCompose,
            activeContainers
                .iter()
                .flat_map(|container| registrations(container, &container.systemPromptComposeHooks))
                .collect(),
        );
        replace_hooks(
            &lists.toolPromptCompose,
            activeContainers
                .iter()
                .flat_map(|container| registrations(container, &container.toolPromptComposeHooks))
                .collect(),
        );
        replace_hooks(
            &lists.promptFinalize,
            activeContainers
                .iter()
                .flat_map(|container| registrations(container, &container.promptFinalizeHooks))
                .collect(),
        );
        replace_hooks(
            &lists.promptEstimateFinalize,
            activeContainers
                .iter()
                .flat_map(|container| {
                    registrations(container, &container.promptEstimateFinalizeHooks)
                })
                .collect(),
        );
    }
}

/// Binds one application runtime's chat hook bridges to its own registries and package catalog.
///
/// Every `OperitApplication` calls this once, so each runtime syncs its committed catalog
/// into its own lists and dispatches through its own registries only.
pub fn bindApplicationChatHookBridges(
    runtime: ToolPkgBridgeRuntime,
    runtimeContext: &operit_providers::runtime_support::ProviderRuntimeContext,
) {
    let lists = ToolPkgPromptHookBridge::register(&runtimeContext.prompt_hooks(), runtime.clone());
    let summaryHooks = super::ToolPkgSummaryHookBridge::ToolPkgSummaryHookBridge::register(
        &runtimeContext.summary_hooks(),
        runtime.clone(),
    );
    super::ToolPkgToolLifecycleBridge::ToolPkgToolLifecycleBridge::register(runtime.clone());
    super::ToolPkgChatMessageHookBridge::ToolPkgChatMessageHookBridge::register(runtime.clone());
    super::ToolPkgChatRuntimeHookBridge::ToolPkgChatRuntimeHookBridge::register(runtime.clone());
    super::ToolPkgChatResponseHookBridge::ToolPkgChatResponseHookBridge::register(runtime.clone());
    super::ToolPkgChatInputHookBridge::ToolPkgChatInputHookBridge::register(runtime.clone());
    super::ToolPkgMessageTransformBridge::ToolPkgMessageTransformBridge::register(runtime.clone());
    super::ToolPkgChatViewHookBridge::ToolPkgChatViewHookBridge::register(runtime.clone());
    super::ToolPkgInputMenuToggleBridge::ToolPkgInputMenuToggleBridge::register(runtime.clone());
    super::ToolPkgChatComposerSlotBridge::ToolPkgChatComposerSlotBridge::register(runtime.clone());
    super::ToolPkgXmlRenderBridge::ToolPkgXmlRenderBridge::register(runtime.clone());
    super::ToolPkgMessageProcessingBridge::ToolPkgMessageProcessingBridge::register(runtime.clone());
    super::ToolPkgAppLifecycleHookBridge::ToolPkgAppLifecycleHookBridge::register(runtime.clone());
    super::ToolPkgHostEventHookBridge::ToolPkgHostEventHookBridge::register(runtime.clone());
    super::ToolPkgManifestExtensionBridge::ToolPkgManifestExtensionBridge::register(runtime.clone());
    let handler = runtime.tool_handler();
    let manager = runtime.package_manager();
    let syncRuntime = runtime.clone();
    manager.addToolPkgRuntimeChangeListener(Arc::new(move |activeContainers| {
        ToolPkgPromptHookBridge::syncToolPkgRegistrations(&lists, &activeContainers);
        super::ToolPkgSummaryHookBridge::ToolPkgSummaryHookBridge::syncToolPkgRegistrations(
            &summaryHooks,
            &activeContainers,
        );
        super::ToolPkgChatMessageHookBridge::ToolPkgChatMessageHookBridge::syncToolPkgRegistrations(
            &handler,
            &activeContainers,
        );
        super::ToolPkgChatRuntimeHookBridge::ToolPkgChatRuntimeHookBridge::syncToolPkgRegistrations(
            &handler,
            &activeContainers,
        );
        super::ToolPkgMessageTransformBridge::ToolPkgMessageTransformBridge::syncToolPkgRegistrations(
            &handler,
            &activeContainers,
        );
        super::ToolPkgChatViewHookBridge::ToolPkgChatViewHookBridge::syncAndReplayToolPkgRegistrations(
            &syncRuntime,
            &activeContainers,
        );
        super::ToolPkgInputMenuToggleBridge::ToolPkgInputMenuToggleBridge::syncToolPkgRegistrations(
            &handler,
            &activeContainers,
        );
        super::ToolPkgChatComposerSlotBridge::ToolPkgChatComposerSlotBridge::syncToolPkgRegistrations(
            &handler,
            &activeContainers,
        );
        super::ToolPkgXmlRenderBridge::ToolPkgXmlRenderBridge::syncToolPkgRegistrations(
            &handler,
            &activeContainers,
        );
        super::ToolPkgMessageProcessingBridge::ToolPkgMessageProcessingBridge::syncToolPkgRegistrations(
            &handler,
            &activeContainers,
        );
    }));
}

/// Stores prompt hooks in the committed scope and user order.
fn replace_hooks(
    target: &PluginSnapshot<Vec<ToolPkgPromptHookRegistration>>,
    updated: Vec<ToolPkgPromptHookRegistration>,
) {
    target.replace(updated);
}

/// Expands one owner's prompt hooks in manifest order.
fn registrations(
    container: &ToolPkgContainerRuntime,
    hooks: &[operit_plugin_sdk::toolpkg::ToolPkgParser::ToolPkgFunctionHookRuntime],
) -> Vec<ToolPkgPromptHookRegistration> {
    hooks
        .iter()
        .map(|hook| ToolPkgPromptHookRegistration {
            containerPackageName: container.packageName.clone(),
            hookId: hook.id.clone(),
            functionName: hook.function.clone(),
            functionSource: hook.functionSource.clone(),
        })
        .collect()
}

macro_rules! prompt_bridge_family {
    ($family:ident, $trait_name:ident, $id:literal, $list:ident, $event:expr) => {
        struct $family(PromptHookBridge);

        impl $trait_name for $family {
            fn id(&self) -> &str {
                $id
            }

            /// Awaits the ToolPkg mutation on the Host-owned execution boundary.
            fn on_event_async<'a>(&'a self, context: &'a PromptHookContext) -> operit_providers::chat::hooks::PromptHookRegistry::PromptHookFuture<'a> {
                Box::pin(async move { dispatch_prompt_hooks(
                    &self.0.runtime,
                    &self.0.lists.$list,
                    $event,
                    context,
                ).await })
            }
        }
    };
}

prompt_bridge_family!(
    BridgeInput,
    PromptInputHook,
    "builtin.toolpkg.prompt-input-bridge",
    promptInput,
    TOOLPKG_EVENT_PROMPT_INPUT
);
prompt_bridge_family!(
    BridgeHistory,
    PromptHistoryHook,
    "builtin.toolpkg.prompt-history-bridge",
    promptHistory,
    TOOLPKG_EVENT_PROMPT_HISTORY
);
prompt_bridge_family!(
    BridgeEstimateHistory,
    PromptEstimateHistoryHook,
    "builtin.toolpkg.prompt-estimate-history-bridge",
    promptEstimateHistory,
    TOOLPKG_EVENT_PROMPT_ESTIMATE_HISTORY
);
prompt_bridge_family!(
    BridgeSystemCompose,
    SystemPromptComposeHook,
    "builtin.toolpkg.system-prompt-compose-bridge",
    systemPromptCompose,
    TOOLPKG_EVENT_SYSTEM_PROMPT_COMPOSE
);
prompt_bridge_family!(
    BridgeFinalize,
    PromptFinalizeHook,
    "builtin.toolpkg.prompt-finalize-bridge",
    promptFinalize,
    TOOLPKG_EVENT_PROMPT_FINALIZE
);
prompt_bridge_family!(
    BridgeEstimateFinalize,
    PromptEstimateFinalizeHook,
    "builtin.toolpkg.prompt-estimate-finalize-bridge",
    promptEstimateFinalize,
    TOOLPKG_EVENT_PROMPT_ESTIMATE_FINALIZE
);

struct BridgeToolCompose(PromptHookBridge);

impl ToolPromptComposeHook for BridgeToolCompose {
    /// Identifies the existing ToolPkg bridge for the real tool-prompt policy dispatcher.
    fn id(&self) -> &str {
        "builtin.toolpkg.tool-prompt-compose-bridge"
    }

    /// Awaits enabled owner-isolated policies and propagates any invoked handler failure.
    fn on_event_async<'a>(&'a self, context: &'a PromptHookContext) -> ToolPromptHookFuture<'a> {
        let executionContext = ToolExecutionManager::currentToolRuntimeContext();
        Box::pin(async move {
            let manager = RuntimePackageManager::readySnapshot(
                self.0.runtime.tool_handler().getOrCreatePackageManager(),
            )
            .await?;
            ToolPkgToolLifecycleBridge::validateExecutionContext(
                &manager,
                executionContext.as_ref(),
            )?;
            let budget = ToolPkgPreHookTimeout::forStage(&context.stage, &manager)?;
            let mut current = context.clone();
            let mut combined = PromptHookMutation::default();
            let mut changed = false;
            for container in manager.getEnabledToolPkgContainerRuntimes() {
                for hook in container.toolPromptComposeHooks {
                    let ownerContext = ToolPkgToolLifecycleBridge::executionContextForOwner(
                        &manager, executionContext.as_ref(), &container.packageName,
                    )?;
                    let mut payload = prompt_context_to_value(&current);
                    payload["metadata"]["executionContext"] = ownerContext;
                    let hook_run = ToolPkgPreHookTimeout::runHook(
                        budget.as_ref(),
                        &manager,
                        &container.packageName,
                        &hook.function,
                        TOOLPKG_EVENT_TOOL_PROMPT_COMPOSE,
                        &current.stage,
                        &hook.id,
                        hook.functionSource.as_deref(),
                        payload,
                    )
                    .await;
                    let raw = match hook_run {
                        Ok(raw) => raw,
                        Err(error) => {
                            ChainLogger::error(
                                PLUGIN_CHAIN,
                                "plugin.toolpkg.tool_prompt.run.error.isolated",
                                &[
                                    ("stage", current.stage.clone()),
                                    ("package", container.packageName.clone()),
                                    ("hookId", hook.id.clone()),
                                    ("error", error.clone()),
                                ],
                            );
                            super::ToolPkgHostEventHookBridge::ToolPkgHostEventHookBridge::publishNonFatalNotice(
                                &self.0.runtime,
                                "toolpkg_tool_prompt_hook",
                                &error,
                                Some(&container.packageName),
                                Some(&hook.id),
                                Some(&current.stage),
                            );
                            continue;
                        }
                    };
                    if let Some(mutation) = decode_tool_prompt_policy_result(raw)? {
                        apply_prompt_mutation(&mut current, mutation.clone());
                        merge_prompt_mutation(&mut combined, mutation);
                        changed = true;
                    }
                }
            }
            Ok(if changed { Some(combined) } else { None })
        })
    }
}

/// Strictly decodes an invoked tool policy without converting malformed fields into absent mutations.
pub(super) fn decode_tool_prompt_policy_result(raw: Option<String>) -> Result<Option<PromptHookMutation>, String> {
    let Some(raw) = raw else { return Ok(None); };
    // The JavaScript engine encodes a valid undefined/void hook result as an empty string.
    if raw.is_empty() { return Ok(None); }
    let value: Value = serde_json::from_str(&raw).map_err(|error| error.to_string())?;
    match value {
        Value::Null => Ok(None),
        Value::String(prompt) => Ok(Some(PromptHookMutation {
            tool_prompt: Some(prompt), ..PromptHookMutation::default()
        })),
        Value::Object(mut object) => {
            let mut mutation = PromptHookMutation::default();
            for (key, target) in [
                ("rawInput", &mut mutation.raw_input),
                ("processedInput", &mut mutation.processed_input),
                ("systemPrompt", &mut mutation.system_prompt),
                ("toolPrompt", &mut mutation.tool_prompt),
            ] {
                if let Some(value) = object.remove(key) {
                    *target = Some(serde_json::from_value::<String>(value).map_err(|error| format!("Tool-prompt policy {key}: {error}"))?);
                }
            }
            if let Some(value) = object.remove("availableTools") {
                mutation.available_tools = Some(serde_json::from_value(value).map_err(|error| format!("Tool-prompt policy availableTools: {error}"))?);
            }
            if let Some(value) = object.remove("chatHistory") {
                mutation.chat_history = Some(serde_json::from_value(value).map_err(|error| format!("Tool-prompt policy chatHistory: {error}"))?);
            }
            if let Some(value) = object.remove("preparedHistory") {
                mutation.prepared_history = Some(serde_json::from_value(value).map_err(|error| format!("Tool-prompt policy preparedHistory: {error}"))?);
            }
            if let Some(value) = object.remove("metadata") {
                mutation.metadata = serde_json::from_value(value).map_err(|error| format!("Tool-prompt policy metadata: {error}"))?;
                if mutation.metadata.contains_key("executionContext") {
                    return Err("Tool-prompt policy cannot replace its authenticated executionContext".to_string());
                }
            }
            Ok(Some(mutation))
        }
        _ => Err("Tool-prompt policy result must be a string, object, explicit null or void".to_string()),
    }
}

/// Runs prompt handlers under their declared stage policy and propagates failures.
async fn dispatch_prompt_hooks(
    runtime: &ToolPkgBridgeRuntime,
    hooks: &PluginSnapshot<Vec<ToolPkgPromptHookRegistration>>,
    event: &str,
    context: &PromptHookContext,
) -> Result<Option<PromptHookMutation>, String> {
    let snapshot = hooks
        .load().as_ref().clone();
    let mut current = context.clone();
    let mut mutation = PromptHookMutation::default();
    let mut changed = false;
    let package_manager = runtime.package_manager();
    let budget = ToolPkgPreHookTimeout::forStage(&context.stage, &package_manager)?;
    for hook in snapshot {
        ChainLogger::verbose_with_level(
            PLUGIN_CHAIN,
            "plugin.toolpkg.prompt.run.start",
            &[
                ("event", event.to_string()),
                ("stage", current.stage.clone()),
                ("package", hook.containerPackageName.clone()),
                ("hookId", hook.hookId.clone()),
                ("function", hook.functionName.clone()),
            ],
            operit_util::AppLogger::VERBOSE_LEVEL_3,
        );
        let hook_run = ToolPkgPreHookTimeout::runHook(
            budget.as_ref(),
            &package_manager,
            &hook.containerPackageName,
            &hook.functionName,
            event,
            &current.stage,
            &hook.hookId,
            hook.functionSource.as_deref(),
            prompt_context_to_value(&current),
        )
        .await;
        let raw = match hook_run {
            Ok(raw) => raw,
            Err(error) => {
                // One plugin's prompt hook failure (including script unavailable during reload)
                // must never abort the whole chat turn. Log, publish on generic notice bus, and continue.
                ChainLogger::error(
                    PLUGIN_CHAIN,
                    "plugin.toolpkg.prompt.run.error.isolated",
                    &[
                        ("event", event.to_string()),
                        ("stage", current.stage.clone()),
                        ("package", hook.containerPackageName.clone()),
                        ("hookId", hook.hookId.clone()),
                        ("error", error.clone()),
                    ],
                );
                super::ToolPkgHostEventHookBridge::ToolPkgHostEventHookBridge::publishNonFatalNotice(
                    runtime,
                    "toolpkg_prompt_hook",
                    &error,
                    Some(&hook.containerPackageName),
                    Some(&hook.hookId),
                    Some(&current.stage),
                );
                continue;
            }
        };
        let result = decodeToolPkgHookResult(raw);
        if let Some(next_mutation) = parse_prompt_hook_result(event, result.as_ref(), &current) {
            apply_prompt_mutation(&mut current, next_mutation.clone());
            merge_prompt_mutation(&mut mutation, next_mutation);
            changed = true;
            ChainLogger::verbose_with_level(
                PLUGIN_CHAIN,
                "plugin.toolpkg.prompt.run.changed",
                &[
                    ("event", event.to_string()),
                    ("stage", current.stage.clone()),
                    ("package", hook.containerPackageName.clone()),
                    ("hookId", hook.hookId.clone()),
                ],
                operit_util::AppLogger::VERBOSE_LEVEL_3,
            );
        } else {
            ChainLogger::verbose_with_level(
                PLUGIN_CHAIN,
                "plugin.toolpkg.prompt.run.done",
                &[
                    ("event", event.to_string()),
                    ("stage", current.stage.clone()),
                    ("package", hook.containerPackageName.clone()),
                    ("hookId", hook.hookId.clone()),
                    ("changed", ChainLogger::boolField(false)),
                ],
                operit_util::AppLogger::VERBOSE_LEVEL_3,
            );
        }
    }
    Ok(if changed { Some(mutation) } else { None })
}

/// Serializes prompt histories and omits absent optional fields for the plugin SDK contract.
fn prompt_context_to_value(context: &PromptHookContext) -> Value {
    let mut payload = serde_json::json!({
        "stage": context.stage,
        "chatId": context.chat_id,
        "workspacePath": context.metadata.get("workspacePath").cloned(),
        "functionType": context.function_type,
        "promptFunctionType": context.prompt_function_type,
        "useEnglish": context.use_english,
        "rawInput": context.raw_input,
        "processedInput": context.processed_input,
        "chatHistory": context.chat_history,
        "preparedHistory": context.prepared_history,
        "systemPrompt": context.system_prompt,
        "toolPrompt": context.tool_prompt,
        "modelParameters": context.model_parameters,
        "availableTools": context.available_tools,
        "metadata": context.metadata
    });
    payload.as_object_mut().expect("prompt payload must be an object")
        .retain(|_, value| !value.is_null());
    payload
}

#[cfg(test)]
mod payload_tests {
    use super::*;

    /// Preserves complete prompt turns across the plugin payload and mutation boundary.
    #[test]
    fn prompt_histories_round_trip_through_plugin_payload() {
        let context = PromptHookContext {
            chat_history: vec![
                PromptTurn::new(PromptTurnKind::SWITCH, "desktop → phone"),
                PromptTurn::new(PromptTurnKind::USER, "Design login"),
            ],
            prepared_history: vec![PromptTurn::new(PromptTurnKind::SYSTEM, "Plan instructions")],
            ..PromptHookContext::default()
        };
        let payload = prompt_context_to_value(&context);
        let mutation = parse_prompt_object_result(payload.as_object().unwrap(), false);
        assert_eq!(mutation.chat_history.unwrap(), context.chat_history);
        assert_eq!(mutation.prepared_history.unwrap(), context.prepared_history);
        assert!(payload.get("promptFunctionType").is_none());
        assert!(payload.get("functionType").is_none());

        let explicit = PromptHookContext {
            prompt_function_type: Some("VOICE".to_string()),
            use_english: Some(false),
            ..context
        };
        let payload = prompt_context_to_value(&explicit);
        assert_eq!(payload["promptFunctionType"], "VOICE");
        assert_eq!(payload["useEnglish"], false);
    }

    /// Surfaces the workspace path carried in hook metadata as a top-level payload field.
    #[test]
    fn prompt_payload_promotes_workspace_path_from_metadata() {
        let mut context = PromptHookContext::default();
        assert!(prompt_context_to_value(&context).get("workspacePath").is_none());

        context.metadata.insert(
            "workspacePath".to_string(),
            serde_json::json!("/tmp/workspace"),
        );
        let payload = prompt_context_to_value(&context);
        assert_eq!(payload["workspacePath"], "/tmp/workspace");
        assert_eq!(payload["metadata"]["workspacePath"], "/tmp/workspace");
    }

    /// Lets plugins clear complete fields while retaining exact whitespace and omitted fields.
    #[test]
    fn explicit_empty_prompt_replacements_are_not_omissions() {
        let empty = parse_prompt_object_result(&serde_json::json!({
            "rawInput": "", "processedInput": "", "systemPrompt": "", "toolPrompt": " \n"
        }).as_object().unwrap(), false);
        assert_eq!(empty.raw_input.as_deref(), Some(""));
        assert_eq!(empty.processed_input.as_deref(), Some(""));
        assert_eq!(empty.system_prompt.as_deref(), Some(""));
        assert_eq!(empty.tool_prompt.as_deref(), Some(" \n"));
        let omitted = parse_prompt_object_result(&serde_json::Map::new(), false);
        assert!(omitted.processed_input.is_none());
        for event in [TOOLPKG_EVENT_PROMPT_INPUT, TOOLPKG_EVENT_PROMPT_FINALIZE,
            TOOLPKG_EVENT_PROMPT_ESTIMATE_FINALIZE] {
            assert_eq!(parse_prompt_string_result(event, "").unwrap().processed_input.as_deref(), Some(""));
        }
    }

    /// Accepts request parameter replacements only from finalize-stage results.
    #[test]
    fn model_params_replace_only_finalize_results() {
        let object = serde_json::json!({
            "modelParams": [ { "id": "temperature", "currentValue": 0.7 } ]
        });
        let finalize = parse_prompt_object_result(object.as_object().unwrap(), true);
        let replaced = finalize.model_parameters.expect("finalize keeps modelParams");
        assert_eq!(replaced.len(), 1);
        assert_eq!(replaced[0]["id"], "temperature");
        assert_eq!(replaced[0]["currentValue"], 0.7);

        let ignored = parse_prompt_object_result(object.as_object().unwrap(), false);
        assert!(ignored.model_parameters.is_none());
    }
}

/// Decodes a mutation while preserving explicit empty text replacements.
fn parse_prompt_hook_result(
    event: &str,
    decoded: Option<&Value>,
    context: &PromptHookContext,
) -> Option<PromptHookMutation> {
    match decoded? {
        Value::String(value) => parse_prompt_string_result(event, value),
        Value::Array(values) => parse_prompt_array_result(event, values, context),
        Value::Object(object) => {
            // Only finalize stages own the request parameter override so other
            // hook families cannot claim an edit that never reaches the request.
            let allow_model_parameters = matches!(
                event,
                TOOLPKG_EVENT_PROMPT_FINALIZE | TOOLPKG_EVENT_PROMPT_ESTIMATE_FINALIZE
            );
            Some(parse_prompt_object_result(object, allow_model_parameters))
        }
        _ => None,
    }
}

/// Maps a string result to the text field owned by the current hook family.
fn parse_prompt_string_result(event: &str, value: &str) -> Option<PromptHookMutation> {
    let mut mutation = PromptHookMutation::default();
    match event {
        TOOLPKG_EVENT_PROMPT_INPUT
        | TOOLPKG_EVENT_PROMPT_FINALIZE
        | TOOLPKG_EVENT_PROMPT_ESTIMATE_FINALIZE => {
            mutation.processed_input = Some(value.to_string());
        }
        TOOLPKG_EVENT_SYSTEM_PROMPT_COMPOSE => {
            mutation.system_prompt = Some(value.to_string());
        }
        TOOLPKG_EVENT_TOOL_PROMPT_COMPOSE => {
            mutation.tool_prompt = Some(value.to_string());
        }
        _ => return None,
    }
    Some(mutation)
}

fn parse_prompt_array_result(
    event: &str,
    values: &[Value],
    context: &PromptHookContext,
) -> Option<PromptHookMutation> {
    let turns = parse_prompt_turns(values)?;
    let mut mutation = PromptHookMutation::default();
    match event {
        TOOLPKG_EVENT_PROMPT_HISTORY | TOOLPKG_EVENT_PROMPT_ESTIMATE_HISTORY => {
            if context.stage == "before_prepare_history" {
                mutation.chat_history = Some(turns);
            } else {
                mutation.prepared_history = Some(turns);
            }
        }
        TOOLPKG_EVENT_PROMPT_FINALIZE | TOOLPKG_EVENT_PROMPT_ESTIMATE_FINALIZE => {
            mutation.prepared_history = Some(turns);
        }
        _ => return None,
    }
    Some(mutation)
}

/// Distinguishes omitted fields from explicitly cleared fields.
fn parse_prompt_object_result(
    object: &serde_json::Map<String, Value>,
    allow_model_parameters: bool,
) -> PromptHookMutation {
    let mut mutation = PromptHookMutation::default();
    if let Some(value) = object
        .get("rawInput")
        .and_then(Value::as_str)
    {
        mutation.raw_input = Some(value.to_string());
    }
    if let Some(value) = object
        .get("processedInput")
        .and_then(Value::as_str)
    {
        mutation.processed_input = Some(value.to_string());
    }
    if let Some(Value::Array(values)) = object.get("chatHistory") {
        mutation.chat_history = parse_prompt_turns(values);
    }
    if let Some(Value::Array(values)) = object.get("preparedHistory") {
        mutation.prepared_history = parse_prompt_turns(values);
    }
    if let Some(value) = object
        .get("systemPrompt")
        .and_then(Value::as_str)
    {
        mutation.system_prompt = Some(value.to_string());
    }
    if let Some(value) = object
        .get("toolPrompt")
        .and_then(Value::as_str)
    {
        mutation.tool_prompt = Some(value.to_string());
    }
    if let Some(Value::Array(values)) = object.get("availableTools") {
        mutation.available_tools = Some(
            values
                .iter()
                .filter_map(|value| value.as_object().cloned())
                .map(|object| object.into_iter().collect())
                .collect(),
        );
    }
    if allow_model_parameters {
        if let Some(Value::Array(values)) = object.get("modelParams") {
            mutation.model_parameters = Some(
                values
                    .iter()
                    .filter_map(|value| value.as_object().cloned())
                    .map(|object| object.into_iter().collect())
                    .collect(),
            );
        }
    }
    if let Some(Value::Object(metadata)) = object.get("metadata") {
        mutation.metadata.extend(metadata.clone());
    }
    mutation
}

fn parse_prompt_turns(values: &[Value]) -> Option<Vec<PromptTurn>> {
    let mut turns = Vec::new();
    for value in values {
        let Some(object) = value.as_object() else {
            continue;
        };
        let Some(kind) = object
            .get("kind")
            .and_then(Value::as_str)
            .and_then(parse_prompt_turn_kind)
        else {
            continue;
        };
        let content = object
            .get("content")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let tool_name = object
            .get("toolName")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string);
        let metadata = object
            .get("metadata")
            .and_then(Value::as_object)
            .cloned()
            .map(|metadata| metadata.into_iter().collect())
            .unwrap_or_default();
        let parts = match object.get("parts") {
            Some(value) => serde_json::from_value(value.clone()).ok()?,
            None => Vec::new(),
        };
        turns.push(PromptTurn { parts,
            kind,
            content,
            tool_name,
            metadata,
        });
    }
    Some(turns)
}

fn parse_prompt_turn_kind(value: &str) -> Option<PromptTurnKind> {
    match value.trim().to_ascii_uppercase().as_str() {
        "SYSTEM" => Some(PromptTurnKind::SYSTEM),
        "USER" => Some(PromptTurnKind::USER),
        "ASSISTANT" => Some(PromptTurnKind::ASSISTANT),
        "TOOL_CALL" => Some(PromptTurnKind::TOOL_CALL),
        "TOOL_RESULT" => Some(PromptTurnKind::TOOL_RESULT),
        "SUMMARY" => Some(PromptTurnKind::SUMMARY),
        "SWITCH" => Some(PromptTurnKind::SWITCH),
        _ => None,
    }
}

fn merge_prompt_mutation(target: &mut PromptHookMutation, mutation: PromptHookMutation) {
    if mutation.raw_input.is_some() {
        target.raw_input = mutation.raw_input;
    }
    if mutation.processed_input.is_some() {
        target.processed_input = mutation.processed_input;
    }
    if mutation.chat_history.is_some() {
        target.chat_history = mutation.chat_history;
    }
    if mutation.prepared_history.is_some() {
        target.prepared_history = mutation.prepared_history;
    }
    if mutation.system_prompt.is_some() {
        target.system_prompt = mutation.system_prompt;
    }
    if mutation.tool_prompt.is_some() {
        target.tool_prompt = mutation.tool_prompt;
    }
    if mutation.available_tools.is_some() {
        target.available_tools = mutation.available_tools;
    }
    if mutation.model_parameters.is_some() {
        target.model_parameters = mutation.model_parameters;
    }
    if !mutation.metadata.is_empty() {
        target.metadata.extend(mutation.metadata);
    }
}

fn apply_prompt_mutation(current: &mut PromptHookContext, mutation: PromptHookMutation) {
    if let Some(raw_input) = mutation.raw_input {
        current.raw_input = Some(raw_input);
    }
    if let Some(processed_input) = mutation.processed_input {
        current.processed_input = Some(processed_input);
    }
    if let Some(chat_history) = mutation.chat_history {
        current.chat_history = chat_history;
    }
    if let Some(prepared_history) = mutation.prepared_history {
        current.prepared_history = prepared_history;
    }
    if let Some(system_prompt) = mutation.system_prompt {
        current.system_prompt = Some(system_prompt);
    }
    if let Some(tool_prompt) = mutation.tool_prompt {
        current.tool_prompt = Some(tool_prompt);
    }
    if let Some(available_tools) = mutation.available_tools {
        current.available_tools = available_tools;
    }
    if let Some(model_parameters) = mutation.model_parameters {
        current.model_parameters = model_parameters;
    }
    if !mutation.metadata.is_empty() {
        current.metadata.extend(mutation.metadata);
    }
}

#[cfg(test)]
mod tool_policy_result_tests {
    use super::decode_tool_prompt_policy_result;

    /// Keeps shared owners ahead of local owners even when their names sort in the opposite order.
    #[test]
    fn prompt_registration_preserves_committed_owner_order() {
        let owners = ["z.shared", "b.shared", "a.device"];
        let target = super::PluginSnapshot::new(Vec::new());
        super::replace_hooks(&target, owners.iter().map(|owner| {
            operit_plugin_sdk::toolpkg::ToolPkgHooks::ToolPkgPromptHookRegistration {
                containerPackageName: (*owner).into(), hookId: "compose".into(),
                functionName: "compose".into(), functionSource: None,
            }
        }).collect());
        let hooks = target.load();
        assert_eq!(hooks.iter().map(|hook| hook.containerPackageName.as_str()).collect::<Vec<_>>(), owners);
    }

    /// Rejects malformed invoked policies instead of treating invalid output as permission to continue.
    #[test]
    fn rejects_malformed_policy_results() {
        for raw in [
            " ", "not-json", "17", "true", "[]",
            r#"{"toolPrompt":null}"#,
            r#"{"availableTools":{}}"#,
            r#"{"availableTools":[17]}"#,
            r#"{"chatHistory":"invalid"}"#,
            r#"{"preparedHistory":[{"kind":"invalid"}]}"#,
            r#"{"metadata":null}"#,
            r#"{"metadata":{"executionContext":null}}"#,
        ] {
            assert!(decode_tool_prompt_policy_result(Some(raw.to_string())).is_err(), "{raw}");
        }
    }

    /// Distinguishes an explicit no-contribution result from valid exact JSON mutations.
    #[test]
    fn preserves_explicit_nonparticipation_and_exact_tool_mutations() {
        assert!(decode_tool_prompt_policy_result(None).unwrap().is_none());
        assert!(decode_tool_prompt_policy_result(Some(String::new())).unwrap().is_none());
        assert!(decode_tool_prompt_policy_result(Some("null".to_string())).unwrap().is_none());
        let mutation = decode_tool_prompt_policy_result(Some(r#"{"toolPrompt":" exact prompt ","availableTools":[]}"#.to_string())).unwrap().unwrap();
        assert_eq!(mutation.tool_prompt.as_deref(), Some(" exact prompt "));
        assert_eq!(mutation.available_tools, Some(Vec::new()));
    }
}
