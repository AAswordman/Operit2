//! Route only the selected terminal operation. Native SDK streams retain their own
//! observation handles, admission lock and authenticated plugin owner.
use super::*;
use crate::files::FileToolRouting::execution_node;
use crate::ToolExecutionManager::{PreparedToolInvocation, RegisteredToolExecutor, SharedToolExecutor, ToolCall};
use crate::tools::ToolResultDataClasses::{stringResultData, JsonResultData};
use operit_plugin_sdk::javascript::{
    JsDeviceToolAction, JsDeviceToolCall, JsToolCallRequest, JsToolCallResult, JsToolCallResultData,
};
use operit_plugin_sdk::js_sdk::tool_types::BuiltinToolName;
use serde_json::{json, Value};

const SESSION_PREFIX: &str = "terminal://";
const OUTPUT_BYTES: usize = 8192;
const SCREEN_BYTES: usize = 4096;
const VIEW: &str = "terminal";

pub(crate) fn routed_terminal(inner: RegisteredToolExecutor) -> RegisteredToolExecutor {
    RegisteredToolExecutor::Shared(Arc::new(RoutedTerminal(inner)))
}

pub(super) fn model_request(tool: &AITool) -> bool {
    optionalParameterValue(tool, "result_format").as_deref() == Some(VIEW)
}

struct RoutedTerminal(RegisteredToolExecutor);

/// A handle records the canonical execution node, never a display name. Raw SDK
/// IDs stay valid in their existing local or explicitly selected device context.
fn split_handle(id: &str) -> Result<(Option<&str>, &str), String> {
    let invalid = "[invalid_session] Supply the exact session_id returned by an interactive session";
    if id.is_empty() || id.trim() != id || id.contains('\0') { return Err(invalid.into()); }
    let Some(rest) = id.strip_prefix(SESSION_PREFIX) else { return Ok((None, id)); };
    let (owner, session) = rest.split_once('/').ok_or(invalid)?;
    if owner.is_empty() || owner.chars().any(|c| c.is_control() || c.is_whitespace())
        || session.is_empty() || session.trim() != session || session.starts_with(SESSION_PREFIX)
    {
        return Err(invalid.into());
    }
    Ok((Some(owner), session))
}

#[derive(Debug)]
struct Route {
    call: ToolCall,
    selector: Option<String>,
    owner: Option<String>,
    project: bool,
    one_shot: bool,
    profile_revision: Option<u64>,
}

impl Route {
    fn parse(request: &ToolCall, model: bool) -> Result<Self, String> {
        let one_shot = super::super::StandardTerminalStreaming::one_shot_requested(request)?;
        let mut call = request.clone();
        let profile_revision = call.parameters.remove("moss_profile_revision")
            .map(|v| v.as_str().and_then(|s| s.parse::<u64>().ok())
                .ok_or("[invalid_arguments] Invalid execution environment revision")).transpose()?;
        let selector = match call.parameters.remove("node_id") {
            Some(Value::String(id)) if !id.trim().is_empty() => Some(id),
            Some(_) => return Err("[node_unknown] node_id must be nonblank text".into()),
            None => None,
        };
        let mut owner = None;
        if let Some(value) = call.parameters.get_mut("session_id") {
            let id = value.as_str().ok_or("[invalid_session] session_id must be text")?;
            let (node, session) = split_handle(id)?;
            owner = node.map(str::to_owned);
            *value = Value::String(session.to_owned());
        }
        let view = call.parameters.remove("result_format");
        let project = model || view.as_ref().and_then(Value::as_str) == Some(VIEW);
        // These operations need the projection at the Host boundary (profile
        // revision and nonzero command receipts). Other SDK decoders stay strict.
        if project && matches!(call.name.as_str(), "get_terminal_info" | "execute_hidden_terminal_command") {
            call.parameters.insert("result_format".into(), json!(VIEW));
        }
        Ok(Self { call, selector, owner, project, one_shot, profile_revision })
    }

