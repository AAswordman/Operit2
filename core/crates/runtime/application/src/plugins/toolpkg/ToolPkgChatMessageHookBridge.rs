use crate::plugins::PluginSnapshot::PluginSnapshot;
use std::collections::HashMap;
use std::sync::{Arc};

use operit_model::ChatMessage::ChatMessage;
use operit_plugin_sdk::toolpkg::ToolPkgCommonPluginConstants::TOOLPKG_EVENT_CHAT_MESSAGE;
use operit_plugin_sdk::toolpkg::ToolPkgHooks::ToolPkgChatMessageHookRegistration;
use operit_plugin_sdk::toolpkg::ToolPkgParser::ToolPkgContainerRuntime;
use operit_tools::tools::AIToolHandler::AIToolHandler;
use operit_util::ChainLogger::{self, PLUGIN_CHAIN};
use serde_json::Value;

use crate::plugins::toolpkg::ToolPkgHookBridgeSupport::ToolPkgBridgeRuntime;

/// One application runtime's chat message persistence hooks and execution handle.
struct ChatMessageHookState {
    runtime: ToolPkgBridgeRuntime,
    hooks: PluginSnapshot<Vec<ToolPkgChatMessageHookRegistration>>,
}

/// Owner-keyed states so a second runtime in one process dispatches only its own hooks.
static CHAT_MESSAGE_STATES: PluginSnapshot<HashMap<usize, Arc<ChatMessageHookState>>> = PluginSnapshot::empty();

pub const CHAT_MESSAGE_EVENT_PERSISTED: &str = "message_persisted";

pub struct ToolPkgChatMessageHookBridge;

impl ToolPkgChatMessageHookBridge {
    /// Returns this runtime's state, if the runtime registered its hook bridge.
    fn stateFor(handler: &AIToolHandler) -> Option<Arc<ChatMessageHookState>> {
        let key = handler.registryKey();
        CHAT_MESSAGE_STATES.load()
            .get(&key)
            .cloned()
    }

    /// Registers chat message persistence hooks for one application runtime.
    pub fn register(runtime: ToolPkgBridgeRuntime) {
        let key = runtime.tool_handler().registryKey();
        let states = &CHAT_MESSAGE_STATES;
        states
            .insert(
                key,
                Arc::new(ChatMessageHookState {
                    runtime,
                    hooks: PluginSnapshot::new(Vec::new()),
                }),
            );
    }

    /// Synchronizes this runtime's chat message hook registrations from its own containers.
    #[allow(non_snake_case)]
    pub fn syncToolPkgRegistrations(
        handler: &AIToolHandler,
        activeContainers: &[ToolPkgContainerRuntime],
    ) {
        let Some(state) = Self::stateFor(handler) else {
            return;
        };
        let hooks = activeContainers
            .iter()
            .flat_map(|runtime| {
                runtime
                    .chatMessageHooks
                    .iter()
                    .map(|hook| ToolPkgChatMessageHookRegistration {
                        containerPackageName: runtime.packageName.clone(),
                        hookId: hook.id.clone(),
                        functionName: hook.function.clone(),
                        functionSource: hook.functionSource.clone(),
                    })
            })
            .collect::<Vec<_>>();
        state.hooks.replace(hooks);
    }

    /// Dispatches a notification after a chat message has been persisted through this runtime.
    #[allow(non_snake_case)]
    pub fn dispatchMessagePersisted(handler: &AIToolHandler, chatId: &str, message: &ChatMessage) {
        if !super::ToolPkgHookBridgeSupport::accepts_chat_payload(Some(chatId)) {
            return;
        }
        // Checkpoints save an unfinished response for recovery. Filter them before
        // queueing plugin work; the terminal commit dispatches the completed message.
        if message.sender == "ai" && message.completedAt <= 0 {
            return;
        }
        let Some(state) = Self::stateFor(handler) else {
            return;
        };
        let chatId = chatId.to_owned();
        let message = message.to_owned();
        super::ToolPkgHookBridgeSupport::scheduleToolPkgNotification(
            "operit-toolpkg-notification",
            move || {
                Box::pin(async move {
                    let chatId = &chatId;
                    let message = &message;
                    let activeHooks = state
                        .hooks.load().as_ref().clone();
                    if activeHooks.is_empty() {
                        return;
                    }

                    let eventPayload = buildChatMessagePayload(chatId, message);
                    let manager = state.runtime.package_manager();
                    for hook in activeHooks {
                        ChainLogger::verbose_with_level(
                            PLUGIN_CHAIN,
                            "plugin.toolpkg.chat_message.run.start",
                            &[
                                ("event", CHAT_MESSAGE_EVENT_PERSISTED.to_string()),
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
                                TOOLPKG_EVENT_CHAT_MESSAGE,
                                Some(CHAT_MESSAGE_EVENT_PERSISTED),
                                Some(&hook.hookId),
                                hook.functionSource.as_deref(),
                                eventPayload.clone(),
                                None,
                                None,
                                None,
                            )
                            .await
                        {
                            Ok(_) => ChainLogger::verbose_with_level(
                                PLUGIN_CHAIN,
                                "plugin.toolpkg.chat_message.run.done",
                                &[
                                    ("event", CHAT_MESSAGE_EVENT_PERSISTED.to_string()),
                                    ("package", hook.containerPackageName.clone()),
                                    ("hookId", hook.hookId.clone()),
                                ],
                                operit_util::AppLogger::VERBOSE_LEVEL_3,
                            ),
                            Err(error) => ChainLogger::error(
                                PLUGIN_CHAIN,
                                "plugin.toolpkg.chat_message.run.error",
                                &[
                                    ("event", CHAT_MESSAGE_EVENT_PERSISTED.to_string()),
                                    ("package", hook.containerPackageName.clone()),
                                    ("hookId", hook.hookId.clone()),
                                    ("function", hook.functionName.clone()),
                                    ("error", error),
                                ],
                            ),
                        }
                    }
                })
            },
        );
    }
}

/// Builds the stable payload delivered to chat message persistence hooks.
#[allow(non_snake_case)]
fn buildChatMessagePayload(chatId: &str, message: &ChatMessage) -> Value {
    serde_json::json!({
        "chatId": chatId,
        "timestamp": message.timestamp,
        "sender": message.sender,
        "roleName": message.roleName,
        "content": message.displayText(),
        "parts": message.parts,
        "completedAt": message.completedAt,
        "provider": message.provider,
        "modelName": message.modelName,
        "inputTokens": message.inputTokens,
        "outputTokens": message.outputTokens,
        "cachedInputTokens": message.cachedInputTokens,
        "sentAt": message.sentAt,
        "outputDurationMs": message.outputDurationMs,
        "waitDurationMs": message.waitDurationMs,
        "displayMode": format!("{:?}", message.displayMode),
        "selectedVariantIndex": message.selectedVariantIndex,
        "isFavorite": message.isFavorite,
    })
}
