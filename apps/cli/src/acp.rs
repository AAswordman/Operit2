//! ACP (Agent Client Protocol v1) agent frontend.
//!
//! `operit2 acp` turns this CLI into an ACP agent speaking line-delimited
//! JSON-RPC over stdio, so ACP clients (editors such as Zed) can drive Operit
//! chats. Like the TUI, this process is a frontend: it attaches to the
//! identity gateway's Core instead of owning storage, ACP sessions map to
//! chats by id, and tool approvals ride the chat permission broker the
//! gateway already hosts.
//!
//! Known v1 boundaries: the session `cwd` and client-provided MCP servers are
//! accepted but not applied (chat workspaces stay node-managed), and
//! `fs/*`/`terminal/*` client callbacks are not advertised because Operit
//! tools already run with node-side hosts.

use std::collections::{BTreeMap, HashMap, HashSet};

use std::path::PathBuf;
use std::sync::Arc;

use agent_client_protocol::v1::schema as acp;
use agent_client_protocol::v1::ConnectionTo;
use agent_client_protocol::{Agent, Client, Error as AcpError, ErrorCode, Stdio};
use operit_command_core::progress::{CoreCommandEvent, CoreCommandProgress};
use operit_link::{
    fromCoreValue, toCoreValue, CoreEvent, CoreEventKind, CoreLinkClient, CoreValue, CoreWatchRequest,
};
use operit_model::ChatMessage::ChatMessage;
use operit_model::FunctionType::FunctionType;
use operit_model::ModelConfigData::ProviderModelSummary;
use operit_model::MessagePart::{MessagePart, MessagePartKind};
use operit_proxy_local::LocalCoreProxy;
use operit_runtime::services::ChatServiceCore::ChatState;
use operit_runtime::data::preferences::FunctionalConfigManager::FunctionModelBinding;
use operit_runtime::services::RuntimeHostInteractionService::RuntimeHostInteractionToolPermissionRequest;
use operit_util::AppLogger::AppLogger;
use tokio::sync::{mpsc, Mutex};
use uuid::Uuid;

use crate::command_output::appended_content;
use crate::core_proxy::CliCore;

/// The three approval policies, using the ACP session-mode ids.
const MODE_IDS: [&str; 3] = ["read-only", "workspace-write", "full"];

/// Config id of the ACP model selector advertised with every session.
const MODEL_CONFIG_ID: &str = "model";

/// Config value id that clears a chat model override and follows the node default.
const NODE_DEFAULT_MODEL_VALUE: &str = "default";


/// Entry point of `operit2 acp`.
pub(crate) async fn run(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: operit2 acp".to_string());
    }
    // Interactive shells start and attach to the identity gateway. The quiet
    // startup keeps stdout clean because it belongs to the ACP transport.
    crate::bootstrap::install_cli_client_scheduler();
    crate::gateway::ensure_started_quiet(&[]).await?;
    let core = crate::core_proxy::cli_core_attached_to_gateway_quiet().await?;
    serve(core).await
}

/// Serves ACP v1 over stdio until the client disconnects.
async fn serve(core: CliCore) -> Result<(), String> {
    let (coreTx, coreRx) = mpsc::channel::<CoreDriverRequest>(32);
    let (offerTx, offerRx) = mpsc::channel::<PermissionOffering>(8);
    let state = Arc::new(AcpAgentState {
        core: coreTx.clone(),
        offers: offerTx,
    });

    // The proxy futures are !Send (carrier-loop bound), so the CliCore lives
    // on a local driver task; protocol handlers talk to it over channels.
    let local = tokio::task::LocalSet::new();
    local
        .run_until(async move {
            tokio::task::spawn_local(core_driver(core, coreRx));
            Agent
                .v1()
                .name("operit2")
                .on_receive_request(
                    async move |request: acp::InitializeRequest, responder, _cx| {
                        responder.respond(
                            acp::InitializeResponse::new(request.protocol_version)
                                .agent_capabilities(
                                    acp::AgentCapabilities::new()
                                        .load_session(true)
                                        .prompt_capabilities(
                                            acp::PromptCapabilities::new().image(true),
                                        ),
                                )
                                .agent_info(acp::Implementation::new(
                                    "operit2",
                                    env!("CARGO_PKG_VERSION"),
                                )),
                        )
                    },
                    agent_client_protocol::on_receive_request!(),
                )
                .on_receive_request(
                    {
                        let state = state.clone();
                        async move |request: acp::NewSessionRequest, responder, _cx| {
                            new_session(state.clone(), request, responder).await
                        }
                    },
                    agent_client_protocol::on_receive_request!(),
                )
                .on_receive_request(
                    {
                        let state = state.clone();
                        async move |request: acp::LoadSessionRequest, responder, cx| {
                            load_session(state.clone(), request, responder, cx).await
                        }
                    },
                    agent_client_protocol::on_receive_request!(),
                )
                .on_receive_request(
                    {
                        let state = state.clone();
                        async move |request: acp::PromptRequest, responder, cx| {
                            // Own the turn in a connection task so cancel,
                            // mode, and model requests keep being dispatched.
                            cx.spawn({
                                let state = state.clone();
                                let cx = cx.clone();
                                async move {
                                    match stream_prompt_turn(state, request, &cx).await {
                                        Ok(stopReason) => {
                                            responder.respond(acp::PromptResponse::new(stopReason))?;
                                        }
                                        Err(error) => responder.respond_with_error(error)?,
                                    }
                                    Ok(())
                                }
                            })?;
                            Ok(())
                        }
                    },
                    agent_client_protocol::on_receive_request!(),
                )
                .on_receive_request(
                    {
                        let state = state.clone();
                        async move |request: acp::SetSessionModeRequest, responder, _cx| {
                            set_session_mode(state.clone(), request, responder).await
                        }
                    },
                    agent_client_protocol::on_receive_request!(),
                )
                .on_receive_request(
                    {
                        let state = state.clone();
                        async move |request: acp::SetSessionConfigOptionRequest, responder, _cx| {
                            set_session_config_option(state.clone(), request, responder).await
                        }
                    },
                    agent_client_protocol::on_receive_request!(),
                )

                .on_receive_notification(
                    {
                        let state = state.clone();
                        async move |notification: acp::CancelNotification, _cx| {
                            cancel_session(&state.core, notification.session_id).await
                        }
                    },
                    agent_client_protocol::on_receive_notification!(),
                )
                .with_spawned(move |cx| async move {
                    permission_bridge(cx, offerRx, coreTx).await
                })
                .connect_to(Stdio::new())
                .await
        })
        .await
        .map_err(|error| error.to_string())
}

/// One node's selectable chat models plus its default binding.
struct NodeModels {
    global: FunctionModelBinding,
    summaries: Vec<ProviderModelSummary>,
}


/// Shared handles handed to the protocol handlers.
#[derive(Clone)]
struct AcpAgentState {
    core: mpsc::Sender<CoreDriverRequest>,
    offers: mpsc::Sender<PermissionOffering>,
}

/// One request from an ACP handler to the local core driver.
enum CoreDriverRequest {
    CreateChat {
        reply: mpsc::Sender<Result<String, String>>,
    },
    LoadChat {
        chatId: String,
        reply: mpsc::Sender<Result<Vec<ChatMessage>, String>>,
    },
    CurrentMode {
        reply: mpsc::Sender<Result<String, String>>,
    },
    SetMode {
        mode: String,
        reply: mpsc::Sender<Result<(), String>>,
    },
    SendChat {
        chatId: String,
        message: String,
        attachmentPaths: Vec<String>,
        events: mpsc::Sender<TurnEvent>,
    },
    CancelChat {
        chatId: String,
    },
    RespondPermission {
        chatId: String,
        requestId: String,
        result: String,
    },
    WatchPermissions {
        chatId: String,
        offers: mpsc::Sender<PermissionOffering>,
    },
    ListModels {
        reply: mpsc::Sender<Result<NodeModels, String>>,
    },
    ChatModel {
        chatId: String,
        reply: mpsc::Sender<Result<FunctionModelBinding, String>>,
    },
    SetChatModel {
        chatId: String,
        binding: Option<FunctionModelBinding>,
        reply: mpsc::Sender<Result<(), String>>,
    },
}

/// One streamed prompt-turn event delivered back to the prompt handler.
enum TurnEvent {
    Updates(Vec<acp::SessionUpdate>),
    Terminal(Result<serde_json::Value, String>),
}

/// One pending chat tool approval forwarded to the client.
struct PermissionOffering {
    chatId: String,
    request: RuntimeHostInteractionToolPermissionRequest,
}

