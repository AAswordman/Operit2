//! A single approved A2A tool call and its MOSS receipt. No transport, retries or file imports.
//! Persist the dispatch intent before invoking the tool. Resolve only the matching invocation's
//! original results, never model text or a conversation projection. Treat all text as inert.

use super::A2ARepository::{
    configured_interface, package_name, validate_config, validate_id, A2AConfig, Interface,
};
use crate::tools::ToolResultDataClasses::ToolResultData;
use crate::ToolExecutionManager::{AITool, ToolExecutionBatch, ToolInvocation, ToolParameter};
use operit_model::MessagePart::MessagePartKind;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

const MAX_RECEIPT_BYTES: usize = 256 * 1024;
const MAX_TEXT_BYTES: usize = 8192;
const MAX_ARTIFACTS: usize = 8;
const MAX_PARTS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Submitted,
    Working,
    InputRequired,
    AuthRequired,
    Completed,
    Failed,
    Canceled,
    Rejected,
}

impl State {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Canceled | Self::Rejected)
    }
}

/// Persist only in trusted local task storage, scoped to the authorizing identity and node.
/// The fingerprint binds the confirmed IDs and state to the connection, tenant, endpoint and dialect.
/// It is not an authorization token. Every call still requires the normal tool policy.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Task {
    pub id: String,
    pub context_id: String,
    pub state: State,
    source: [u8; 32],
}

// Reject edited or partially restored snapshots, including a locally invented input request.
fn task_source(route: &[u8; 32], id: &str, context: &str, state: State) -> Option<[u8; 32]> {
    let mut hash = Sha256::new();
    hash.update(route);
    serde_json::to_writer(&mut hash, &(id, context, state)).ok()?;
    Some(hash.finalize().into())
}

