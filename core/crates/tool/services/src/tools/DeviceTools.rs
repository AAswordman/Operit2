//! Explicit-device tool execution. Routing metadata never becomes a tool parameter.
use crate::tools::AIToolHandler::AIToolHandler;
use crate::tools::ToolResultDataClasses::ToolResultData;
use crate::ConversationMarkupManager::ToolResult;
use crate::ToolExecutionManager::{AITool, ToolCall, ToolExecutionPolicy, ToolParameter, ToolInvocationContext};
use operit_link::{
    toCoreValue, CoreEvent, CoreEventKind, CoreEventStream, CoreLinkError, CoreValue, CoreWatchRequest,
};
use operit_plugin_sdk::javascript::{
    JsExecutionCompletion, JsExecutionHost, JsToolCallRequest, JsToolCallResult,
    JsToolCallResultData,
};

pub const DEVICE_TOOL_TARGET: &str = "core.tools";
pub const MOSS_NODE_SETTINGS_OPERATION: &str = "moss_node_settings";

tokio::task_local! {
    /// Receiving an AI file request changes admission, not the caller's SDK result shape.
    static REMOTE_AI_FILE: ();
}

pub(crate) fn receiving_ai_file() -> bool {
    REMOTE_AI_FILE.try_with(|_| ()).is_ok()
}

pub(crate) fn is_file_mutation(name: &str) -> bool {
    matches!(name, "write_file" | "write_file_binary" | "create_file" | "edit_file" | "apply_file"
        | "delete_file" | "make_directory" | "copy_file" | "move_file" | "zip_files"
        | "unzip_files" | "download_file" | "open_file" | "share_file")
}

fn is_file_operation(name: &str) -> bool {
    use crate::tools::transfer::FileTransferTools::{
        FS_PUSH_FILE_TOOL, FS_READ_CHUNK_TOOL, FS_TRANSFER_BEGIN_TOOL, FS_TRANSFER_CHUNK_TOOL,
        FS_TRANSFER_COMMIT_TOOL,
    };
    is_file_mutation(name) || matches!(name,
        "list_files" | "read_file" | "read_file_full" | "read_file_part" | "read_file_binary"
        | "file_info" | "file_exists" | "find_files" | "grep_code"
        | FS_TRANSFER_BEGIN_TOOL | FS_TRANSFER_CHUNK_TOOL | FS_TRANSFER_COMMIT_TOOL
        | FS_READ_CHUNK_TOOL | FS_PUSH_FILE_TOOL)
}

/// Only the authenticated transport's execute_ai method selects AI policy.
/// A receiver has no foreground approval owner. Apply its existing non-interactive
/// preflight once, including disabled mode, hooks and workspace restrictions.
fn incoming_policy(ai: bool, call: &ToolCall) -> Result<ToolExecutionPolicy, String> {
    if ai && crate::moss_execution::terminal_tool(&call.name)
        && (call.parameters.contains_key("node_id") || call.parameters.get("session_id")
            .and_then(serde_json::Value::as_str).is_some_and(|s| s.starts_with("terminal://"))) {
        return Err("[node_conflict] A terminal operation cannot be forwarded twice.".into());
    }
    let observation = call.name == "get_terminal_session_screen" && call.parameters.contains_key("wait_ms");
    if (call.name == "get_terminal_info" && call.parameters.contains_key("check_programs")) || observation {
        if !ai || call.parameters.contains_key("node_id") {
            return Err("Terminal observations require an authenticated AI request without nested routing.".into());
        }
        if observation && call.parameters.get("session_id").and_then(serde_json::Value::as_str)
            .is_none_or(|id| id.is_empty() || id.starts_with("terminal://")) {
            return Err("A remote observation requires a destination-local handle.".into());
        }
        return Ok(ToolExecutionPolicy::Unattended);
    }
    if ai && matches!(call.name.as_str(), "list_windows" | "focus_window" | "get_page_info"
        | "tap" | "long_press" | "click_element" | "set_input_text" | "press_key" | "swipe") {
        if call.parameters.contains_key("node_id") { return Err("A UI operation cannot be forwarded twice.".into()); }
        return Ok(ToolExecutionPolicy::Unattended);
    }
    if !ai || !is_file_operation(&call.name) { return Ok(ToolExecutionPolicy::Direct); }
    if call.parameters.contains_key("node_id") || call.parameters.contains_key("source_node")
        || ["path", "source", "destination", "source_path", "destination_path"].iter().any(|field| {
            call.parameters.get(*field).and_then(serde_json::Value::as_str)
                .and_then(operit_vfs::VfsPath::splitNodePath).is_some()
        })
    {
        return Err("[node_conflict] An incoming AI file operation must use target-local paths".into());
    }
    Ok(ToolExecutionPolicy::Unattended)
}