/// Sends one request to the core driver and awaits its single reply.
async fn driver_call<T: Send + 'static>(
    core: &mpsc::Sender<CoreDriverRequest>,
    build: impl FnOnce(mpsc::Sender<Result<T, String>>) -> CoreDriverRequest,
) -> Result<T, String> {
    let (reply, mut receiver) = mpsc::channel(1);
    core.send(build(reply))
        .await
        .map_err(|_| "core driver is not running".to_string())?;
    receiver
        .recv()
        .await
        .ok_or_else(|| "core driver dropped the request".to_string())?
}

/// Maps a driver failure onto an ACP internal error.
fn acp_failure(error: String) -> AcpError {
    AcpError::new(ErrorCode::INTERNAL_ERROR, error)
}

/// Handles `session/new`: one Operit chat per ACP session.
async fn new_session(
    state: Arc<AcpAgentState>,
    _request: acp::NewSessionRequest,
    responder: agent_client_protocol::v1::Responder<acp::NewSessionResponse>,
) -> Result<(), AcpError> {
    let chatId = driver_call(&state.core, |reply| CoreDriverRequest::CreateChat { reply })
        .await
        .map_err(acp_failure)?;
    // Surface chat-scoped tool approvals for this session's lifetime.
    let _ = state.core.send(CoreDriverRequest::WatchPermissions {
        chatId: chatId.clone(),
        offers: state.offers.clone(),
    }).await;
    let mode = driver_call(&state.core, |reply| CoreDriverRequest::CurrentMode { reply })
        .await
        .unwrap_or_else(|error| {
            AppLogger::e("AcpAgent", &format!("approval status failed: {error}"));
            MODE_IDS[0].to_string()
        });
    let configOptions = session_model_config_options(&state.core, &chatId).await;
    responder.respond(
        acp::NewSessionResponse::new(acp::SessionId::new(chatId))
            .modes(session_mode_state(&mode))
            .config_options(configOptions),
    )
}

/// Handles `session/load`: replays the chat transcript as session updates.
async fn load_session(
    state: Arc<AcpAgentState>,
    request: acp::LoadSessionRequest,
    responder: agent_client_protocol::v1::Responder<acp::LoadSessionResponse>,
    cx: ConnectionTo<Client>,
) -> Result<(), AcpError> {
    let chatId = request.session_id.0.to_string();
    let messages = driver_call(&state.core, |reply| CoreDriverRequest::LoadChat {
        chatId: chatId.clone(),
        reply,
    })
    .await
    .map_err(|error| AcpError::new(ErrorCode::RESOURCE_NOT_FOUND, error))?;
    let _ = state.core.send(CoreDriverRequest::WatchPermissions {
        chatId: chatId.clone(),
        offers: state.offers.clone(),
    }).await;
    let mode = driver_call(&state.core, |reply| CoreDriverRequest::CurrentMode { reply })
        .await
        .unwrap_or_else(|_| MODE_IDS[0].to_string());
    for update in replay_updates(&messages) {
        cx.send_notification(acp::SessionNotification::new(
            acp::SessionId::new(chatId.clone()),
            update,
        ))?;
    }
    let configOptions = session_model_config_options(&state.core, &chatId).await;
    responder.respond(
        acp::LoadSessionResponse::new()
            .modes(session_mode_state(&mode))
            .config_options(configOptions),
    )
}

/// Drives one prompt turn: forwards the prompt to `chat send`, streams chat
/// snapshots back as session updates, and returns why the turn stopped.
///
/// This runs in a connection task rather than in the dispatch handler: a turn
/// can outlast the client's request timeout by minutes, and the dispatch loop
/// must stay free to answer `session/cancel`, `session/set_mode`, and
/// `session/set_config_option` while it runs.
async fn stream_prompt_turn(
    state: Arc<AcpAgentState>,
    request: acp::PromptRequest,
    cx: &ConnectionTo<Client>,
) -> Result<acp::StopReason, AcpError> {
    let chatId = request.session_id.0.to_string();
    let (message, attachmentPaths) = prompt_content_to_message(&request.prompt)?;
    let (events, mut eventRx) = mpsc::channel::<TurnEvent>(32);
    state
        .core
        .send(CoreDriverRequest::SendChat {
            chatId: chatId.clone(),
            message,
            attachmentPaths,
            events,
        })
        .await
        .map_err(|_| acp_failure("core driver is not running".into()))?;
    let mut stopReason = acp::StopReason::EndTurn;
    while let Some(event) = eventRx.recv().await {
        match event {
            TurnEvent::Updates(updates) => {
                for update in updates {
                    cx.send_notification(acp::SessionNotification::new(
                        acp::SessionId::new(chatId.clone()),
                        update,
                    ))?;
                }
            }
            TurnEvent::Terminal(Ok(receipt)) => {
                stopReason = stop_reason_from_receipt(&receipt);
                break;
            }
            // Turn-level failures surface as JSON-RPC errors so the client
            // shows them instead of a silently truncated transcript.
            TurnEvent::Terminal(Err(error)) => return Err(acp_failure(error)),
        }
    }
    Ok(stopReason)
}

/// Handles `session/set_mode` by switching the node approval policy.
async fn set_session_mode(
    state: Arc<AcpAgentState>,
    request: acp::SetSessionModeRequest,
    responder: agent_client_protocol::v1::Responder<acp::SetSessionModeResponse>,
) -> Result<(), AcpError> {
    let mode = request.mode_id.0.to_string();
    if !MODE_IDS.contains(&mode.as_str()) {
        return Err(AcpError::new(
            ErrorCode::INVALID_PARAMS,
            format!("unknown mode id: {mode}"),
        ));
    }
    driver_call(&state.core, |reply| CoreDriverRequest::SetMode { mode, reply })
        .await
        .map_err(acp_failure)?;
    responder.respond(acp::SetSessionModeResponse::new())
}

/// Handles `session/cancel` by cancelling the chat turn in the core.
async fn cancel_session(
    core: &mpsc::Sender<CoreDriverRequest>,
    session_id: acp::SessionId,
) -> Result<(), AcpError> {
    core.send(CoreDriverRequest::CancelChat {
        chatId: session_id.0.to_string(),
    })
    .await
    .map_err(|_| acp_failure("core driver is not running".into()))
}

/// Bridges pending chat approvals to ACP `session/request_permission` calls.
async fn permission_bridge(
    cx: ConnectionTo<Client>,
    mut offers: mpsc::Receiver<PermissionOffering>,
    core: mpsc::Sender<CoreDriverRequest>,
) -> Result<(), AcpError> {
    while let Some(offering) = offers.recv().await {
        let request = &offering.request;
        let toolCall = acp::ToolCallUpdate::new(
            acp::ToolCallId::new(format!("permission-{}", request.requestId)),
            acp::ToolCallUpdateFields::new()
                .title(permission_title(request))
                .kind(tool_kind_for_tool(Some(&request.tool.name)))
                .status(acp::ToolCallStatus::Pending),
        );
        let outcome = match cx
            .send_request(acp::RequestPermissionRequest::new(
                acp::SessionId::new(offering.chatId.clone()),
                toolCall,
                permission_options(),
            ))
            .block_task()
            .await
        {
            Ok(response) => response.outcome,
            // One failed approval dialog must not take the whole connection
            // down; the core-side requester times out on its own.
            Err(error) => {
                AppLogger::e(
                    "AcpAgent",
                    &format!("permission request failed: {error}"),
                );
                acp::RequestPermissionOutcome::Cancelled
            }
        };
        let result = permission_result(outcome);
        let _ = core
            .send(CoreDriverRequest::RespondPermission {
                chatId: offering.chatId,
                requestId: request.requestId.clone(),
                result,
            })
            .await;
    }
    Ok(())
}

/// The permission options offered for every tool approval.
fn permission_options() -> Vec<acp::PermissionOption> {
    vec![
        acp::PermissionOption::new(
            "allow-once",
            "Allow once",
            acp::PermissionOptionKind::AllowOnce,
        ),
        acp::PermissionOption::new(
            "allow-session",
            "Allow for this chat",
            acp::PermissionOptionKind::AllowAlways,
        ),
        acp::PermissionOption::new(
            "reject-once",
            "Reject",
            acp::PermissionOptionKind::RejectOnce,
        ),
    ]
}

/// Maps the client's permission outcome onto the core result vocabulary.
fn permission_result(outcome: acp::RequestPermissionOutcome) -> String {
    match outcome {
        acp::RequestPermissionOutcome::Cancelled => "deny".to_string(),
        acp::RequestPermissionOutcome::Selected(selected) => {
            match selected.option_id.0.as_ref() {
                "allow-once" => "allow".to_string(),
                "allow-session" => "allow_session".to_string(),
                _ => "deny".to_string(),
            }
        }
        // Future outcome variants default to the safe answer.
        _ => "deny".to_string(),
    }
}

