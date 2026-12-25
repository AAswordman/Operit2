//! A2A 0.3 JSON-RPC routes and process-local task/context ownership.

use std::collections::HashMap;
use std::sync::Arc;

use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::{mpsc, watch, Mutex};
use uuid::Uuid;

use super::{call_core, CoreRequest};

struct Service {
    authorization: HeaderValue,
    card: Value,
    core: mpsc::Sender<CoreRequest>,
    store: Mutex<Store>,
}

#[derive(Default)]
struct Store {
    tasks: HashMap<String, watch::Sender<Value>>,
    contexts: HashMap<String, Context>,
}

struct Context {
    chat_id: String,
    active: Option<String>,
    // Finalization and cancellation share this gate so an old task can never cancel a new turn.
    gate: Arc<Mutex<()>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SendParams {
    message: Message,
    #[serde(default)]
    configuration: Configuration,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    kind: String,
    role: String,
    message_id: String,
    parts: Vec<Value>,
    context_id: Option<String>,
    task_id: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Configuration {
    blocking: Option<bool>,
    history_length: Option<usize>,
    accepted_output_modes: Option<Vec<String>>,
    push_notification_config: Option<Value>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct TaskParams {
    id: String,
    history_length: Option<usize>,
}

struct RpcError(i32, String);

impl RpcError {
    /// Reports an invalid request parameter without accepting a partial operation.
    fn invalid(message: impl Into<String>) -> Self {
        Self(-32602, message.into())
    }

    /// Reports a native execution or frontend transport failure.
    fn internal(message: impl Into<String>) -> Self {
        Self(-32603, message.into())
    }
}

/// Builds a dedicated listener surface; discovery is public, execution is authenticated.
pub(super) fn router(
    core: mpsc::Sender<CoreRequest>,
    authorization: HeaderValue,
    origin: &str,
) -> Router {
    let service = Arc::new(Service {
        authorization,
        card: json!({
            "protocolVersion":"0.3.0", "name":"Operit2",
            "description":"Operit chat agent using the node's configured models, tools, and permission policy.",
            "url":format!("{}a2a", origin), "preferredTransport":"JSONRPC",
            "version":env!("CARGO_PKG_VERSION"),
            "capabilities":{"streaming":false,"pushNotifications":false,"stateTransitionHistory":false},
            "defaultInputModes":["text/plain"], "defaultOutputModes":["text/plain"],
            "securitySchemes":{"bearer":{"type":"http","scheme":"bearer"}},
            "security":[{"bearer":[]}],
            "skills":[{"id":"chat","name":"Operit chat","description":"Send a text task to Operit and continue its conversation using contextId.","tags":["assistant","tools"]}]
        }),
        core,
        store: Mutex::new(Store::default()),
    });
    Router::new()
        .route("/.well-known/agent-card.json", get(agent_card))
        .route("/a2a", post(rpc))
        .layer(DefaultBodyLimit::max(1024 * 1024))
        .with_state(service)
}

/// Publishes only implemented protocol capabilities and the configured public origin.
async fn agent_card(State(service): State<Arc<Service>>) -> Json<Value> {
    Json(service.card.clone())
}

/// Authenticates before dispatch and preserves JSON-RPC request ids in every response.
async fn rpc(State(service): State<Arc<Service>>, headers: HeaderMap, body: Bytes) -> Response {
    if headers.get(header::AUTHORIZATION) != Some(&service.authorization) {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
        )
            .into_response();
    }
    let request: Value = match serde_json::from_slice(&body) {
        Ok(request) => request,
        Err(_) => return rpc_response(Value::Null, Err(RpcError(-32700, "Parse error".into()))),
    };
    let valid_id = request
        .get("id")
        .is_some_and(|id| id.is_string() || id.is_number());
    if request["jsonrpc"] != "2.0" || !valid_id || !request["method"].is_string() {
        return rpc_response(Value::Null, Err(RpcError(-32600, "Invalid Request".into())));
    }
    let params = request.get("params").cloned().unwrap_or(Value::Null);
    let result = match request["method"].as_str().expect("validated method") {
        "message/send" => send_message(service, params).await,
        "tasks/get" => get_task(&service, params).await,
        "tasks/cancel" => cancel_task(&service, params).await,
        "message/stream" | "tasks/resubscribe" => {
            Err(RpcError(-32004, "Streaming is not supported".into()))
        }
        "tasks/pushNotificationConfig/set"
        | "tasks/pushNotificationConfig/get"
        | "tasks/pushNotificationConfig/list"
        | "tasks/pushNotificationConfig/delete" => Err(RpcError(
            -32003,
            "Push Notification is not supported".into(),
        )),
        _ => Err(RpcError(-32601, "Method not found".into())),
    };
    rpc_response(request["id"].clone(), result)
}

/// Serializes exactly one JSON-RPC result or error envelope.
fn rpc_response(id: Value, result: Result<Value, RpcError>) -> Response {
    Json(match result {
        Ok(result) => json!({"jsonrpc":"2.0","id":id,"result":result}),
        Err(RpcError(code, message)) => {
            json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
        }
    })
    .into_response()
}

/// Validates text-only input before creating any native chat or task.
fn parse_send(params: &Value) -> Result<(SendParams, String), RpcError> {
    let send: SendParams = serde_json::from_value(params.clone())
        .map_err(|error| RpcError::invalid(error.to_string()))?;
    let message = &send.message;
    if message.kind != "message"
        || message.role != "user"
        || message.message_id.trim().is_empty()
        || message
            .context_id
            .as_ref()
            .is_some_and(|id| id.trim().is_empty())
        || message
            .task_id
            .as_ref()
            .is_some_and(|id| id.trim().is_empty())
    {
        return Err(RpcError::invalid(
            "Expected a user message with nonempty identifiers",
        ));
    }
    let mut sections = Vec::new();
    for part in &message.parts {
        match part["kind"].as_str() {
            Some("text") => sections.push(
                part["text"]
                    .as_str()
                    .ok_or_else(|| RpcError::invalid("Text parts require a string text field"))?,
            ),
            Some("file" | "data") => {
                return Err(RpcError(-32005, "Only text parts are supported".into()))
            }
            _ => return Err(RpcError::invalid("Invalid message part kind")),
        }
    }
    let text = sections.join("\n");
    if text.trim().is_empty() {
        return Err(RpcError::invalid("Message text must not be empty"));
    }
    if send.configuration.push_notification_config.is_some() {
        return Err(RpcError(
            -32003,
            "Push Notification is not supported".into(),
        ));
    }
    if send
        .configuration
        .accepted_output_modes
        .as_ref()
        .is_some_and(|modes| !modes.iter().any(|mode| mode == "text/plain"))
    {
        return Err(RpcError(
            -32005,
            "Only text/plain output is supported".into(),
        ));
    }
    Ok((send, text))
}

/// Creates one task, reserves its context, and detaches execution from the HTTP request lifetime.
async fn send_message(service: Arc<Service>, params: Value) -> Result<Value, RpcError> {
    let (send, text) = parse_send(&params)?;
    if let Some(task_id) = &send.message.task_id {
        let store = service.store.lock().await;
        let task = store
            .tasks
            .get(task_id)
            .ok_or_else(|| RpcError(-32001, "Task not found".into()))?;
        if terminal(&task.borrow()) {
            return Err(RpcError::invalid(
                "Terminal tasks cannot be restarted; send a new task with contextId",
            ));
        }
        return Err(RpcError(
            -32004,
            "This task is already running; tool approvals are handled in Operit".into(),
        ));
    }
    let context_id = match send.message.context_id {
        Some(id) => id,
        None => {
            let chat_id = call_core(&service.core, |reply| CoreRequest::Create { reply })
                .await
                .map_err(RpcError::internal)?;
            let chat_id = chat_id
                .as_str()
                .ok_or_else(|| RpcError::internal("Core did not return a chat id"))?
                .to_string();
            let context_id = Uuid::new_v4().to_string();
            service.store.lock().await.contexts.insert(
                context_id.clone(),
                Context {
                    chat_id,
                    active: None,
                    gate: Arc::new(Mutex::new(())),
                },
            );
            context_id
        }
    };
    let task_id = Uuid::new_v4().to_string();
    let mut message = params["message"].clone();
    message["contextId"] = json!(context_id);
    message["taskId"] = json!(task_id);
    let task = json!({"kind":"task","id":task_id,"contextId":context_id,"status":{"state":"working"},"history":[message]});
    let (updates, receiver) = watch::channel(task);
    let (chat_id, gate) = {
        let mut store = service.store.lock().await;
        let context = store.contexts.get_mut(&context_id).ok_or_else(|| {
            RpcError::invalid("Unknown contextId; omit it to create a new conversation")
        })?;
        if context.active.is_some() {
            return Err(RpcError(
                -32004,
                "Another task is running in this context".into(),
            ));
        }
        context.active = Some(task_id.clone());
        let target = (context.chat_id.clone(), context.gate.clone());
        store.tasks.insert(task_id.clone(), updates);
        target
    };
    tokio::spawn(execute(service, task_id, context_id, chat_id, text, gate));
    if send.configuration.blocking.unwrap_or(true) {
        wait_terminal(receiver, send.configuration.history_length).await
    } else {
        Ok(task_view(
            &receiver.borrow(),
            send.configuration.history_length,
        ))
    }
}

/// Runs the native turn once; only the native receipt determines its terminal status.
async fn execute(
    service: Arc<Service>,
    task_id: String,
    context_id: String,
    chat_id: String,
    text: String,
    gate: Arc<Mutex<()>>,
) {
    let result = call_core(&service.core, |reply| CoreRequest::Send {
        chat_id,
        text,
        reply,
    })
    .await;
    let _gate = gate.lock().await;
    let mut store = service.store.lock().await;
    let updates = store.tasks.get(&task_id).expect("registered task");
    let mut task = updates.borrow().clone();
    let (state, output, detail) = match result {
        Ok(receipt) => {
            let output = receipt["aiResponse"].as_str().map(str::to_string);
            match (
                receipt["outcome"]["type"].as_str(),
                receipt["outcome"]["status"].as_str(),
            ) {
                (Some("committed"), Some("completed")) | (Some("consumed"), _) => {
                    ("completed", output, None)
                }
                (Some("committed"), Some("cancelled")) => ("canceled", output, None),
                (Some("blocked"), _) => (
                    "rejected",
                    output,
                    Some("Request was blocked by Operit".to_string()),
                ),
                _ => (
                    "failed",
                    output,
                    Some("Operit returned an unsuccessful turn outcome".to_string()),
                ),
            }
        }
        Err(error) => ("failed", None, Some(error)),
    };
    task["status"] = json!({"state":state});
    if let Some(output) = output.filter(|text| !text.is_empty()) {
        let message = agent_message(&task_id, &context_id, &output);
        task["history"]
            .as_array_mut()
            .expect("task history")
            .push(message);
        task["artifacts"] = json!([{"artifactId":"response","name":"response","parts":[{"kind":"text","text":output}]}]);
    }
    if let Some(detail) = detail {
        task["status"]["message"] = agent_message(&task_id, &context_id, &detail);
    }
    store
        .contexts
        .get_mut(&context_id)
        .expect("registered context")
        .active = None;
    store
        .tasks
        .get(&task_id)
        .expect("registered task")
        .send_replace(task);
}

/// Builds a protocol message without disclosing native chat ids or internal tool traces.
fn agent_message(task_id: &str, context_id: &str, text: &str) -> Value {
    json!({"kind":"message","role":"agent","messageId":Uuid::new_v4().to_string(),"taskId":task_id,"contextId":context_id,"parts":[{"kind":"text","text":text}]})
}

/// Returns only tasks created by this listener, never arbitrary existing Operit chats.
async fn get_task(service: &Service, params: Value) -> Result<Value, RpcError> {
    let params: TaskParams =
        serde_json::from_value(params).map_err(|error| RpcError::invalid(error.to_string()))?;
    let store = service.store.lock().await;
    let task = store
        .tasks
        .get(&params.id)
        .ok_or_else(|| RpcError(-32001, "Task not found".into()))?;
    let result = task_view(&task.borrow(), params.history_length);
    Ok(result)
}

/// Cancels the native turn and waits for its receipt instead of fabricating a canceled state.
async fn cancel_task(service: &Service, params: Value) -> Result<Value, RpcError> {
    let params: TaskParams =
        serde_json::from_value(params).map_err(|error| RpcError::invalid(error.to_string()))?;
    let (receiver, chat_id, gate) = {
        let store = service.store.lock().await;
        let task = store
            .tasks
            .get(&params.id)
            .ok_or_else(|| RpcError(-32001, "Task not found".into()))?;
        let snapshot = task.borrow();
        let context = store
            .contexts
            .get(snapshot["contextId"].as_str().expect("task context"))
            .expect("registered context");
        (
            task.subscribe(),
            context.chat_id.clone(),
            context.gate.clone(),
        )
    };
    {
        let _gate = gate.lock().await;
        if terminal(&receiver.borrow()) {
            return Err(RpcError(-32002, "Task cannot be canceled".into()));
        }
        call_core(&service.core, |reply| CoreRequest::Cancel {
            chat_id,
            reply,
        })
        .await
        .map_err(RpcError::internal)?;
    }
    let task = wait_terminal(receiver, params.history_length).await?;
    if task["status"]["state"] != "canceled" {
        return Err(RpcError(
            -32002,
            "The native turn did not settle as canceled".into(),
        ));
    }
    Ok(task)
}

/// Observes a terminal receipt without retaining the global task-store lock.
async fn wait_terminal(
    mut receiver: watch::Receiver<Value>,
    history_length: Option<usize>,
) -> Result<Value, RpcError> {
    loop {
        {
            let task = receiver.borrow_and_update();
            if terminal(&task) {
                return Ok(task_view(&task, history_length));
            }
        }
        receiver
            .changed()
            .await
            .map_err(|_| RpcError::internal("Task observation ended before completion"))?;
    }
}

/// Recognizes immutable terminal states defined by A2A 0.3.
fn terminal(task: &Value) -> bool {
    matches!(
        task["status"]["state"].as_str(),
        Some("completed" | "canceled" | "failed" | "rejected")
    )
}

/// Applies historyLength to a response copy without truncating retained task history.
fn task_view(task: &Value, history_length: Option<usize>) -> Value {
    let mut task = task.clone();
    if let Some(limit) = history_length {
        let history = task["history"].as_array_mut().expect("task history");
        history.drain(..history.len().saturating_sub(limit));
    }
    task
}