#[cfg(test)]
mod file_policy_tests {
    use super::*;

    fn call(name: &str) -> ToolCall {
        ToolCall { name: name.into(), parameters: Default::default() }
    }

    #[test]
    fn ai_file_and_ui_requests_reenter_native_permission_preflight() {
        for name in ["list_windows", "click_element", "read_file", "read_file_full", "read_file_binary", "list_files", "file_info",
            "write_file", "edit_file", "delete_file", "copy_file", "download_file", "share_file",
            "__fs_transfer_begin", "__fs_transfer_chunk", "__fs_transfer_commit", "__fs_read_chunk", "__fs_push_file"] {
            let request = call(name);
            assert_eq!(incoming_policy(true, &request).unwrap(), ToolExecutionPolicy::Unattended);
            assert_eq!(incoming_policy(false, &request).unwrap(), ToolExecutionPolicy::Direct);
        }
        for name in ["plugin:write_file", "get_terminal_info", "custom_read_file"] {
            assert_eq!(incoming_policy(true, &call(name)).unwrap(), ToolExecutionPolicy::Direct);
        }
    }

    #[test]
    fn observations_are_local_to_the_receiver_and_ai_originated() {
        for (name, param, value) in [
            ("get_terminal_info","check_programs","render"),
            ("get_terminal_session_screen","wait_ms","5000"),
        ] {
            let mut request = call(name);
            request.parameters.insert(param.into(), value.into());
            if name == "get_terminal_session_screen" {
                for id in ["","terminal://peer/abc"] {
                    request.parameters.insert("session_id".into(),id.into());
                    assert!(incoming_policy(true,&request).is_err());
                }
                request.parameters.insert("session_id".into(),"abc".into());
            }
            assert!(incoming_policy(false,&request).is_err());
            assert_eq!(incoming_policy(true,&request).unwrap(), ToolExecutionPolicy::Unattended);
            request.parameters.insert("node_id".into(),"peer".into());
            assert!(incoming_policy(true,&request).is_err());
        }
    }

    #[test]
    fn public_parameters_cannot_bypass_preflight_or_select_a_second_file_owner() {
        let mut write = call("write_file");
        write.parameters.insert("path".into(), serde_json::json!("C:/Users/test/a.txt"));
        write.parameters.insert("result_format".into(), serde_json::json!("page"));
        write.parameters.insert("approved".into(), serde_json::json!(true));
        assert_eq!(incoming_policy(true, &write).unwrap(), ToolExecutionPolicy::Unattended);
        for (field, value) in [("path", "desk:/tmp/a"), ("node_id", "other"), ("source_node", "other"),
            ("destination", "phone://virtual/data"), ("destination_path", "peer:/tmp/b")] {
            let mut nested = write.clone();
            nested.parameters.insert(field.into(), serde_json::json!(value));
            assert!(incoming_policy(true, &nested).is_err());
            assert_eq!(incoming_policy(false, &nested).unwrap(), ToolExecutionPolicy::Direct);
        }
    }

    #[tokio::test]
    async fn receiver_scope_preserves_unpaged_sdk_calls_and_does_not_leak() {
        assert!(!receiving_ai_file());
        REMOTE_AI_FILE.scope((), async { assert!(receiving_ai_file()); }).await;
        assert!(!receiving_ai_file());
    }
}