/// Renders one pending approval as the title shown in the permission dialog.
fn permission_title(request: &RuntimeHostInteractionToolPermissionRequest) -> String {
    let mut title = format!("Allow tool {}", request.tool.name);
    if !request.description.is_empty() {
        title.push_str(&format!(": {}", request.description));
    }
    title
}

/// Runs the core driver: one local task owning the CliCore proxy.
async fn core_driver(mut core: CliCore, mut rx: mpsc::Receiver<CoreDriverRequest>) {
    let core = Arc::new(Mutex::new(core));
    let busy: Arc<Mutex<HashSet<String>>> = Arc::new(Mutex::new(HashSet::new()));
    let mut watchers: HashMap<String, tokio::task::JoinHandle<()>> = HashMap::new();
    while let Some(request) = rx.recv().await {
        match request {
            CoreDriverRequest::CreateChat { reply } => {
                let outcome = create_chat(&core).await;
                let _ = reply.send(outcome).await;
            }
            CoreDriverRequest::LoadChat { chatId, reply } => {
                let _ = reply.send(chat_messages(&core, &chatId).await).await;
            }
            CoreDriverRequest::CurrentMode { reply } => {
                let _ = reply.send(approval_mode(&core).await).await;
            }
            CoreDriverRequest::SetMode { mode, reply } => {
                let _ = reply.send(set_approval_mode(&core, &mode).await).await;
            }
            CoreDriverRequest::SendChat {
                chatId,
                message,
                attachmentPaths,
                events,
            } => {
                if !busy.lock().await.insert(chatId.clone()) {
                    let _ = events
                        .send(TurnEvent::Terminal(Err(
                            "session already has a prompt in flight".to_string(),
                        )))
                        .await;
                    continue;
                }
                let core = core.clone();
                let busy = busy.clone();
                tokio::task::spawn_local(async move {
                    let receipt =
                        run_prompt_turn(&core, &chatId, message, attachmentPaths, &events).await;
                    busy.lock().await.remove(&chatId);
                    let _ = events.send(TurnEvent::Terminal(receipt)).await;
                });
            }
            CoreDriverRequest::CancelChat { chatId } => {
                let result = core
                    .lock()
                    .await
                    .chat_runtime_holder_main()
                    .cancelMessage(chatId.clone())
                    .await;
                if let Err(error) = result {
                    AppLogger::e("AcpAgent", &format!("cancel {chatId} failed: {error}"));
                }
            }
            CoreDriverRequest::RespondPermission {
                chatId,
                requestId,
                result,
            } => {
                let result = core
                    .lock()
                    .await
                    .chat_runtime_holder_main()
                    .respondChatToolPermission(chatId, requestId, result)
                    .await;
                if let Err(error) = result {
                    AppLogger::e("AcpAgent", &format!("permission respond failed: {error}"));
                }
            }
            CoreDriverRequest::ListModels { reply } => {
                let _ = reply.send(node_models(&core).await).await;
            }
            CoreDriverRequest::ChatModel { chatId, reply } => {
                let _ = reply.send(chat_model(&core, &chatId).await).await;
            }
            CoreDriverRequest::SetChatModel {
                chatId,
                binding,
                reply,
            } => {
                let _ = reply.send(set_chat_model(&core, &chatId, binding).await).await;
            }
            CoreDriverRequest::WatchPermissions { chatId, offers } => {
                if watchers.contains_key(&chatId) {
                    continue;
                }
                let core = core.clone();
                watchers.insert(
                    chatId.clone(),
                    tokio::task::spawn_local(permission_watcher(core, chatId, offers)),
                );
            }
        }
    }
    for (_, watcher) in watchers.drain() {
        watcher.abort();
    }
}

/// Creates a chat through the `chat new` command and returns its id.
async fn create_chat(core: &Mutex<CliCore>) -> Result<String, String> {
    let output = core
        .lock()
        .await
        .runCoreCommand(&["chat".to_string(), "new".to_string(), "--json".to_string()])
        .await
        .map_err(|error| error.to_string())?;
    let result: serde_json::Value =
        serde_json::from_str(&output.stdout).map_err(|error| error.to_string())?;
    result
        .get("chatId")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "chat creation did not return a chatId".to_string())
}

/// Reads the messages of one chat for `session/load` replay, rejecting ids
/// that the node does not know so unknown sessions surface as load errors.
async fn chat_messages(core: &Mutex<CliCore>, chatId: &str) -> Result<Vec<ChatMessage>, String> {
    let mut guard = core.lock().await;
    let mut holder = guard.chat_runtime_holder_main();
    let histories = holder
        .chatHistoriesFlowSnapshot()
        .await
        .map_err(|error| error.to_string())?;
    if !histories.iter().any(|chat| chat.id == chatId) {
        return Err(format!("chat {chatId} does not exist on this node"));
    }
    holder
        .chatMessagesFlowSnapshot(chatId.to_string())
        .await
        .map_err(|error| error.to_string())
}

/// Lists the node's selectable chat models and its default binding.
async fn node_models(core: &Mutex<CliCore>) -> Result<NodeModels, String> {
    let mut guard = core.lock().await;
    let global = guard
        .preferences_functional_config_manager()
        .getModelBindingForFunction(FunctionType::CHAT)
        .await
        .map_err(|error| error.to_string())?;
    let summaries = guard
        .preferences_model_config_manager()
        .getAllModelSummaries()
        .await
        .map_err(|error| error.to_string())?;
    Ok(NodeModels { global, summaries })
}

/// Reads one chat's effective model binding.
async fn chat_model(core: &Mutex<CliCore>, chatId: &str) -> Result<FunctionModelBinding, String> {
    core.lock()
        .await
        .chat_runtime_holder_main()
        .chatModelBinding(chatId.to_string())
        .await
        .map_err(|error| error.to_string())
}

/// Pins or unpins one chat's model binding (`None` follows the node default).
async fn set_chat_model(
    core: &Mutex<CliCore>,
    chatId: &str,
    binding: Option<FunctionModelBinding>,
) -> Result<(), String> {
    core.lock()
        .await
        .chat_runtime_holder_main()
        .setChatModelBinding(chatId.to_string(), binding)
        .await
        .map_err(|error| error.to_string())
}

/// Reads the node approval policy through the `approval status` command.
async fn approval_mode(core: &Mutex<CliCore>) -> Result<String, String> {
    let output = core
        .lock()
        .await
        .runCoreCommand(&[
            "approval".to_string(),
            "status".to_string(),
            "--json".to_string(),
        ])
        .await
        .map_err(|error| error.to_string())?;
    let result: serde_json::Value =
        serde_json::from_str(&output.stdout).map_err(|error| error.to_string())?;
    let mode = result
        .get("mode")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| "approval status did not report a mode".to_string())?;
    Ok(normalize_mode_id(mode))
}

/// Switches the node approval policy through the `approval` command.
async fn set_approval_mode(core: &Mutex<CliCore>, mode: &str) -> Result<(), String> {
    let output = core
        .lock()
        .await
        .runCoreCommand(&["approval".to_string(), mode.to_string(), "--json".to_string()])
        .await
        .map_err(|error| error.to_string())?;
    let result: serde_json::Value =
        serde_json::from_str(&output.stdout).map_err(|error| error.to_string())?;
    if result.get("updated").and_then(serde_json::Value::as_bool) != Some(true) {
        return Err(format!("approval mode update did not apply: {output:?}"));
    }
    Ok(())
}

/// Normalizes `AiPermissionMode::name()` onto the ACP mode id vocabulary.
fn normalize_mode_id(mode: &str) -> String {
    let trimmed = mode.trim();
    // SCREAMING_SNAKE spellings lowercase cleanly; camelCase names need a
    // dash before each new word (ReadOnly -> read-only).
    if trimmed.contains('_') || trimmed.chars().all(|ch| !ch.is_ascii_uppercase()) {
        return trimmed.to_ascii_lowercase().replace('_', "-");
    }
    let mut id = String::new();
    let previous = trimmed.chars().collect::<Vec<_>>();
    for (index, ch) in previous.iter().enumerate() {
        if ch.is_ascii_uppercase() {
            let starts_word = index > 0 && !previous[index - 1].is_ascii_uppercase();
            if starts_word {
                id.push('-');
            }
            id.push(ch.to_ascii_lowercase());
        } else {
            id.push(*ch);
        }
    }
    id
}