    fn target<'a>(&self, state: &'a RuntimeCoreNodeRouteState) -> Result<&'a str, String> {
        let selector = self.selector.as_deref().or(self.owner.as_deref())
            .ok_or("[node_unknown] Missing terminal target")?;
        let node = execution_node(state, selector, "terminal")?;
        if self.owner.as_deref().is_some_and(|owner| owner != node) {
            return Err("[session_node_mismatch] This session belongs to another node. Use its original handle without overriding node_id.".into());
        }
        Ok(node)
    }

    fn remote_request(mut self, node: &str) -> Result<JsToolCallRequest, String> {
        let wait = match self.call.name.as_str() {
            "execute_hidden_terminal_command" => HIDDEN_TERMINAL_TIMEOUT_MS,
            "execute_in_terminal_session" | "execute_in_terminal_session_streaming" =>
                super::super::StandardTerminalStreaming::DEFAULT_WAIT_MS,
            _ => 0,
        };
        let budget = match self.call.parameters.get("timeout_ms") {
            Some(Value::String(value)) => value.parse::<u64>().map_err(|_| "Invalid timeout_ms")?,
            Some(value) => value.as_u64().ok_or("Invalid timeout_ms")?,
            None => wait,
        };
        let device = JsDeviceToolCall {
            node_id: node.to_owned(), invocation_id: uuid::Uuid::new_v4().to_string(),
            action: JsDeviceToolAction::Execute,
            timeout_ms: if self.call.name == "get_terminal_info" && self.call.parameters.contains_key("check_programs") {
                4_500
            } else { budget.saturating_add(15_000).clamp(60_000, 86_400_000) },
        };
        device.validate()?;
        if let Some(revision) = self.profile_revision {
            self.call.parameters.insert("moss_profile_revision".into(), json!(revision.to_string()));
        }
        if self.project { self.call.parameters.insert("result_format".into(), json!(VIEW)); }
        Ok(JsToolCallRequest {
            tool_type: "default".into(), tool_name: self.call.name,
            parameters: self.call.parameters, device: Some(device),
        })
    }
}

impl SharedToolExecutor for RoutedTerminal {
    fn prepare<'a>(&'a self, request: &'a ToolCall, context: &'a ToolInvocationContext, check_access: bool)
        -> Result<PreparedToolInvocation<'a>, String>
    {
        // Do not change direct ToolPkg results into presentation envelopes.
        if !check_access && !request.parameters.contains_key("node_id")
            && !request.parameters.contains_key("result_format")
            && !request.parameters.contains_key("one_shot")
            && !request.parameters.get("session_id").and_then(Value::as_str)
                .is_some_and(|id| id.starts_with(SESSION_PREFIX))
        {
            return self.0.prepare(request, context, check_access);
        }
        let route = Route::parse(request, check_access)?;
        // Admission is always the original operation's declaration, including
        // WRITE for hidden commands. Route lookup and execution happen afterwards.
        let access = self.0.prepare(&route.call, context, check_access)?.access;
        Ok(PreparedToolInvocation {
            access,
            invoke: Box::pin(async move {
                match self.invoke(route, context).await {
                    Ok(results) => results,
                    Err(error) => vec![failure(&request.name, error)],
                }
            }),
        })
    }
}

impl RoutedTerminal {
    async fn invoke(&self, route: Route, context: &ToolInvocationContext) -> Result<Vec<ToolResult>, String> {
        let local = || -> Result<String, String> {
            let storage = context.host().getContext().runtimeStorageHost
                .ok_or("[node_unavailable] Runtime storage unavailable")?;
            CoreNodeIdentityStore::new(storage).identity().map(|node| node.nodeId)
                .map_err(|error| format!("[node_unavailable] {error}"))
        };
        let node = local()?;
        let requested = route.selector.as_deref().or(route.owner.as_deref());
        if requested.is_some_and(|id| id != node) {
            let runtime = context.host().runtimeSupport();
            let state = runtime.coreNodeRouteState().map_err(|error| format!("[routing_unavailable] {error}"))?;
            if state.currentNodeId != node {
                return Err("[node_changed] Terminal identity changed before dispatch".into());
            }
            let target = route.target(&state)?;
            if target != node {
                let name = route.call.name.clone();
                let projected = route.project;
                let one_shot = route.one_shot;
                let request = route.remote_request(target)?;
                let reply = runtime.executeDeviceTool(request).await;
                let result = peer_result(&name, target, projected, reply)?;
                if one_shot && projected { verify_one_shot_reply(&result, target)?; }
                return Ok(vec![result]);
            }
        } else if route.owner.as_deref().is_some_and(|owner| owner != node) {
            return Err("[session_node_mismatch] The local node does not own this terminal session".into());
        }
        if let Some(expected) = route.profile_revision {
            let host = context.host().getContext().terminalHost.ok_or("Terminal host unavailable")?;
            if host.terminalProfileSettings().map_err(|e| e.message)?.revision != expected {
                return Err("[moss_environment_changed] 执行环境已变更，命令未启动，请重新核实依赖。".into());
            }
        }
        let prepared = self.0.prepare(&route.call, context, false)?;
        let mut results = prepared.invoke.await;
        if route.project {
            let session = route.call.parameters.get("session_id").and_then(Value::as_str);
            for result in &mut results { project(result, &node, session, route.one_shot); }
        }
        Ok(results)
    }
}