// The original device call accepts JPEG bytes. A caller that understands
// browser cards explicitly requests a frame with the originating tab metadata.
// Keep the flag outside tool parameters so older owners can decode the command.
const BROWSER_FRAME: &str = "acceptBrowserFrame";
const FILE_RECEIPT: &str = "acceptMossOutput";

pub fn device_tool_args(request: JsToolCallRequest) -> Result<CoreValue, String> {
    device_tool_args_for(request, false)
}

pub fn device_tool_args_for(request: JsToolCallRequest, accepts_output: bool) -> Result<CoreValue, String> {
    let browser = request.qualified_tool_name() == super::MossBrowserTool::MOSS_BROWSER_DEVICE_OPERATION;
    let file = accepts_output && crate::ToolExecutionManager::output_field(&request.qualified_tool_name()).is_some();
    let mut args = toCoreValue(request).map_err(|error| error.to_string())?;
    if browser || file {
        let CoreValue::Map(fields) = &mut args else {
            return Err("Expected named device tool arguments".into());
        };
        let field = if browser { BROWSER_FRAME } else { FILE_RECEIPT };
        fields.insert(field.into(), CoreValue::Bool(true));
    }
    Ok(args)
}

fn device_tool_request(args: CoreValue) -> Result<(JsToolCallRequest, bool, bool), CoreLinkError> {
    let mut args = args.materialize().map_err(|error|
        CoreLinkError::new("DEVICE_TOOL_REQUEST_INVALID", error.to_string()))?;
    let (accepts_frame, accepts_output) = match &mut args {
        CoreValue::Map(fields) => (
            fields.remove(BROWSER_FRAME) == Some(CoreValue::Bool(true)),
            fields.remove(FILE_RECEIPT) == Some(CoreValue::Bool(true)),
        ),
        _ => (false, false),
    };
    let request = operit_link::fromCoreValue(args)
        .map_err(|error| CoreLinkError::new("DEVICE_TOOL_REQUEST_INVALID", error.to_string()))?;
    Ok((request, accepts_frame, accepts_output))
}

/// Peer requests have no local confirmation for using this node's A2A credentials.
/// Use the executor's own proxy decoder for both legacy and structured parameters.
pub fn require_peer_tool(call: &ToolCall) -> Result<(), CoreLinkError> {
    let resolved;
    let name = if call.name == "package_proxy" {
        resolved = call.resolveTarget().map_err(|_| {
            CoreLinkError::new("INVALID_ARGS", "Invalid peer package tool invocation")
        })?;
        resolved.name.as_str()
    } else {
        call.name.as_str()
    };
    if let Some((package, "send_message" | "get_task" | "cancel_task")) = name.split_once(':') {
        if package.starts_with(super::a2a::A2ARepository::PACKAGE_PREFIX) {
            return Err(CoreLinkError::new(
                "ROUTE_PERMISSION_DENIED",
                "A2A tools require approval on the executing device",
            ));
        }
    }
    Ok(())
}

/// Called only at authenticated peer ingress. Local device watches share the
/// execution service and must retain the local user's existing permissions.
pub fn require_peer_device_tool(request: &CoreWatchRequest) -> Result<(), CoreLinkError> {
    if request.target != DEVICE_TOOL_TARGET
        || !matches!(request.propertyName.as_str(), "execute" | "execute_ai")
    {
        return Ok(());
    }
    // Avoid copying file bytes or other large parameters when the qualified
    // name alone identifies an unrelated call.
    if let CoreValue::Map(fields) = &request.args {
        if let (Some(CoreValue::String(kind)), Some(CoreValue::String(name))) =
            (fields.get("tool_type"), fields.get("tool_name"))
        {
            let prefix = super::a2a::A2ARepository::PACKAGE_PREFIX;
            if !kind.trim().starts_with(prefix) && !name.trim().starts_with(prefix)
                && name.trim() != "package_proxy"
            {
                return Ok(());
            }
        }
    }
    let (tool, ..) = device_tool_request(request.args.clone())?;
    require_peer_tool(&ToolCall { name: tool.qualified_tool_name(), parameters: tool.parameters })
}