pub enum Request<'a> {
    SendMessage(&'a str),
    /// A user-approved answer to the last confirmed input request on this exact task.
    FollowUp(&'a Task, &'a str),
    GetTask(&'a Task),
    CancelTask(&'a Task),
}

#[derive(Debug, PartialEq, Eq)]
pub struct TextArtifact {
    pub artifact_id: String,
    pub text: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Reply {
    Message {
        message_id: String,
        context_id: Option<String>,
        text: String,
    },
    Task {
        task: Task,
        status_text: Option<String>,
        artifacts: Vec<TextArtifact>,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    InvalidRequest,
    /// The server may have accepted the message. Never automatically send it again.
    AcceptanceUnknown,
    QueryUnconfirmed,
    /// A matching snapshot can show that completion won the race with cancellation.
    CancelUnconfirmed { observed: Option<State> },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Send,
    Get,
    Cancel,
}

/// Consumed by confirm. Contains no credentials, URLs or outbound message content.
pub struct Pending {
    call_id: String,
    tool_name: String,
    source: [u8; 32],
    legacy: bool,
    target: Option<Task>,
    operation: Operation,
}

fn resolve(connection: &str, config: &A2AConfig) -> Result<(Interface, url::Origin), Error> {
    validate_id(connection).map_err(|_| Error::InvalidRequest)?;
    if config.disabled {
        return Err(Error::InvalidRequest);
    }
    validate_config(config).map_err(|_| Error::InvalidRequest)?;
    configured_interface(config).map_err(|_| Error::InvalidRequest)
}

/// Actual JSON-RPC origin for a confirmation dialog. Never discovers a card or returns
/// paths, queries, credentials, headers or the original error text.
pub fn destination(connection: &str, config: &A2AConfig) -> Result<String, Error> {
    let (_, origin) = resolve(connection, config)?;
    Ok(origin.ascii_serialization())
}

/// Opaque local approval snapshot. Feed the entire saved configuration straight into
/// the digest, including the headers and card. Never log or send the snapshot.
pub fn version(connection: &str, config: &A2AConfig) -> Result<String, Error> {
    let (selected, _) = resolve(connection, config)?;
    let mut hash = Sha256::new();
    serde_json::to_writer(
        &mut hash,
        &("moss.a2a.v1", connection, selected.url, selected.tenant, selected.version, config),
    )
    .map_err(|_| Error::InvalidRequest)?;
    Ok(format!("{:x}", hash.finalize()))
}

#[derive(PartialEq, Eq)]
struct Dispatch {
    connection: String,
    version: String,
    operation: String,
}

tokio::task_local! {
    // A conflicting nested scope stays closed until its parent resumes.
    static DISPATCH: Option<Dispatch>;
}

/// Pin native MOSS dispatch to the approval. Await the existing tool invocation directly
/// in the background run. A separately spawned task does not inherit task-local state.
/// This scope does not grant tool access or put authorization data in tool arguments.
pub async fn scoped<T>(
    connection: &str,
    version: &str,
    operation: &str,
    work: impl std::future::Future<Output = T>,
) -> T {
    let requested = Dispatch {
        connection: connection.into(),
        version: version.into(),
        operation: operation.into(),
    };
    let conflict = DISPATCH.try_with(|outer| outer.as_ref() != Some(&requested));
    let grant = (!matches!(conflict, Ok(true))).then_some(requested);
    DISPATCH.scope(grant, work).await
}

pub(super) fn dispatch_in_scope() -> bool {
    DISPATCH.try_with(|_| ()).is_ok()
}

/// Check the exact snapshot that invoke will use, before discovery, saving or HTTP.
/// Keep unscoped client errors intact. Scope failures disclose no configuration details.
pub(super) fn checked_config(
    connection: &str,
    operation: &str,
    loaded: Result<A2AConfig, String>,
) -> Result<A2AConfig, String> {
    let check = DISPATCH.try_with(|current| {
        let (Some(grant), Ok(config)) = (current, &loaded) else { return false };
        grant.connection == connection
            && grant.operation == operation
            && matches!(operation, "send_message" | "get_task" | "cancel_task")
            && !config.card.is_null()
            && version(connection, config).is_ok_and(|actual| actual == grant.version)
    });
    if matches!(check, Ok(false)) {
        return Err("MOSS A2A dispatch no longer matches the approved connection or operation".into());
    }
    loaded
}

/// Use the enabled connection's saved config. Submit the returned tool alone through the
/// existing approval path, keeping the pending receipt with that specific invocation.
pub fn prepare(
    connection: &str,
    config: &A2AConfig,
    request: Request<'_>,
) -> Result<(ToolInvocation, Pending), Error> {
    let (selected, _) = resolve(connection, config)?;
    let legacy = selected.version.starts_with("0.3");
    let mut hash = Sha256::new();
    for field in [connection, &selected.url, &selected.tenant] {
        hash.update((field.len() as u64).to_be_bytes());
        hash.update(field.as_bytes());
    }
    hash.update([u8::from(legacy)]);
    let source: [u8; 32] = hash.finalize().into();
    let (operation, target, message) = match request {
        Request::SendMessage(text) => (Operation::Send, None, Some(text)),
        Request::FollowUp(task, text) if task.state == State::InputRequired => {
            (Operation::Send, Some(task), Some(text))
        }
        Request::FollowUp(..) => return Err(Error::InvalidRequest),
        Request::GetTask(task) => (Operation::Get, Some(task), None),
        Request::CancelTask(task) => (Operation::Cancel, Some(task), None),
    };
    let method = match operation {
        Operation::Send => "send_message",
        Operation::Get => "get_task",
        Operation::Cancel => "cancel_task",
    };
    let mut parameters = Vec::new();
    if let Some(text) = message {
        if text.trim().is_empty() {
            return Err(Error::InvalidRequest);
        }
        parameters.push(ToolParameter { name: "message".into(), value: text.into() });
    }
    if let Some(task) = target {
        if task.state.is_terminal() || !valid_id(&task.id) || !valid_id(&task.context_id)
            || task_source(&source, &task.id, &task.context_id, task.state) != Some(task.source)
        {
            return Err(Error::InvalidRequest);
        }
        parameters.push(ToolParameter { name: "task_id".into(), value: task.id.clone() });
        if operation == Operation::Send {
            parameters.push(ToolParameter { name: "context_id".into(), value: task.context_id.clone() });
        }
    }
    let tool = AITool { name: format!("{}:{method}", package_name(connection)), parameters };
    let call_id = uuid::Uuid::new_v4().to_string();
    let pending = Pending {
        call_id: call_id.clone(),
        tool_name: tool.name.clone(),
        source,
        legacy,
        target: target.cloned(),
        operation,
    };
    Ok((ToolInvocation { tool, callId: call_id.clone(), partId: call_id }, pending))
}

impl Pending {
    /// Pass None for a lost response. A successful tool execution alone never confirms
    /// acceptance or cancellation. Errors deliberately omit remote diagnostics.
    pub fn confirm(self, batch: Option<&ToolExecutionBatch>) -> Result<Reply, Error> {
        let reply = batch.and_then(|b| self.parse(b)).ok_or(match self.operation {
            Operation::Send => Error::AcceptanceUnknown,
            Operation::Get => Error::QueryUnconfirmed,
            Operation::Cancel => Error::CancelUnconfirmed { observed: None },
        })?;
        if let Reply::Task { task, .. } = &reply {
            if self.operation == Operation::Cancel && task.state != State::Canceled {
                return Err(Error::CancelUnconfirmed { observed: Some(task.state) });
            }
        }
        Ok(reply)
    }

    fn parse(&self, batch: &ToolExecutionBatch) -> Option<Reply> {
        let [part] = batch.parts.as_slice() else { return None };
        let [result] = batch.results.as_slice() else { return None };
        if part.kind != MessagePartKind::ToolResult || part.incomplete
            || part.toolCallId.as_ref() != Some(&self.call_id)
            || part.toolName.as_ref() != Some(&self.tool_name)
            || part.attributes.get("status").map(String::as_str) != Some("success")
            || !result.success || result.error.is_some() || result.toolName != self.tool_name
        {
            return None;
        }
        let ToolResultData::StringResultData(data) = &result.result else { return None };
        if data.value.len() > MAX_RECEIPT_BYTES {
            return None;
        }
        // The existing client has already verified the JSON-RPC id and unwrapped result.
        let value: Value = serde_json::from_str(&data.value).ok()?;
        let mut budget = MAX_TEXT_BYTES;
        let body = match (self.operation, self.legacy) {
            (Operation::Send, true) if self.target.is_none() && value["kind"] == "message" => {
                return message(&value, true, None, &mut budget);
            }
            (Operation::Send, false) => {
                if value.as_object()?.len() != 1 {
                    return None;
                }
                if self.target.is_none() {
                    if let Some(reply) = value.get("message") {
                        return message(reply, false, None, &mut budget);
                    }
                }
                value.get("task")?
            }
            _ => &value,
        };
        if !kind(body, self.legacy, "task")
            || !only(body, &["kind", "id", "contextId", "status", "artifacts", "history", "metadata"])
        {
            return None;
        }
        let id = identifier(&body["id"])?;
        let context = identifier(&body["contextId"])?;
        if self.target.as_ref().is_some_and(|t| t.id != id || t.context_id != context) {
            return None;
        }
        let status = &body["status"];
        if !only(status, &["state", "message", "timestamp"]) {
            return None;
        }
        let state = match (self.legacy, status["state"].as_str()?) {
            (true, "submitted") | (false, "TASK_STATE_SUBMITTED") => State::Submitted,
            (true, "working") | (false, "TASK_STATE_WORKING") => State::Working,
            (true, "input-required") | (false, "TASK_STATE_INPUT_REQUIRED") => State::InputRequired,
            (true, "auth-required") | (false, "TASK_STATE_AUTH_REQUIRED") => State::AuthRequired,
            (true, "completed") | (false, "TASK_STATE_COMPLETED") => State::Completed,
            (true, "failed") | (false, "TASK_STATE_FAILED") => State::Failed,
            (true, "canceled") | (false, "TASK_STATE_CANCELED") => State::Canceled,
            (true, "rejected") | (false, "TASK_STATE_REJECTED") => State::Rejected,
            _ => return None,
        };
        let task = Task {
            id: id.into(),
            context_id: context.into(),
            state,
            source: task_source(&self.source, id, context, state)?,
        };
        let status_text = match status.get("message") {
            Some(msg) => {
                let Reply::Message { text, .. } = message(msg, self.legacy, Some(&task), &mut budget)?
                else { return None };
                Some(text)
            }
            None => None,
        };
        let mut artifacts = Vec::<TextArtifact>::new();
        if let Some(items) = body.get("artifacts") {
            let items = items.as_array()?;
            if items.len() > MAX_ARTIFACTS {
                return None;
            }
            for item in items {
                if !only(item, &["artifactId", "name", "description", "parts", "metadata", "extensions"]) {
                    return None;
                }
                if let Some(name) = item.get("name") {
                    let name = name.as_str()?;
                    if !valid_id(name) || name.contains(':') {
                        return None;
                    }
                }
                let artifact_id = identifier(&item["artifactId"])?;
                if artifacts.iter().any(|a| a.artifact_id == artifact_id) {
                    return None;
                }
                artifacts.push(TextArtifact {
                    artifact_id: artifact_id.into(),
                    text: plain_text(item, self.legacy, &mut budget)?,
                });
            }
        }
        Some(Reply::Task { task, status_text, artifacts })
    }
}

fn only(value: &Value, fields: &[&str]) -> bool {
    value.as_object().is_some_and(|v| v.keys().all(|key| fields.contains(&key.as_str())))
}

fn kind(value: &Value, legacy: bool, expected: &str) -> bool {
    if legacy {
        value["kind"] == expected
    } else {
        value.get("kind").is_none()
    }
}

fn valid_id(id: &str) -> bool {
    !matches!(id, "" | "." | "..") && id.len() <= 256 && id.trim() == id
        && !id.contains(['/', '\\']) && !id.chars().any(char::is_control)
}

fn identifier(value: &Value) -> Option<&str> {
    value.as_str().filter(|id| valid_id(id))
}

fn message(body: &Value, legacy: bool, task: Option<&Task>, budget: &mut usize) -> Option<Reply> {
    if !only(body, &["kind", "role", "messageId", "taskId", "contextId", "parts",
        "metadata", "extensions", "referenceTaskIds"])
        || !kind(body, legacy, "message")
        || body["role"] != if legacy { "agent" } else { "ROLE_AGENT" }
    {
        return None;
    }
    let context_id = match body.get("contextId") {
        Some(context) => {
            let id = identifier(context)?;
            if task.is_some_and(|t| t.context_id != id) {
                return None;
            }
            Some(id.to_owned())
        }
        None => None,
    };
    // A stand-alone message cannot create or silently rebind a task.
    if let Some(id) = body.get("taskId") {
        if identifier(id)? != task?.id.as_str() {
            return None;
        }
    }
    Some(Reply::Message {
        message_id: identifier(&body["messageId"])?.into(),
        context_id,
        text: plain_text(body, legacy, budget)?,
    })
}

/// The budget is shared by status and all artifacts. Reject the entire projection on
/// overflow or mixed content, including a text part with an extra URL or inline file.
fn plain_text(body: &Value, legacy: bool, budget: &mut usize) -> Option<String> {
    let parts = body["parts"].as_array()?;
    if parts.is_empty() || parts.len() > MAX_PARTS {
        return None;
    }
    let mut text = String::new();
    for part in parts {
        if !only(part, &["kind", "text", "metadata", "mediaType"])
            || !kind(part, legacy, "text")
            || part.get("mediaType").is_some_and(|m| legacy || m != "text/plain")
        {
            return None;
        }
        let content = part["text"].as_str()?;
        *budget = budget.checked_sub(content.len())?;
        if content.chars().any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t')) {
            return None;
        }
        text.push_str(content);
    }
    (!text.trim().is_empty()).then_some(text)
}