fn failure(tool: &str, error: String) -> ToolResult {
    ToolResult { toolName: tool.into(), success: false, result: stringResultData(""), error: Some(error) }
}

fn peer_result(name: &str, node: &str, projected: bool, reply: JsToolCallResult) -> Result<ToolResult, String> {
    let invalid = || format!("[invalid_peer_result] Invalid {name} response from node_id={node}");
    let JsToolCallResultData::Value(value) = reply.data else { return Err(invalid()); };
    if !reply.success && value.get("__type").and_then(Value::as_str) != Some("PresentedResultData") {
        let error = reply.error.ok_or_else(invalid)?;
        if error.starts_with("[moss_environment_changed]") || error.starts_with("[permission_denied]")
            || error.starts_with("[remote_approval_required]") || error.starts_with("[session_not_registered]") {
            return Err(error);
        }
        if matches!(error.as_str(), "AI tools are disabled." | "User denied the tool execution.") {
            return Err("[permission_denied] 目标设备拒绝本次工具调用。".into());
        }
        let class = if error.contains("timed out") { "[device_timeout] Outcome unknown. Check before repeating." }
            else { "[device_error]" };
        return Err(format!("{class} node_id={node} {error}"));
    }
    let result = match value {
        Value::String(text) if name == "input_in_terminal_session" => stringResultData(text),
        data => serde_json::from_value::<ToolResultData>(data).map_err(|_| invalid())?,
    };
    if reply.success && !BuiltinToolName::from_name(name).is_some_and(|tool| tool.accepts_runtime_result(&result)) {
        return Err(invalid());
    }
    if projected {
        let ToolResultData::PresentedResultData(data) = &result else { return Err(invalid()); };
        let ToolResultData::JsonResultData(model) = data.model.as_ref() else { return Err(invalid()); };
        if model.value.get("nodeId").and_then(Value::as_str) != Some(node) { return Err(invalid()); }
    }
    if !reply.success && reply.error.is_none() { return Err(invalid()); }
    Ok(ToolResult { toolName: name.into(), success: reply.success, result, error: reply.error })
}

/// The caller cannot claim closure on a peer's behalf. Require the projected
/// receipt to agree with the typed command outcome, including nonzero exits.
fn verify_one_shot_reply(result: &ToolResult, node: &str) -> Result<(), String> {
    let invalid = || "[invalid_peer_result] One-shot lifecycle unconfirmed. Do not resubmit.".to_string();
    let ToolResultData::TerminalCommandResultData(command) = result.result.displayData() else {
        return if result.success { Err(invalid()) } else { Ok(()) };
    };
    let model = result.result.modelData();
    let ToolResultData::JsonResultData(model) = model.as_ref() else { return Err(invalid()); };
    let expected = if command.timedOut { "running" } else { "closed" };
    let handle = format!("{SESSION_PREFIX}{node}/{}", command.sessionId);
    if model.value["sessionState"] != expected
        || model.value["sessionId"].as_str() != Some(handle.as_str())
        || model.value["timedOut"] != command.timedOut
        || model.value["state"] != command_state(command.exitCode, command.timedOut, true)
        || model.value["exitCode"] != json!((!command.timedOut).then_some(command.exitCode))
        || result.success != (command.timedOut || command.exitCode == 0)
    {
        return Err(invalid());
    }
    Ok(())
}