#[cfg(test)]
#[test]
fn peer_device_checks_the_qualified_and_proxied_tool_before_dispatch() {
    for method in ["execute", "execute_ai"] {
        for (kind, name, parameters, blocked) in [
            ("default", "a2a.notes:send_message", serde_json::json!({}), true),
            (" a2a.notes ", " get_task ", serde_json::json!({}), true),
            ("", "package_proxy", serde_json::json!({
                "tool_name":"a2a.notes:cancel_task","params":{"task_id":"task"}
            }), true),
            ("", "package_proxy", serde_json::json!({
                "tool_name":"notes:send_message","params":"{}"
            }), false),
            ("notes", "send_message", serde_json::json!({"message":"a2a.notes:send_message"}), false),
        ] {
            let args = toCoreValue(serde_json::json!({
                "tool_type":kind, "tool_name":name, "parameters":parameters
            })).unwrap();
            for value in [args.clone(), args.freeze().unwrap()] {
                let request = CoreWatchRequest::new("peer", DEVICE_TOOL_TARGET, method, value);
                let result = require_peer_device_tool(&request);
                if blocked {
                    assert_eq!(result.unwrap_err().code, "ROUTE_PERMISSION_DENIED");
                } else {
                    result.unwrap();
                }
            }
        }
    }
}

/// Only a directly authenticated caller may operate node settings. Resolve
/// the same qualified tool name as execution, including encoded Link values.
pub fn require_settings_peer(
    request: &CoreWatchRequest, previous: &str, origin: &str,
) -> Result<(), CoreLinkError> {
    if previous == origin || request.target != DEVICE_TOOL_TARGET
        || !matches!(request.propertyName.as_str(), "execute" | "execute_ai")
    {
        return Ok(());
    }
    // Avoid cloning large file payloads for unrelated forwarded tools.
    if let CoreValue::Map(fields) = &request.args {
        if matches!(fields.get("tool_name"), Some(CoreValue::String(name)) if name.trim() != MOSS_NODE_SETTINGS_OPERATION) {
            return Ok(());
        }
    }
    // The device service owns validation of other operations. Use its exact
    // decoder here so a different encoding cannot change the selected tool.
    if matches!(device_tool_request(request.args.clone()), Ok((invocation, ..))
        if invocation.qualified_tool_name() == MOSS_NODE_SETTINGS_OPERATION)
    {
        return Err(CoreLinkError::new("ROUTE_PERMISSION_DENIED",
            "Node settings require the directly authenticated peer"));
    }
    Ok(())
}

#[cfg(test)]
#[test]
fn output_receipts_are_opt_in_transport_metadata_only_for_writes() {
    for (name, opt_in, expected) in [
        ("read_file", true, false), ("copy_file", false, false), ("copy_file", true, true),
    ] {
        let request = JsToolCallRequest { tool_type:"default".into(), tool_name:name.into(), ..Default::default() };
        let args = device_tool_args_for(request.clone(), opt_in).unwrap().freeze().unwrap();
        let (decoded, frame, file) = device_tool_request(args).unwrap();
        assert!(!frame);
        assert_eq!(file, expected);
        assert_eq!(decoded.parameters, request.parameters);
    }
}

#[cfg(test)]
#[test]
fn browser_frame_negotiation_preserves_original_device_parameters() {
    let request = JsToolCallRequest {
        tool_name: super::MossBrowserTool::MOSS_BROWSER_DEVICE_OPERATION.into(),
        parameters: std::collections::BTreeMap::from([(
            "command".into(),
            serde_json::json!({"kind":"run","steps":[],"capture":"deliver"}),
        )]),
        ..Default::default()
    };
    let legacy = toCoreValue(&request).unwrap();
    let (original, accepts_frame, _) = device_tool_request(legacy).unwrap();
    assert!(!accepts_frame);
    let current = device_tool_args(request.clone()).unwrap().freeze().unwrap();
    let old_owner: JsToolCallRequest = operit_link::fromCoreValue(current.clone()).unwrap();
    let (decoded, accepts_frame, _) = device_tool_request(current).unwrap();
    assert!(accepts_frame);
    for invocation in [original, old_owner, decoded] {
        assert_eq!(invocation.parameters, request.parameters);
    }
    let ordinary = JsToolCallRequest { tool_name: "read_file".into(), ..Default::default() };
    assert_eq!(device_tool_args(ordinary.clone()).unwrap(), toCoreValue(ordinary).unwrap());
}