/// Runs one prompt turn: streams `chat send` snapshots until the receipt.
async fn run_prompt_turn(
    core: &Mutex<CliCore>,
    chatId: &str,
    message: String,
    attachmentPaths: Vec<String>,
    events: &mpsc::Sender<TurnEvent>,
) -> Result<serde_json::Value, String> {
    let mut argv = vec![
        "chat".to_string(),
        "send".to_string(),
        "--json".to_string(),
        "--chat".to_string(),
        chatId.to_string(),
    ];
    for path in &attachmentPaths {
        argv.extend(["--attachment".to_string(), path.clone()]);
    }
    argv.push(message);
    let mut stream = {
        core.lock()
            .await
            .runCoreCommandStream(&argv)
            .await
            .map_err(|error| error.to_string())?
    };
    let mut projection = TurnProjection::default();
    while let Some(frame) = stream.recv().await {
        let event: CoreCommandEvent =
            fromCoreValue(frame.value).map_err(|error| error.to_string())?;
        match event {
            CoreCommandEvent::Progress {
                progress: CoreCommandProgress::ChatSnapshot { messageTimestamp, parts, .. },
            } => {
                let updates = projection.project(messageTimestamp, parts);
                if !updates.is_empty() && events.send(TurnEvent::Updates(updates)).await.is_err() {
                    return Err("prompt handler stopped listening".to_string());
                }
            }
            CoreCommandEvent::Progress { .. } => {}
            CoreCommandEvent::Completed { output } => {
                return serde_json::from_str(&output.stdout)
                    .map_err(|error| format!("chat send receipt is not JSON: {error}"));
            }
            CoreCommandEvent::Failed { error } => return Err(error),
        }
    }
    Err("chat command stream closed before its terminal result".to_string())
}

/// Maps the `chat send` receipt onto the ACP stop reason vocabulary.
fn stop_reason_from_receipt(receipt: &serde_json::Value) -> acp::StopReason {
    let status = receipt["outcome"]["status"].as_str();
    let outcome = receipt["outcome"]["type"].as_str();
    match (outcome, status) {
        (Some("committed"), Some("cancelled")) => acp::StopReason::Cancelled,
        (Some("committed"), _) => acp::StopReason::EndTurn,
        // Hook-blocked or hook-consumed prompts end the turn without
        // model output; the receipt detail is already in the stream.
        _ => acp::StopReason::EndTurn,
    }
}

/// Flattens ACP prompt blocks into one message text plus attachment paths.
fn prompt_content_to_message(
    prompt: &[acp::ContentBlock],
) -> Result<(String, Vec<String>), AcpError> {
    let mut sections = Vec::new();
    let mut attachmentPaths = Vec::new();
    for block in prompt {
        match block {
            acp::ContentBlock::Text(text) => sections.push(text.text.clone()),
            acp::ContentBlock::ResourceLink(link) => {
                sections.push(format!("[{}]({})", link.name, link.uri));
            }
            acp::ContentBlock::Image(image) => {
                let path = write_image_attachment(image)
                    .map_err(|error| AcpError::new(ErrorCode::INVALID_PARAMS, error))?;
                sections.push(format!("[image attachment: {}]", path.display()));
                attachmentPaths.push(path.to_string_lossy().into_owned());
            }
            acp::ContentBlock::Resource(resource) => match &resource.resource {
                acp::EmbeddedResourceResource::TextResourceContents(text) => {
                    sections.push(text.text.clone());
                }
                acp::EmbeddedResourceResource::BlobResourceContents(blob) => {
                    sections.push(format!("[binary resource: {}]", blob.uri));
                }
                // Future resource variants stay opaque context.
                _ => {}
            },
            acp::ContentBlock::Audio(_) => {
                return Err(AcpError::new(
                    ErrorCode::INVALID_PARAMS,
                    "audio prompts are not supported".to_string(),
                ));
            }
            // The enum is non_exhaustive across schema revisions; treat any
            // future variant as opaque context until it is mapped.
            _ => {}
        }
    }
    if sections.is_empty() && attachmentPaths.is_empty() {
        return Err(AcpError::new(
            ErrorCode::INVALID_PARAMS,
            "prompt contains no supported content".to_string(),
        ));
    }
    Ok((sections.join("\n"), attachmentPaths))
}

/// Writes one image block to a temp file the chat can ingest as an attachment.
fn write_image_attachment(image: &acp::ImageContent) -> Result<PathBuf, String> {
    use base64::Engine;
    let data = base64::engine::general_purpose::STANDARD
        .decode(image.data.as_bytes())
        .map_err(|error| format!("invalid image payload: {error}"))?;
    let extension = image
        .mime_type
        .rsplit('/')
        .next()
        .filter(|part| !part.is_empty() && part.len() <= 5)
        .unwrap_or("png");
    let path = std::env::temp_dir().join(format!("operit-acp-{}.{}", Uuid::new_v4(), extension));
    std::fs::write(&path, data).map_err(|error| format!("cannot stage image attachment: {error}"))?;
    Ok(path)
}

/// Projects latest-state chat snapshots onto append-only session updates.
///
/// The command stream only guarantees the latest snapshot per message, so the
/// projector diffs against the previous snapshot: identical prefixes become
/// appended text, tool parts become tool calls keyed by their part id, and a
/// rollback surfaces as a full replacement chunk.
#[derive(Default)]
struct TurnProjection {
    messages: HashMap<i64, Vec<MessagePart>>,
}

impl TurnProjection {
    fn project(&mut self, messageTimestamp: i64, parts: Vec<MessagePart>) -> Vec<acp::SessionUpdate> {
        let previous = self.messages.insert(messageTimestamp, parts.clone());
        let mut updates = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            let old = previous.as_ref().and_then(|old| old.get(index));
            if old == Some(part) {
                continue;
            }
            match part.kind {
                MessagePartKind::Markdown => push_chunk(
                    &mut updates,
                    acp::SessionUpdate::AgentMessageChunk,
                    old,
                    part,
                ),
                MessagePartKind::Thinking => push_chunk(
                    &mut updates,
                    acp::SessionUpdate::AgentThoughtChunk,
                    old,
                    part,
                ),
                MessagePartKind::ToolCall => push_tool_call(&mut updates, old, part),
                MessagePartKind::ToolResult => push_tool_result(&mut updates, old, part),
                MessagePartKind::Status => {}
            }
        }
        updates
    }
}

/// Emits one content chunk update, appending only the freshly added text.
fn push_chunk(
    updates: &mut Vec<acp::SessionUpdate>,
    wrap: fn(acp::ContentChunk) -> acp::SessionUpdate,
    old: Option<&MessagePart>,
    part: &MessagePart,
) {
    let text = match old {
        Some(old) => appended_content(old, part).unwrap_or(part.content.as_str()),
        None => part.content.as_str(),
    };
    if text.is_empty() {
        return;
    }
    updates.push(wrap(acp::ContentChunk::new(acp::ContentBlock::Text(
        acp::TextContent::new(text),
    ))));
}

/// The ACP tool-call id for one message part.
fn part_tool_call_id(part: &MessagePart) -> String {
    match &part.toolCallId {
        Some(id) => id.clone(),
        None => part.partId.clone(), // Incomplete progress is identified by its part, never executed.
    }
}

/// Maps the Operit tool vocabulary onto ACP tool kinds.
fn tool_kind_for_tool(name: Option<&str>) -> acp::ToolKind {
    let name = name.unwrap_or("").to_ascii_lowercase();
    if name.contains("read") {
        acp::ToolKind::Read
    } else if name.contains("edit") || name.contains("write") || name.contains("patch") {
        acp::ToolKind::Edit
    } else if name.contains("delete") || name.contains("remove") {
        acp::ToolKind::Delete
    } else if name.contains("move") || name.contains("copy") {
        acp::ToolKind::Move
    } else if name.contains("search")
        || name.contains("find")
        || name.contains("grep")
        || name.contains("list")
    {
        acp::ToolKind::Search
    } else if name.contains("execute")
        || name.contains("run")
        || name.contains("shell")
        || name.contains("terminal")
        || name.contains("command")
    {
        acp::ToolKind::Execute
    } else if name.contains("fetch")
        || name.contains("http")
        || name.contains("web")
        || name.contains("browser")
    {
        acp::ToolKind::Fetch
    } else {
        acp::ToolKind::Other
    }
}

/// Maps tool part status attributes onto ACP call statuses.
fn tool_status_from_attributes(part: &MessagePart) -> Option<acp::ToolCallStatus> {
    match part.attributes.get("status").map(String::as_str) {
        Some("pending") => Some(acp::ToolCallStatus::Pending),
        Some("running") | Some("in_progress") => Some(acp::ToolCallStatus::InProgress),
        Some("success") | Some("done") | Some("completed") | Some("complete") => {
            Some(acp::ToolCallStatus::Completed)
        }
        Some("failed") | Some("error") | Some("interrupted") => Some(acp::ToolCallStatus::Failed),
        _ => None,
    }
}