fn presented(display: ToolResultData, value: Value) -> ToolResultData {
    ToolResultData::presented(display, ToolResultData::JsonResultData(JsonResultData { value }))
}

pub(super) fn observation(mut receipt: TerminalCommandResultData) -> ToolResultData {
    let total = clip(&mut receipt.output, SCREEN_BYTES, true);
    let value = json!({
        "sessionId":receipt.sessionId, "commandRunning":receipt.timedOut,
        "state":command_state(receipt.exitCode, receipt.timedOut, true),
        "sessionState":if receipt.timedOut { "running" } else { "closed" },
        "exitCode":(!receipt.timedOut).then_some(receipt.exitCode),
        "content":receipt.output, "returnedBytes":receipt.output.len(),
        "totalBytes":total, "truncated":total > receipt.output.len(),
    });
    presented(ToolResultData::TerminalSessionScreenResultData(TerminalSessionScreenResultData {
        sessionId:receipt.sessionId, platform:receipt.platform, terminal:receipt.terminal,
        terminalType:receipt.terminalType, content:receipt.output, commandRunning:receipt.timedOut,
        rows:0, cols:0,
    }), value)
}

/// Advertise the Host's actual profile registry revision. Do not infer a shell
/// binary version from a profile name or execute an extra probing command.
pub(super) fn capabilities(mut info: TerminalInfoResultData, schema: u32, revision: u64) -> ToolResultData {
    let count = info.profiles.len();
    if let Some(index) = info.profiles.iter().position(|profile| profile.id == info.defaultProfileId) {
        info.profiles.swap(0, index);
    }
    let mut truncated = count > 32 || info.types.len() > 32;
    info.profiles.truncate(32);
    info.types.truncate(32);
    for profile in &mut info.profiles {
        truncated |= clip(&mut profile.name, 128, false) > 128;
    }
    for kind in &mut info.types {
        truncated |= clip(&mut kind.description, 192, false) > 192;
    }
    let display = ToolResultData::TerminalInfoResultData(info);
    let mut value = display.toBusinessValue();
    value["profileRevision"] = json!(revision);
    value["profileSchemaVersion"] = json!(schema);
    value["profileCount"] = json!(count);
    value["truncated"] = json!(truncated);
    value["shortCommand"] = json!("execute_hidden_terminal_command");
    value["oneShotCommand"] = json!({"tool":"execute_in_terminal_session", "one_shot":true});
    presented(display, value)
}

pub(super) fn program_receipt(
    info: TerminalInfoResultData, schema: u32, revision: u64, names: Vec<String>, present: bool,
) -> ToolResultData {
    let value = json!({
        "profileRevision":revision, "profileSchemaVersion":schema, "defaultProfileId":info.defaultProfileId,
        "terminalType":info.terminalType, "checkedPrograms":names, "programsAvailable":present,
    });
    presented(ToolResultData::TerminalInfoResultData(info), value)
}

fn clip(text: &mut String, max: usize, tail: bool) -> usize {
    let total = text.len();
    if total > max {
        if tail {
            let mut from = total - max;
            while !text.is_char_boundary(from) { from += 1; }
            text.drain(..from);
        } else {
            let mut end = max;
            while !text.is_char_boundary(end) { end -= 1; }
            text.truncate(end);
        }
    }
    total
}

fn error_code(error: &str) -> &'static str {
    if error.contains("[cleanup_unconfirmed]") { "cleanup_unconfirmed" }
    else if error.contains("[ownership_unconfirmed]") { "ownership_unconfirmed" }
    else if error.contains("[session_closed]") { "session_closed" }
    else if error.contains("[session_not_registered]") || error.contains("session is not registered") { "session_not_registered" }
    else if error.contains("[session_busy]") || error.contains("running command") { "session_busy" }
    else if error.contains("cwd") || error.contains("working directory") || error.contains("file directory") { "cwd_invalid" }
    else if error.contains("profile") || error.contains("interpreter") { "profile_unavailable" }
    else if error.contains("permission") || error.contains("Permission") { "permission_denied" }
    else { "terminal_error" }
}