/// Outbound direct SDK transport installed by the owning Core assembly.
pub trait DeviceToolRuntime: Send + Sync {
    fn close_transports(&self, _owner: &str) {}
    fn paired_device_session(&self, _node: &str) -> Result<String, String> {
        Err("A current Operit device pairing is required.".into())
    }
    fn dispatch(&self, request: JsToolCallRequest) -> JsExecutionCompletion<JsToolCallResult>;
}

/// Incoming capability owned by one device's existing tool registry.
pub trait DeviceToolService: Send + Sync {
    fn open(
        &self,
        request: CoreWatchRequest,
        origin_node_id: String,
    ) -> Result<CoreEventStream, CoreLinkError>;
}

pub fn failure(message: impl Into<String>) -> JsToolCallResult {
    JsToolCallResult {
        success: false,
        error: Some(message.into()),
        ..Default::default()
    }
}

pub fn tool_from_request(request: &JsToolCallRequest) -> AITool {
    AITool {
        name: request.qualified_tool_name(),
        parameters: request
            .parameters
            .iter()
            .map(|(name, value)| ToolParameter {
                name: name.clone(),
                value: match value {
                    serde_json::Value::Null => String::new(),
                    serde_json::Value::String(value) => value.clone(),
                    value => value.to_string(),
                },
            })
            .collect(),
    }
}

pub fn result_to_js(result: ToolResult) -> JsToolCallResult {
    let data = match result.result {
        ToolResultData::JsonResultData(data) => JsToolCallResultData::Value(data.value),
        ToolResultData::BinaryResultData(data) => JsToolCallResultData::Binary(data.value),
        ToolResultData::StringResultData(data) => JsToolCallResultData::Value(data.value.into()),
        ToolResultData::BooleanResultData(data) => JsToolCallResultData::Value(data.value.into()),
        ToolResultData::IntResultData(data) => JsToolCallResultData::Value(data.value.into()),
        data => match serde_json::from_str(&data.toJson()) {
            Ok(value) => JsToolCallResultData::Value(value),
            Err(error) => return failure(format!("Invalid tool result: {error}")),
        },
    };
    JsToolCallResult {
        success: result.success,
        data,
        error: result.error,
    }
}