/// Builds the human title shown for one tool call.
fn tool_call_title(part: &MessagePart) -> String {
    match &part.toolName {
        Some(name) => name.clone(),
        None => "…".into(),
    }
}

/// Projects canonical typed arguments only at the ACP protocol boundary.
fn tool_raw_input(part: &MessagePart) -> Option<serde_json::Value> {
    part.arguments.as_ref().map(|arguments| arguments.to_provider())
}

/// Emits a tool call update, or a delta update when only its state advanced.
fn push_tool_call(updates: &mut Vec<acp::SessionUpdate>, old: Option<&MessagePart>, part: &MessagePart) {
    let id = part_tool_call_id(part);
    match old {
        None => {
            let mut call = acp::ToolCall::new(id, tool_call_title(part))
                .kind(tool_kind_for_tool(part.toolName.as_deref()));
            if let Some(name) = &part.toolName {
                call = call.name(name.clone());
            }
            if let Some(status) = tool_status_from_attributes(part) {
                call = call.status(status);
            }
            if let Some(raw) = tool_raw_input(part) {
                call = call.raw_input(raw);
            }
            updates.push(acp::SessionUpdate::ToolCall(call));
        }
        Some(old) => {
            let mut fields = acp::ToolCallUpdateFields::new();
            let mut changed = false;
            if old.attributes != part.attributes {
                if let Some(status) = tool_status_from_attributes(part) {
                    fields = fields.status(status);
                }
                changed = true;
            }
            if old.toolName != part.toolName {
                fields = fields.title(tool_call_title(part));
                changed = true;
            }
            if old.arguments != part.arguments {
                if let Some(raw) = tool_raw_input(part) {
                    fields = fields.raw_input(raw);
                }
                changed = true;
            }
            if changed {
                updates.push(acp::SessionUpdate::ToolCallUpdate(
                    acp::ToolCallUpdate::new(id, fields),
                ));
            }
        }
    }
}

/// Emits the completion update carrying one tool call's result text.
fn push_tool_result(updates: &mut Vec<acp::SessionUpdate>, old: Option<&MessagePart>, part: &MessagePart) {
    let text = match old.and_then(|old| appended_content(old, part)) {
        Some(delta) => delta,
        None => part.content.as_str(),
    };
    if text.is_empty() && old.is_some() {
        return;
    }
    let mut fields = acp::ToolCallUpdateFields::new();
    if let Some(status) = tool_status_from_attributes(part) { fields = fields.status(status); }
    if !text.is_empty() {
        fields = fields.content(vec![acp::ToolCallContent::Content(acp::Content::new(
            acp::ContentBlock::Text(acp::TextContent::new(text)),
        ))]);
    }
    updates.push(acp::SessionUpdate::ToolCallUpdate(
        acp::ToolCallUpdate::new(part_tool_call_id(part), fields),
    ));
}

/// Replays a chat transcript as the session updates `session/load` expects.
fn replay_updates(messages: &[ChatMessage]) -> Vec<acp::SessionUpdate> {
    let mut updates = Vec::new();
    for message in messages {
        let messageId = acp::MessageId::new(format!("msg-{}", message.timestamp));
        for part in &message.parts {
            match part.kind {
                MessagePartKind::Markdown => {
                    if message.sender == "user" {
                        updates.push(acp::SessionUpdate::UserMessageChunk(
                            acp::ContentChunk::new(acp::ContentBlock::Text(acp::TextContent::new(
                                part.content.clone(),
                            )))
                            .message_id(messageId.clone()),
                        ));
                    } else {
                        updates.push(acp::SessionUpdate::AgentMessageChunk(
                            acp::ContentChunk::new(acp::ContentBlock::Text(acp::TextContent::new(
                                part.content.clone(),
                            )))
                            .message_id(messageId.clone()),
                        ));
                    }
                }
                MessagePartKind::Thinking => updates.push(acp::SessionUpdate::AgentThoughtChunk(
                    acp::ContentChunk::new(acp::ContentBlock::Text(acp::TextContent::new(
                        part.content.clone(),
                    ))),
                )),
                MessagePartKind::ToolCall => {
                    let mut call = acp::ToolCall::new(part_tool_call_id(part), tool_call_title(part))
                        .kind(tool_kind_for_tool(part.toolName.as_deref()))
                        .status(acp::ToolCallStatus::Completed);
                    if let Some(name) = &part.toolName {
                        call = call.name(name.clone());
                    }
                    updates.push(acp::SessionUpdate::ToolCall(call));
                }
                MessagePartKind::ToolResult | MessagePartKind::Status => {}
            }
        }
    }
    updates
}

/// Encodes one binding as an ACP model config value id.
fn model_value_id(providerId: &str, modelId: &str) -> String {
    format!("{providerId}/{modelId}")
}

/// Decodes an ACP model config value id onto a chat model binding.
fn parse_model_value_id(value: &str) -> Option<FunctionModelBinding> {
    let (providerId, modelId) = value.split_once('/')?;
    if providerId.is_empty() || modelId.is_empty() {
        return None;
    }
    Some(FunctionModelBinding {
        providerId: providerId.to_string(),
        modelId: modelId.to_string(),
        followsChat: false,
    })
}

/// The config value id representing one chat's effective model state: pinned
/// bindings show their own id; bindings matching the node default show the
/// shared `default` entry so the selector never lies about inheritance.
fn current_model_value_id(models: &NodeModels, current: &FunctionModelBinding) -> String {
    if current.providerId == models.global.providerId && current.modelId == models.global.modelId {
        NODE_DEFAULT_MODEL_VALUE.to_string()
    } else {
        model_value_id(&current.providerId, &current.modelId)
    }
}

/// Builds the ACP model selector advertised with every session.
fn model_config_options(
    models: &NodeModels,
    current: &FunctionModelBinding,
) -> Vec<acp::SessionConfigOption> {
    let mut options = vec![acp::SessionConfigSelectOption::new(
        NODE_DEFAULT_MODEL_VALUE.to_string(),
        "Node default",
    )
    .description(format!(
        "Follow the node default ({}/{})",
        models.global.providerId, models.global.modelId
    ))];
    for summary in &models.summaries {
        let label = summary
            .listedName
            .clone()
            .unwrap_or_else(|| summary.modelId.clone());
        options.push(
            acp::SessionConfigSelectOption::new(
                model_value_id(&summary.providerId, &summary.modelId),
                label,
            )
            .description(format!(
                "{} · {}/{}",
                summary.providerName, summary.providerId, summary.modelId
            )),
        );
    }
    let select =
        acp::SessionConfigKind::Select(acp::SessionConfigSelect::new(
            current_model_value_id(models, current),
            options,
        ));
    vec![acp::SessionConfigOption::new(MODEL_CONFIG_ID, "Chat model", select)
        .category(acp::SessionConfigOptionCategory::Model)
        .description("Model used for this conversation")]
}

/// Fetches the node model surface for one chat; failures just omit the
/// selector instead of failing the session lifecycle request.
async fn session_model_config_options(
    core: &mpsc::Sender<CoreDriverRequest>,
    chatId: &str,
) -> Option<Vec<acp::SessionConfigOption>> {
    let models = driver_call(core, |reply| CoreDriverRequest::ListModels { reply })
        .await
        .ok()?;
    let current = driver_call(core, |reply| CoreDriverRequest::ChatModel {
        chatId: chatId.to_string(),
        reply,
    })
    .await
    .ok()?;
    Some(model_config_options(&models, &current))
}

/// Handles `session/set_config_option`: pins or unpins the chat model binding.
async fn set_session_config_option(
    state: Arc<AcpAgentState>,
    request: acp::SetSessionConfigOptionRequest,
    responder: agent_client_protocol::v1::Responder<acp::SetSessionConfigOptionResponse>,
) -> Result<(), AcpError> {
    let chatId = request.session_id.0.to_string();
    if request.config_id.0.as_ref() != MODEL_CONFIG_ID {
        return Err(AcpError::new(
            ErrorCode::INVALID_PARAMS,
            format!("unknown config option: {}", request.config_id.0),
        ));
    }
    let acp::SessionConfigOptionValue::ValueId { value } = request.value else {
        return Err(AcpError::new(
            ErrorCode::INVALID_PARAMS,
            "the model config option expects a value id".to_string(),
        ));
    };
    apply_model_value(&state.core, &chatId, &value.0).await?;
    let options = session_model_config_options(&state.core, &chatId)
        .await
        .unwrap_or_default();
    responder.respond(acp::SetSessionConfigOptionResponse::new(options))
}