fn command_state(code: i32, timed_out: bool, interactive: bool) -> &'static str {
    match (timed_out, interactive, code) {
        (true, true, _) => "running",
        (true, false, _) => "timeout",
        (false, _, 0) => "completed",
        (false, _, _) => "nonzero_exit",
    }
}

fn project(result: &mut ToolResult, node: &str, session: Option<&str>, one_shot: bool) {
    let handle = |id: &str| format!("{SESSION_PREFIX}{node}/{id}");
    let display = std::mem::replace(&mut result.result, stringResultData(""));
    let mut display = match display {
        ToolResultData::PresentedResultData(mut data) => {
            if let ToolResultData::JsonResultData(model) = data.model.as_mut() {
                model.value["nodeId"] = json!(node);
                if result.toolName == "get_terminal_session_screen" {
                    if let Some(id) = model.value["sessionId"].as_str().map(handle) {
                        model.value["sessionId"] = json!(id);
                    }
                }
            }
            result.result = ToolResultData::PresentedResultData(data);
            return;
        }
        other => other,
    };
    let mut model = match &mut display {
        ToolResultData::TerminalSessionCreationResultData(data) => json!({
            "state":"open", "sessionId":handle(&data.sessionId), "sessionName":data.sessionName,
            "terminalType":data.terminalType, "platform":data.platform, "isNewSession":data.isNewSession,
        }),
        ToolResultData::TerminalSessionScreenResultData(data) => {
            let total = clip(&mut data.content, SCREEN_BYTES, true);
            json!({"state":"open", "sessionId":handle(&data.sessionId),
                "commandRunning":data.commandRunning, "content":data.content,
                "returnedBytes":data.content.len(), "totalBytes":total, "truncated":data.content.len() < total})
        }
        ToolResultData::TerminalSessionCloseResultData(data) => {
            if !data.success {
                result.success = false;
                result.error = Some(format!("[close_failed] {}", data.message));
            }
            json!({"sessionId":handle(&data.sessionId), "state":if data.success { "closed" } else { "close_failed" }})
        }
        ToolResultData::TerminalCommandResultData(data) => {
            let total = clip(&mut data.output, OUTPUT_BYTES, false);
            let state = command_state(data.exitCode, data.timedOut, true);
            let mut value = json!({"sessionId":handle(&data.sessionId), "state":state, "timedOut":data.timedOut,
                "exitCode":(!data.timedOut).then_some(data.exitCode), "terminalType":data.terminalType,
                "output":data.output, "returnedBytes":data.output.len(), "totalBytes":total,
                "truncated":data.output.len() < total});
            if one_shot {
                value["sessionState"] = json!(if data.timedOut { "running" } else { "closed" });
            }
            value
        }
        ToolResultData::HiddenTerminalCommandResultData(data) => {
            let total = clip(&mut data.output, OUTPUT_BYTES, false);
            let state = command_state(data.exitCode, data.timedOut, false);
            json!({"state":state, "timedOut":data.timedOut, "terminalType":data.terminalType,
                "exitCode":(!data.timedOut).then_some(data.exitCode), "output":data.output,
                "returnedBytes":data.output.len(), "totalBytes":total, "truncated":data.output.len() < total})
        }
        _ if result.success => json!({"state":"input_sent", "sessionId":session.map(handle)}),
        _ => {
            let code = error_code(result.error.as_deref().unwrap_or_default());
            json!({"state":"failed", "code":code, "sessionId":session.map(handle)})
        }
    };
    match model["state"].as_str() {
        Some("nonzero_exit") => {
            result.success = false;
            result.error = Some(format!("[nonzero_exit] exitCode={}", model["exitCode"]));
        }
        Some("timeout") => {
            result.success = false;
            result.error = Some("[timeout] Hidden command exceeded its execution deadline".into());
        }
        _ => {}
    }
    model["nodeId"] = json!(node);
    result.result = presented(display, model);
}

#[cfg(test)]
#[path = "StandardTerminalTools.routing_tests.rs"]
mod tests;