impl AIToolHandler {
    /// Admission depends on the authenticated method and the resolved built-in operation.
    async fn execute_device_tool(
        &mut self,
        mut request: JsToolCallRequest,
        origin: &str,
        accepts_browser_frame: bool,
        accepts_output: bool,
        ai: bool,
    ) -> JsToolCallResult {
        if request.qualified_tool_name() == MOSS_NODE_SETTINGS_OPERATION {
            if request.parameters.len() != 1 || origin.trim().is_empty() {
                return failure("Invalid authenticated device settings request");
            }
            let Some(command) = request.parameters.remove("command") else {
                return failure("Missing device settings command");
            };
            if ai && command["kind"] == "codex_history" {
                return failure("Codex history is only available to the user panel");
            }
            // Both execute and execute_ai require the same destination policy.
            // The caller identity comes solely from the authenticated watch.
            return match self.runtimeSupport().executeMossNodeSettings(origin, command).await {
                Ok(value) => JsToolCallResult {
                    success: true, data: JsToolCallResultData::Value(value), error: None,
                },
                Err(error) => failure(error),
            };
        }
        if request.qualified_tool_name() == super::MossBrowserTool::MOSS_BROWSER_DEVICE_OPERATION {
            if request.parameters.len() != 1 {
                return failure("Invalid browser window request");
            }
            let Some(command) = request.parameters.remove("command") else {
                return failure("Missing browser window command");
            };
            let command: super::MossBrowserTool::MossBrowserCommand = match serde_json::from_value(command) {
                Ok(command) => command,
                Err(error) => return failure(format!("Invalid browser window command: {error}")),
            };
            let capture = command.capture();
            let result = self.runtimeSupport().executeMossBrowserWindow(command).await
                .and_then(|data| super::MossBrowserTool::device_reply(data, capture, accepts_browser_frame));
            return match result {
                Ok(data) => JsToolCallResult { success: true, data, error: None },
                Err(error) => failure(error),
            };
        }
        let call = ToolCall { name: request.qualified_tool_name(), parameters: request.parameters };
        if ai && crate::moss_execution::terminal_tool(&call.name) {
            let effect = if matches!(call.name.as_str(),"get_terminal_info" | "get_terminal_session_screen") {
                crate::ToolExecutionManager::ToolEffect::READ
            } else { crate::ToolExecutionManager::ToolEffect::WRITE };
            match self.getToolPermissionSystem().getAiPermissionMode() {
                Ok(mode) if mode.allowsEffect(effect) => {}
                Ok(_) => return failure("[permission_denied] 目标设备的 AI 策略禁止本次终端操作。"),
                Err(_) => return failure("[permission_denied] 无法读取目标设备的 AI 执行策略。"),
            }
        }
        let policy = match incoming_policy(ai, &call) {
            Ok(policy) => policy,
            Err(error) => return failure(error),
        };
        operit_util::AppLogger::AppLogger::v_with_level(
            "DeviceTools",
            &format!("{policy:?} execution {} from authenticated node {origin}", call.name),
            operit_util::AppLogger::VERBOSE_LEVEL_3,
        );
        let remote_file = matches!(policy, ToolExecutionPolicy::Unattended) && is_file_operation(&call.name);
        let output = (accepts_output && remote_file && crate::ToolExecutionManager::output_field(&call.name).is_some())
            .then(|| std::sync::Arc::new(crate::ToolExecutionManager::OutputSlot::default()));
        let execution = self.executeToolInvocation(&call, policy);
        let outcome = if let Some(slot) = &output {
            let context = ToolInvocationContext::capture(self.clone()).with_output(slot.clone());
            REMOTE_AI_FILE.scope((), context.scope(execution)).await
        } else if remote_file { REMOTE_AI_FILE.scope((), execution).await } else { execution.await };
        match outcome {
            Ok(results) => {
                let mut result = results.into_iter().last().expect("The invocation pipeline rejects empty results");
                if remote_file && !result.success && result.error.as_deref().is_some_and(|error|
                    error == "This tool requires interactive approval and was skipped by the scheduled task.")
                {
                    result.error = Some("[remote_approval_required] The destination policy requires approval. Run this operation in an authorized workspace on that node.".into());
                }
                // The receiving node owns the only authoritative copy. Send a compact
                // receipt alongside the typed native reply, never inside its model data.
                let output = output.as_ref().filter(|_| result.success && result.error.is_none())
                    .and_then(|slot| slot.receipt.get());
                let mut reply = result_to_js(result);
                if let (Some(receipt), JsToolCallResultData::Value(serde_json::Value::Object(map))) =
                    (output, &mut reply.data)
                {
                    map.insert(crate::ToolExecutionManager::MOSS_OUTPUT_RECEIPT.into(), serde_json::json!(receipt));
                }
                reply
            }
            Err(error) => failure(error),
        }
    }

    /// Returns the same SDK catalog on local and explicitly selected devices.
    fn device_tool_catalog(&self) -> JsToolCallResult {
        match JsExecutionHost::get_tool_catalog(self) {
            Ok(catalog) => JsToolCallResult {
                success: true,
                data: JsToolCallResultData::Value(catalog),
                error: None,
            },
            Err(error) => failure(error),
        }
    }
}