/// Resolves one model config value id onto a chat binding: `default` clears
/// the override, anything else must be an advertised `provider/model` id.
fn model_binding_for_value(value: &str) -> Result<Option<FunctionModelBinding>, AcpError> {
    if value == NODE_DEFAULT_MODEL_VALUE {
        return Ok(None);
    }
    parse_model_value_id(value).map(Some).ok_or_else(|| {
        AcpError::new(
            ErrorCode::INVALID_PARAMS,
            format!("unknown model value: {value}"),
        )
    })
}

/// Pins the chat model to one config value id (`default` restores inheritance).
async fn apply_model_value(
    core: &mpsc::Sender<CoreDriverRequest>,
    chatId: &str,
    value: &str,
) -> Result<(), AcpError> {
    let binding = model_binding_for_value(value)?;
    driver_call(core, |reply| CoreDriverRequest::SetChatModel {
        chatId: chatId.to_string(),
        binding,
        reply,
    })
    .await
    .map_err(acp_failure)?;
    Ok(())
}

/// The session mode list advertised with every session.
fn session_mode_state(current: &str) -> acp::SessionModeState {
    let modes = vec![
        acp::SessionMode::new(MODE_IDS[0], "Read only")
            .description("Tools run without writes; every mutation asks first"),
        acp::SessionMode::new(MODE_IDS[1], "Workspace write")
            .description("Writes stay inside the chat workspace"),
        acp::SessionMode::new(MODE_IDS[2], "Full access")
            .description("Tools run without per-call approval prompts"),
    ];
    acp::SessionModeState::new(current.to_string(), modes)
}

/// Watches one chat's permission requests and forwards them to the client.
///
/// This mirrors the TUI's main chat state watch: subscribe to
/// `chatStateFlow` through the generated target and diff the pending
/// permission list. Requests disappear from the snapshot once answered,
/// which also clears the deduplication set.
async fn permission_watcher(
    core: Arc<Mutex<CliCore>>,
    chatId: String,
    offers: mpsc::Sender<PermissionOffering>,
) {
    let mut stream = {
        let mut guard = core.lock().await;
        let Some(target) = LocalCoreProxy::generatedTargetForSchema("chatRuntimeHolderMain") else {
            AppLogger::e(
                "AcpAgent",
                "chat runtime object id is not generated; approvals cannot surface",
            );
            return;
        };
        let mut args = BTreeMap::new();
        match toCoreValue(Some(chatId.clone())) {
            Ok(value) => {
                args.insert("chatId".to_string(), value);
            }
            Err(error) => {
                AppLogger::e("AcpAgent", &format!("permission watch encoding failed: {error}"));
                return;
            }
        }
        let request = CoreWatchRequest::new(
            format!("acp-permissions-{chatId}-{}", Uuid::new_v4()),
            target,
            "chatStateFlow",
            CoreValue::Map(args),
        );
        match guard
            .chat_runtime_holder_main()
            .generatedClientMut()
            .watch(request)
            .await
        {
            Ok(stream) => stream,
            Err(error) => {
                AppLogger::e("AcpAgent", &format!("permission watch failed: {error}"));
                return;
            }
        }
    };
    let mut decoder = ChatStateStreamDecoder::default();
    let mut offered: HashSet<String> = HashSet::new();
    while let Some(event) = stream.recv().await {
        match decoder.decode(&event) {
            Ok(Some(state)) => {
                let live: HashSet<String> = state
                    .toolPermissionRequests
                    .iter()
                    .map(|request| request.requestId.clone())
                    .collect();
                offered.retain(|requestId| live.contains(requestId));
                for request in &state.toolPermissionRequests {
                    if offered.insert(request.requestId.clone()) {
                        let offering = PermissionOffering {
                            chatId: chatId.clone(),
                            request: request.clone(),
                        };
                        if offers.send(offering).await.is_err() {
                            return;
                        }
                    }
                }
            }
            Ok(None) => {}
            Err(error) => {
                AppLogger::e(
                    "AcpAgent",
                    &format!("permission watch state decode failed: {error}"),
                );
            }
        }
    }
}

/// Retains the complete chat state value behind one `chatStateFlow`
/// subscription so delta events merge into a decodable state.
///
/// The flow emits one full snapshot when the watch opens and partial
/// deltas for every later change. A delta payload carries only the
/// changed keys, so decoding it directly into `ChatState` always fails;
/// the pending approval requests ride those deltas and were silently
/// dropped here. This mirrors the TUI's `TuiStateFlowValues` base/delta
/// bookkeeping for the watcher's single subscription.
#[derive(Default)]
struct ChatStateStreamDecoder {
    base: Option<CoreValue>,
}