impl DeviceToolService for AIToolHandler {
    fn open(
        &self,
        request: CoreWatchRequest,
        origin_node_id: String,
    ) -> Result<CoreEventStream, CoreLinkError> {
        if request.target != DEVICE_TOOL_TARGET
            || !matches!(request.propertyName.as_str(), "execute" | "execute_ai" | "catalog")
        {
            return Err(CoreLinkError::new(
                "DEVICE_TOOL_METHOD_INVALID",
                "Unknown device tool operation",
            ));
        }
        let invocation = if request.propertyName != "catalog" {
            let (invocation, accepts_frame, accepts_output) = device_tool_request(request.args)?;
            if invocation.device.is_some() || invocation.qualified_tool_name().trim().is_empty() {
                return Err(CoreLinkError::new(
                    "DEVICE_TOOL_REQUEST_INVALID",
                    "Invalid incoming tool identity or nested device selection",
                ));
            }
            Some((invocation, accepts_frame, accepts_output))
        } else {
            None
        };
        let scheduler = self
            .getContext()
            .hostRuntimeTaskSchedulerHost
            .clone()
            .ok_or_else(|| {
                CoreLinkError::new(
                    "DEVICE_TOOL_SCHEDULER_UNAVAILABLE",
                    "Device tool execution requires a host scheduler",
                )
            })?;
        let mut handler = self.clone();
        let ai = request.propertyName == "execute_ai";
        let policy = if ai { ToolExecutionPolicy::Ai } else { ToolExecutionPolicy::Direct };
        let context = ToolInvocationContext::capture(handler.clone()).withPolicy(&policy)
            .with_terminal_origin(&origin_node_id);
        let (sender, stream) = CoreEventStream::channel();
        let timer = scheduler.clone();
        let accepted = timer.monotonicTimeMillis().ok();
        scheduler
            .scheduleHostRuntimeAsyncTask(
                "device-tool-receiver",
                Box::new(move || {
                    Box::pin(async move {
                        let execution = async {
                            match invocation {
                                Some((invocation, accepts_frame, accepts_output)) => {
                                    let start = timer.monotonicTimeMillis().ok();
                                    let inspection = invocation.parameters.contains_key("check_programs");
                                    let result = handler
                                        .execute_device_tool(invocation, &origin_node_id, accepts_frame, accepts_output, ai)
                                        .await;
                                    if ai {
                                        let now = timer.monotonicTimeMillis().ok();
                                        let delta = |a: Option<u64>, b: Option<u64>| {
                                            a.zip(b).and_then(|(a,b)| b.checked_sub(a))
                                                .map(|ms| ms.to_string()).unwrap_or_else(|| "unknown".into())
                                        };
                                        operit_util::AppLogger::AppLogger::i("DeviceToolTiming", &format!(
                                            "request={} origin={} probe={inspection} success={} queueMs={} executeMs={}",
                                            crate::moss_execution::trace_key(&request.requestId.0),
                                            crate::moss_execution::trace_key(&origin_node_id), result.success,
                                            delta(accepted, start), delta(start, now),
                                        ));
                                    }
                                    result
                                }
                                None => handler.device_tool_catalog(),
                            }
                        };
                        tokio::select! {
                            biased;
                            _ = sender.closed() => {},
                            result = context.scope(execution) => {
                                if let Ok(value) = toCoreValue(result) {
                                    let _ = sender.send(CoreEvent {
                                        requestId: Some(request.requestId),
                                        target: DEVICE_TOOL_TARGET.into(),
                                        propertyName: request.propertyName,
                                        kind: CoreEventKind::Completed,
                                        value,
                                    });
                                }
                            }
                        }
                    })
                }),
            )
            .map_err(|error| CoreLinkError::internal(error.to_string()))?;
        Ok(stream)
    }
}

/// Owns the channels of one JS engine, including its cloned invocation hosts.
pub(crate) struct DeviceTransportScope {
    pub id: String,
    support: arc_swap::ArcSwapOption<std::sync::Weak<dyn crate::runtime_support::ToolRuntimeSupport>>,
}
impl Default for DeviceTransportScope {
    fn default() -> Self { Self {id: uuid::Uuid::new_v4().to_string(), support:Default::default()} }
}
impl DeviceTransportScope {
    pub fn bind(&self, support: &std::sync::Arc<dyn crate::runtime_support::ToolRuntimeSupport>) {
        self.support.store(Some(std::sync::Arc::new(std::sync::Arc::downgrade(support))));
    }
}
impl Drop for DeviceTransportScope {
    fn drop(&mut self) {
        if let Some(support)=self.support.load().as_deref().and_then(std::sync::Weak::upgrade) {
            support.closeDeviceTransports(&self.id);
        }
    }
}