impl ChatStateStreamDecoder {
    /// Applies one ordered StateFlow event and decodes the complete chat state.
    ///
    /// `Ok(None)` marks stream completion; the caller keeps reading until the
    /// stream itself ends.
    fn decode(&mut self, event: &CoreEvent) -> Result<Option<ChatState>, String> {
        let value = match event.kind {
            CoreEventKind::Snapshot | CoreEventKind::Changed => event.value.clone(),
            CoreEventKind::Delta => match self.base.as_ref() {
                Some(base) => base
                    .applyIncrementalDelta(&event.value)
                    .map_err(|error| format!("chat state delta failed: {error}"))?,
                None => {
                    return Err("chat state delta arrived before its snapshot".into());
                }
            },
            CoreEventKind::Completed => {
                self.base = None;
                return Ok(None);
            }
        };
        let state = fromCoreValue::<ChatState>(value.clone())
            .map_err(|error| format!("chat state decode failed: {error}"))?;
        self.base = Some(value);
        Ok(Some(state))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use std::collections::BTreeMap;

    /// One markdown snapshot with the given text for the same part and message.
    fn markdown_snapshot(timestamp: i64, part_id: &str, text: &str) -> CoreCommandProgress {
        CoreCommandProgress::ChatSnapshot {
            chatId: "chat".into(),
            messageTimestamp: timestamp,
            parts: vec![MessagePart::markdown(part_id.into(), 0, text.into())],
        }
    }

    /// Projects a snapshot through a fresh or reused projector.
    fn project(projection: &mut TurnProjection, progress: CoreCommandProgress) -> Vec<acp::SessionUpdate> {
        let CoreCommandProgress::ChatSnapshot {
            messageTimestamp, parts, ..
        } = progress
        else {
            panic!("test snapshots must be chat snapshots");
        };
        projection.project(messageTimestamp, parts)
    }

    /// Collects the appended agent text of a batch of updates.
    fn agent_text(updates: &[acp::SessionUpdate]) -> String {
        updates
            .iter()
            .filter_map(|update| match update {
                acp::SessionUpdate::AgentMessageChunk(chunk) => match &chunk.content {
                    acp::ContentBlock::Text(text) => Some(text.text.as_str()),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    }

    /// Text streams append-only and stays silent for unchanged snapshots.
    #[test]
    fn text_streams_append_only_without_repeats() {
        let mut projection = TurnProjection::default();
        assert_eq!(agent_text(&project(&mut projection, markdown_snapshot(1, "p", "你好"))), "你好");
        assert_eq!(agent_text(&project(&mut projection, markdown_snapshot(1, "p", "你好世界"))), "世界");
        assert_eq!(agent_text(&project(&mut projection, markdown_snapshot(1, "p", "你好世界"))), "");
    }

    /// A retried message surfaces as a full replacement chunk instead of a lie.
    #[test]
    fn rollback_streams_the_replacement_text() {
        let mut projection = TurnProjection::default();
        assert_eq!(agent_text(&project(&mut projection, markdown_snapshot(1, "p", "first"))), "first");
        assert_eq!(agent_text(&project(&mut projection, markdown_snapshot(1, "p", "second"))), "second");
    }

    /// Distinct messages project independently inside one turn.
    #[test]
    fn messages_project_per_timestamp() {
        let mut projection = TurnProjection::default();
        assert_eq!(agent_text(&project(&mut projection, markdown_snapshot(1, "a", "one"))), "one");
        assert_eq!(agent_text(&project(&mut projection, markdown_snapshot(2, "b", "two"))), "two");
        assert_eq!(agent_text(&project(&mut projection, markdown_snapshot(1, "a", "one!"))), "!");
    }

    /// One message part with tool attributes.
    fn tool_part(part_id: &str, tool_call_id: &str, name: &str, status: &str, content: &str) -> MessagePart {
        let mut part = MessagePart::new(
            part_id.into(),
            1,
            MessagePartKind::ToolCall,
            content.into(),
        );
        part.toolCallId = Some(tool_call_id.into());
        part.toolName = Some(name.into());
        part.attributes.insert("status".into(), status.into());
        part
    }

    /// One tool result part bound to its call.
    fn result_part(part_id: &str, tool_call_id: &str, content: &str) -> MessagePart {
        let mut part = MessagePart::new(
            part_id.into(),
            2,
            MessagePartKind::ToolResult,
            content.into(),
        );
        part.toolCallId = Some(tool_call_id.into());
        part.attributes.insert("status".into(), "success".into());
        part
    }

    /// A tool call appears once, then only status deltas are delivered.
    #[test]
    fn tool_calls_stream_once_then_status_updates() {
        let mut projection = TurnProjection::default();
        let first = project(&mut projection, CoreCommandProgress::ChatSnapshot {
            chatId: "chat".into(),
            messageTimestamp: 1,
            parts: vec![tool_part("t", "call-1", "run_command", "running", "{}")],
        });
        assert!(matches!(first.first(), Some(acp::SessionUpdate::ToolCall(_))));
        let second = project(&mut projection, CoreCommandProgress::ChatSnapshot {
            chatId: "chat".into(),
            messageTimestamp: 1,
            parts: vec![tool_part("t", "call-1", "run_command", "done", "{}")],
        });
        let Some(acp::SessionUpdate::ToolCallUpdate(update)) = second.first() else {
            panic!("expected a tool call update");
        };
        assert_eq!(update.fields.status, Some(acp::ToolCallStatus::Completed));
    }

    /// Completing a streamed call publishes its typed arguments even when its text is unchanged.
    #[test]
    fn typed_arguments_are_published_without_parsing_content() {
        use operit_model::MessagePartData::ToolCallArguments;
        let mut pending = tool_part(
            "t",
            "call-1",
            "run_command",
            "running",
            "<tool>literal</tool>",
        );
        pending.incomplete = true;
        let mut done = pending.clone();
        done.incomplete = false;
        done.arguments = Some(
            ToolCallArguments::from_provider(
                serde_json::json!({"command": "echo 🌙", "timeout": 4}),
            )
            .unwrap(),
        );
        let mut updates = Vec::new();
        push_tool_call(&mut updates, Some(&pending), &done);
        let [acp::SessionUpdate::ToolCallUpdate(update)] = updates.as_slice() else {
            panic!("expected one argument update")
        };
        assert_eq!(
            update.fields.raw_input,
            Some(serde_json::json!({"command": "echo 🌙", "timeout": 4}))
        );
        assert_eq!(update.tool_call_id.0.as_ref(), "call-1");
        assert!(update.fields.title.is_none());
    }

    /// Tool results complete their call and carry the output text.
    #[test]
    fn tool_results_complete_their_call() {
        let mut projection = TurnProjection::default();
        let updates = project(&mut projection, CoreCommandProgress::ChatSnapshot {
            chatId: "chat".into(),
            messageTimestamp: 1,
            parts: vec![
                tool_part("t", "call-1", "run_command", "done", "{}"),
                result_part("r", "call-1", "output"),
            ],
        });
        let completions: Vec<&acp::ToolCallUpdate> = updates
            .iter()
            .filter_map(|update| match update {
                acp::SessionUpdate::ToolCallUpdate(update) => Some(update),
                _ => None,
            })
            .collect();
        let completed = completions
            .iter()
            .find(|update| update.fields.status == Some(acp::ToolCallStatus::Completed))
            .expect("result must complete its call");
        assert_eq!(
            completed.tool_call_id.0.as_ref(),
            "call-1",
            "the completion must reference the tool call id, not the part id"
        );
        let content = completed
            .fields
            .content
            .as_ref()
            .expect("result must carry its output");
        let Some(acp::ToolCallContent::Content(content)) = content.first() else {
            panic!("expected text content");
        };
        let acp::ContentBlock::Text(text) = &content.content else {
            panic!("expected a text block");
        };
        assert_eq!(text.text, "output");
    }

    /// Prompt blocks flatten to text, links, resources, and staged images.
    #[test]
    fn prompts_flatten_to_message_and_attachments() {
        let blocks = vec![
            acp::ContentBlock::Text(acp::TextContent::new("look at this")),
            acp::ContentBlock::ResourceLink(acp::ResourceLink::new("spec", "file:///tmp/spec.md")),
            acp::ContentBlock::Resource(acp::EmbeddedResource::new(
                acp::EmbeddedResourceResource::TextResourceContents(acp::TextResourceContents::new(
                    "embedded body",
                    "embedded://body",
                )),
            )),
        ];
        let (message, attachments) = prompt_content_to_message(&blocks).unwrap();
        assert!(message.contains("look at this"));
        assert!(message.contains("file:///tmp/spec.md"));
        assert!(message.contains("embedded body"));
        assert!(attachments.is_empty());
    }

    /// Audio prompts stay rejected and empty prompts are invalid.
    #[test]
    fn unsupported_and_empty_prompts_are_rejected() {
        let audio = vec![acp::ContentBlock::Audio(acp::AudioContent::new(
            "aGVsbG8=",
            "audio/ogg",
        ))];
        assert!(prompt_content_to_message(&audio).is_err());
        assert!(prompt_content_to_message(&[]).is_err());
    }

    /// The permission outcome maps onto the core result vocabulary.
    #[test]
    fn permission_outcomes_map_to_core_results() {
        assert_eq!(
            permission_result(acp::RequestPermissionOutcome::Cancelled),
            "deny"
        );
        assert_eq!(
            permission_result(acp::RequestPermissionOutcome::Selected(
                acp::SelectedPermissionOutcome::new(acp::PermissionOptionId::new("allow-once"))
            )),
            "allow"
        );
        assert_eq!(
            permission_result(acp::RequestPermissionOutcome::Selected(
                acp::SelectedPermissionOutcome::new(acp::PermissionOptionId::new(
                    "allow-session"
                ))
            )),
            "allow_session"
        );
        assert_eq!(
            permission_result(acp::RequestPermissionOutcome::Selected(
                acp::SelectedPermissionOutcome::new(acp::PermissionOptionId::new("reject-once"))
            )),
            "deny"
        );
    }

    /// Receipt outcomes map onto stop reasons.
    #[test]
    fn receipts_map_to_stop_reasons() {
        let committed = serde_json::json!({"outcome": {"type": "committed", "status": "completed"}});
        let cancelled = serde_json::json!({"outcome": {"type": "committed", "status": "cancelled"}});
        let blocked = serde_json::json!({"outcome": {"type": "blocked"}});
        assert!(matches!(stop_reason_from_receipt(&committed), acp::StopReason::EndTurn));
        assert!(matches!(stop_reason_from_receipt(&cancelled), acp::StopReason::Cancelled));
        assert!(matches!(stop_reason_from_receipt(&blocked), acp::StopReason::EndTurn));
    }

    /// Approval policy names normalize onto ACP mode ids.
    #[test]
    fn mode_names_normalize_to_acp_ids() {
        assert_eq!(normalize_mode_id("ReadOnly"), "read-only");
        assert_eq!(normalize_mode_id("WORKSPACE_WRITE"), "workspace-write");
        assert_eq!(normalize_mode_id("Full"), "full");
        assert!(MODE_IDS.contains(&normalize_mode_id("read-only").as_str()));
    }

    /// The transcript replay reconstructs user and assistant content.
    #[test]
    fn replay_reconstructs_transcript_chunks() {
        let mut user = ChatMessage::new("user".to_string());
        user.parts = vec![MessagePart::markdown("u".into(), 0, "question".into())];
        let mut assistant = ChatMessage::new("ai".to_string());
        assistant.parts = vec![
            MessagePart::thinking("t".into(), 0, "pondering".into()),
            MessagePart::markdown("m".into(), 1, "answer".into()),
        ];
        let updates = replay_updates(&[user, assistant]);
        let kinds: Vec<String> = updates
            .iter()
            .map(|update| match update {
                acp::SessionUpdate::UserMessageChunk(_) => "user".to_string(),
                acp::SessionUpdate::AgentMessageChunk(_) => "agent".to_string(),
                acp::SessionUpdate::AgentThoughtChunk(_) => "thought".to_string(),
                _ => "other".to_string(),
            })
            .collect();
        assert_eq!(kinds, ["user", "thought", "agent"]);
    }

    /// One configured provider model row for selector fixtures.
    fn model_summary(providerId: &str, providerName: &str, modelId: &str, listedName: Option<&str>) -> ProviderModelSummary {
        ProviderModelSummary {
            providerId: providerId.into(),
            providerName: providerName.into(),
            providerTypeId: "openai".into(),
            endpoint: String::new(),
            modelId: modelId.into(),
            capabilities: Default::default(),
            context: Default::default(),
            pricing: None,
            thinking: Default::default(),
            listedName: listedName.map(str::to_string),
        }
    }

    /// One node model surface fixture.
    fn node_models_fixture() -> NodeModels {
        NodeModels {
            global: FunctionModelBinding {
                providerId: "openai".into(),
                modelId: "gpt-5".into(),
                followsChat: false,
            },
            summaries: vec![
                model_summary("openai", "OpenAI", "gpt-5", None),
                model_summary("deepseek", "DeepSeek", "deepseek-chat", Some("DeepSeek Chat")),
            ],
        }
    }

    /// The model option value accepts the inherited default and advertised
    /// ids, and rejects anything else before reaching the core.
    #[test]
    fn model_config_values_map_to_bindings() {
        assert!(matches!(model_binding_for_value(NODE_DEFAULT_MODEL_VALUE), Ok(None)));
        let pinned = model_binding_for_value("deepseek/deepseek-chat").expect("valid id");
        let pinned = pinned.expect("a pinned model carries its binding");
        assert_eq!(pinned.providerId, "deepseek");
        assert_eq!(pinned.modelId, "deepseek-chat");
        assert!(matches!(
            model_binding_for_value("no-slash"),
            Err(error) if error.code == ErrorCode::INVALID_PARAMS
        ));
    }

    /// Model value ids round-trip through parse and reject junk.
    #[test]
    fn model_value_ids_round_trip() {
        let binding = parse_model_value_id("deepseek/deepseek-chat").expect("valid id parses");
        assert_eq!(binding.providerId, "deepseek");
        assert_eq!(binding.modelId, "deepseek-chat");
        assert!(parse_model_value_id("no-slash").is_none());
        assert!(parse_model_value_id("/model").is_none());
        assert!(parse_model_value_id("provider/").is_none());
        assert_eq!(
            model_value_id(&binding.providerId, &binding.modelId),
            "deepseek/deepseek-chat"
        );
    }

    /// Bindings matching the node default report the shared default entry.
    #[test]
    fn current_model_matches_default_shows_default_value() {
        let models = node_models_fixture();
        assert_eq!(current_model_value_id(&models, &models.global), "default");
        let pinned = FunctionModelBinding {
            providerId: "deepseek".into(),
            modelId: "deepseek-chat".into(),
            followsChat: false,
        };
        assert_eq!(
            current_model_value_id(&models, &pinned),
            "deepseek/deepseek-chat"
        );
    }

    /// The selector advertises the model category, every summary, and the default entry.
    #[test]
    fn model_config_options_advertise_the_selector() {
        let models = node_models_fixture();
        let pinned = parse_model_value_id("deepseek/deepseek-chat").expect("valid id");
        let options = model_config_options(&models, &pinned);
        assert_eq!(options.len(), 1);
        let option = &options[0];
        assert_eq!(option.id.0.as_ref(), "model");
        assert_eq!(option.category, Some(acp::SessionConfigOptionCategory::Model));
        let acp::SessionConfigKind::Select(select) = &option.kind else {
            panic!("model option must be a select");
        };
        assert_eq!(select.current_value.0.as_ref(), "deepseek/deepseek-chat");
        let acp::SessionConfigSelectOptions::Ungrouped(options) = &select.options else {
            panic!("expected ungrouped options");
        };
        assert_eq!(options.len(), 3, "default entry plus two summaries");
        assert_eq!(options[0].value.0.as_ref(), "default");
        assert_eq!(options[1].name, "gpt-5");
        assert_eq!(options[2].name, "DeepSeek Chat", "listedName wins over modelId");
    }

    /// Builds one chat state carrying the given pending permission requests.
    fn permission_chat_state(
        requests: Vec<RuntimeHostInteractionToolPermissionRequest>,
    ) -> ChatState {
        use operit_model::InputProcessingState::InputProcessingState;

        ChatState {
            currentChatId: "chat".into(),
            currentChatTitle: "title".into(),
            currentWorkspacePath: None,
            currentFileDirectory: None,
            isLoading: false,
            inputProcessingState: InputProcessingState::Completed,
            hasOlderDisplayHistory: false,
            hasNewerDisplayHistory: false,
            isLoadingDisplayWindow: false,
            pendingQueueMessages: Vec::new(),
            isPendingQueueExpanded: false,
            toolPermissionRequests: requests,
        }
    }

    /// Builds one pending terminal approval as the gateway requester raises it.
    fn terminal_permission_request(request_id: &str) -> RuntimeHostInteractionToolPermissionRequest {
        use operit_runtime::services::RuntimeHostInteractionService::{
            RuntimeHostInteractionToolPermissionTool, RuntimeHostInteractionToolPermissionToolParameter,
        };

        RuntimeHostInteractionToolPermissionRequest {
            requestId: request_id.into(),
            chatId: "chat".into(),
            tool: RuntimeHostInteractionToolPermissionTool {
                name: "super_admin:terminal".into(),
                parameters: vec![RuntimeHostInteractionToolPermissionToolParameter {
                    name: "command".into(),
                    value: "echo ok".into(),
                }],
            },
            description: "Run terminal command: echo ok".into(),
            requestedAtMillis: 42_000,
        }
    }

    /// Wraps a value as one chat state flow event for the watcher's decoder.
    fn chat_state_event(kind: CoreEventKind, value: CoreValue) -> CoreEvent {
        CoreEvent {
            requestId: None,
            target: "$core.internal".into(),
            propertyName: "chatStateFlow".into(),
            kind,
            value,
        }
    }

    /// A delta carrying pending approvals merges onto the snapshot base;
    /// decoding it directly is impossible because untouched fields are absent.
    #[test]
    fn permission_watcher_decodes_approval_deltas() {
        let mut decoder = ChatStateStreamDecoder::default();
        let mut previous = None;
        let (snapshotKind, snapshot) =
            CoreValue::incrementalEvent(&mut previous, toCoreValue(permission_chat_state(Vec::new())).unwrap());
        assert_eq!(snapshotKind, CoreEventKind::Snapshot);
        let state = decoder
            .decode(&chat_state_event(snapshotKind, snapshot))
            .unwrap()
            .expect("snapshot decodes");
        assert!(state.toolPermissionRequests.is_empty());

        let mut previous = decoder.base.clone();
        let (deltaKind, delta) = CoreValue::incrementalEvent(
            &mut previous,
            toCoreValue(permission_chat_state(vec![terminal_permission_request("request-1")])).unwrap(),
        );
        assert_eq!(deltaKind, CoreEventKind::Delta, "one added key rides a delta");
        let state = decoder
            .decode(&chat_state_event(deltaKind, delta))
            .unwrap()
            .expect("merged delta decodes");
        assert_eq!(state.toolPermissionRequests.len(), 1);
        assert_eq!(state.toolPermissionRequests[0].requestId, "request-1");
        assert_eq!(state.toolPermissionRequests[0].tool.name, "super_admin:terminal");
    }

    /// Replaced snapshots refresh the delta base and completion drops it.
    #[test]
    fn permission_watcher_refreshes_and_drops_delta_base() {
        let mut decoder = ChatStateStreamDecoder::default();
        let changed = toCoreValue(permission_chat_state(vec![terminal_permission_request("request-1")])).unwrap();
        let state = decoder
            .decode(&chat_state_event(CoreEventKind::Changed, changed.clone()))
            .unwrap()
            .expect("changed value decodes");
        assert_eq!(state.toolPermissionRequests.len(), 1);

        let decoded = decoder
            .decode(&chat_state_event(CoreEventKind::Completed, CoreValue::emptyMap()))
            .expect("completion is not an error");
        assert!(decoded.is_none());
        assert!(decoder.base.is_none(), "completion drops the base");

        // A later delta without a base is an error, not a silent loss.
        let mut previous = None;
        let (_, delta) = CoreValue::incrementalEvent(
            &mut previous,
            toCoreValue(permission_chat_state(Vec::new())).unwrap(),
        );
        assert!(decoder.decode(&chat_state_event(CoreEventKind::Delta, delta)).is_err());
    }

    /// The raw wire payload the old watcher consumed cannot decode alone:
    /// this locks in why the merge step exists at all.
    #[test]
    fn bare_delta_payload_is_not_decodable_chat_state() {
        let mut previous = Some(toCoreValue(permission_chat_state(Vec::new())).unwrap());
        let (_, delta) = CoreValue::incrementalEvent(
            &mut previous,
            toCoreValue(permission_chat_state(vec![terminal_permission_request("request-1")])).unwrap(),
        );
        assert!(fromCoreValue::<ChatState>(delta).is_err());
    }
}
