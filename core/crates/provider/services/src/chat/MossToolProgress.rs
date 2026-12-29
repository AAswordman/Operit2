//! Bounded, execution-local checks over completed semantic tool batches.
//! Never retain raw commands, user data or model-visible payloads in the guard.
use super::*;
use sha2::{Digest, Sha256};

type Signature = [u8; 32];
const HISTORY_BATCHES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Failure {
    Busy, AlreadyDone, UnconfirmedEnvironment,
    Permission, Invalid, VirtualRoot, Missing, Session, Unavailable, Launch,
    Offline, Timeout, Transient, Command, Unverified, WebAccess, RateLimit, Other,
}

impl Failure {
    fn classify(code: &str, detail: &str) -> Self {
        let lower = format!("{code} {detail}").to_lowercase();
        let has = |terms: &[&str]| terms.iter().any(|needle| lower.contains(*needle));
        if has(&["moss_resource_busy"]) {
            Self::Busy
        } else if has(&["moss_duplicate"]) {
            Self::AlreadyDone
        } else if has(&["moss_probe_unknown", "moss_environment_changed"]) {
            Self::UnconfirmedEnvironment
        } else if has(&["moss_no_environment",
            "unknown moss schedule command", "unknown tool", "tool not found", "not supported", "unsupported"]) {
            Self::Unavailable
        } else if has(&["permission_denied", "permission denied", "access denied", "access is denied", "protected_path",
            "permissions do not allow", "lacks permission", "requires an administrator", "not permitted", "does not have runtime.execute permission",
            "user denied", "not authorized", "not authorised", "does not have permission", "permission required",
            "requires permission", "permission is required", "permission was denied", "权限不足", "没有权限", "未授权", "拒绝授权", "定位权限", "位置权限", "拒绝访问", "os error 5)"]) {
            Self::Permission
        } else if has(&["session_closed", "session_not_registered", "session is not registered", "unknown package execution", "session expired"]) {
            Self::Session
        } else if has(&["vfs root is a virtual directory"]) {
            Self::VirtualRoot
        } else if has(&["invalid tool invocation", "invalid_arguments", "invalid_parameter", "must be an integer",
            "unexpected parameter", "missing required parameter", "参数错误", "参数无效"]) {
            Self::Invalid
        } else if has(&["moss_operation_pending", "device_timeout", "timed out", "timeout", "deadline exceeded", "超时"]) {
            Self::Timeout
        } else if has(&["unreachable", "offline", "device_unavailable", "connection refused", "不可达", "设备离线"]) {
            Self::Offline
        } else if has(&["failed to start", "failed to launch", "startup failed", "failed to initialize", "启动失败", "初始化失败"]) {
            Self::Launch
        } else if has(&["nonzero_exit", "non-zero exit", "nonzero exit", "command failed"]) {
            Self::Command
        } else if has(&["session_busy", "connection reset", "temporarily", "too many requests", "rate limit",
            "network error", "http 429", "http 502", "http 503", "http 504", "网络错误", "暂时不可用"]) {
            Self::Transient
        } else if has(&["profile_unavailable", "unregistered tool", "tool is not registered",
            "unavailable", "location host bridge", "不支持", "工具不可用"]) {
            Self::Unavailable
        } else if has(&["not_found", "not found", "no such file", "does not exist", "不存在"]) {
            Self::Missing
        } else if has(&["invalid", "missing required", "unexpected parameter", "unknown field", "expected type",
            "must be", "required parameter", "unknown argument", "directory_required", "cwd_invalid",
            "unexpected argument", "unrecognized option", "参数错误", "无效参数", "缺少参数", "参数无效"]) {
            Self::Invalid
        } else { Self::Other }
    }

    fn instruction(self) -> &'static str {
        match self {
            Self::Busy => "resource_busy: a related operation is active. Check its existing task receipt. Do not submit a new command or poll in a loop.",
            Self::AlreadyDone => "already_done: this command has a verified receipt. Use the prior result. Verify the goal separately, without replaying the command.",
            Self::UnconfirmedEnvironment => "environment_unverified: command not started. No dependency or authorization failure has been established.",
            Self::Permission => "permission_denied: stop. Do not bypass this decision. Ask for the missing input or permission.",
            Self::Invalid => "invalid_arguments: check the declared schema. Only submit a corrected call.",
            Self::VirtualRoot => "virtual_root: use list_files on / to identify a mount. Pass a concrete directory from that listing to find_files. Do not search / recursively.",
            Self::Missing => "not_found: verify the target and path before another operation.",
            Self::Session => "invalid_handle: do not reuse this session or execution ID.",
            Self::Unavailable => "capability_unavailable: distinguish missing dependencies from an unverified environment. No permission failure was established.",
            Self::Launch => "start_failed: no completed search or operation was observed.",
            Self::Offline => "offline: keep the exact resource and live session owner. Only unstarted, portable work may use an eligible environment. Never replay an uncertain operation.",
            Self::Timeout => "timeout: outcome unknown. Check state before any write. Do not resubmit blindly.",
            Self::Transient => "transient: a bounded read retry may help. Check state before repeating a write.",
            Self::Command => "command_failed: inspect the exit status and actual error before changing the command.",
            Self::Unverified => "unverified: do not claim success or repeat a write. Inspect the exact target.",
            Self::WebAccess => "source_inaccessible: identify the inaccessible source. Do not claim the search returned no matches.",
            Self::RateLimit => "web_rate_limited: stop calling this origin. Use evidence already collected. Report missing evidence and avoid repeated fetches.",
            Self::Other => "failed: state only the observed failure. Do not invent a cause or repeat unchanged.",
        }
    }

    fn reason(self, english: bool) -> &'static str {
        let (zh, en) = match self {
            Self::Busy => ("同一目标有操作正在进行，未重复执行", "Another operation is using the same target"),
            Self::AlreadyDone => ("这条命令已有执行回执，未重复执行", "A receipt already exists for this command"),
            Self::UnconfirmedEnvironment => ("暂时无法核实执行环境，命令未发出", "The environment was not verified. No command was sent"),
            Self::Permission => ("操作未获授权", "Permission was denied"),
            Self::Invalid => ("调用参数未通过校验", "The tool rejected the arguments"),
            Self::VirtualRoot => ("请指定要搜索的目录", "A search directory is required"),
            Self::Missing => ("未找到指定目标", "The requested target was not found"),
            Self::Session => ("会话或执行标识已无效", "The session or execution ID is invalid"),
            Self::Unavailable => ("所需能力当前不可用", "The required capability is unavailable"),
            Self::Launch => ("操作未成功启动", "The operation failed to start"),
            Self::Offline => ("目标不可达", "The target is unreachable"),
            Self::Timeout => ("请求超时，实际执行结果尚未确认", "The request timed out and its outcome is unknown"),
            Self::Transient => ("服务暂时无法完成请求", "The service could not complete the request"),
            Self::Command => ("命令执行失败", "The command failed"),
            Self::Unverified => ("设备设置尚未核实", "The device setting remains unverified"),
            Self::WebAccess => ("未能访问该来源", "The source could not be accessed"),
            Self::RateLimit => ("网页来源限流", "The web source is rate limited"),
            Self::Other => ("工具未能完成操作", "The tool operation failed"),
        };
        if english { en } else { zh }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Outcome {
    Evidence, Pending, Idle, Delay, EmptySearch, Failed(Failure),
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Stop {
    outcome: Outcome,
    ask_city: bool,
    search: bool,
}

impl Stop {
    pub(super) fn summarize_evidence(self) -> bool {
        matches!(self.outcome, Outcome::Evidence | Outcome::Failed(Failure::AlreadyDone))
    }

    pub(super) fn message(self, english: bool) -> String {
        let pair = |zh: &str, en: &str| if english { en.to_owned() } else { zh.to_owned() };
        match self.outcome {
            Outcome::Failed(cause) => {
                let mut text = cause.reason(english).to_owned();
                if self.ask_city {
                    text.push_str(&pair("，无法确认当前位置。你想查询哪个城市的天气？",
                        ". I couldn't determine your location. Which city's weather should I check?"));
                } else if self.search {
                    text.push_str(&pair("，已停止重复查询。当前检索未能核实答案，无法据此判断其他来源是否有相关信息。",
                        ". I stopped retrying. This search could not verify the answer or rule out other sources."));
                } else {
                    text.push_str(&pair("，已停止重复尝试。", ". I stopped retrying."));
                }
                text
            }
            Outcome::Pending => pair("没有收到新的执行结果，已停止等待。原操作可能仍在运行，尚未确认完成。",
                "No new output arrived. I stopped waiting. The original operation may still be running."),
            Outcome::Idle => pair("没有可领取的新结果，已停止轮询。", "There are no new results to collect. I stopped polling."),
            Outcome::Delay => pair("等待没有带来新的进展，已停止重复等待。", "Waiting produced no new evidence. I stopped waiting."),
            Outcome::EmptySearch => pair("本次查询返回空结果，已停止重复搜索。仅凭已查来源无法排除其他来源有相关信息。",
                "The searches returned no matches. I stopped repeating them. Other sources remain unverified."),
            Outcome::Evidence => pair("工具反复返回相同结果，已停止重复调用。没有获得新的信息。",
                "The tool repeatedly returned the same result. I stopped calling it without new evidence."),
        }
    }
}

fn search_tool(name: &str) -> bool {
    name == "visit_web" || name == "search_weather" || name == "web_search"
        || name.split_once(':').is_some_and(|(_, method)| method.contains("search"))
}

fn has_output(value: &Value) -> bool {
    match value.get("output") {
        Some(Value::Array(values)) => !values.is_empty(),
        Some(Value::String(text)) => !text.is_empty(),
        _ => false,
    }
}

/// A successful wait can deliver a failed package execution. Only interpret
/// control envelopes for the tools that own them, never arbitrary file text.
fn outcome(result: &ToolResult, value: &Value) -> Outcome {
    let name = result.toolName.as_str();
    if web_limited(result) { return Outcome::Failed(Failure::RateLimit); }
    if name == "visit_web" && !result.success && result.error.as_deref()
        .is_some_and(|error| error.contains("Web request failed: HTTP 4")) {
        return Outcome::Failed(Failure::WebAccess);
    }
    let package = name == "package_wait" || (name.contains(':') && value["execution_id"].is_string());
    let search = search_tool(name);
    let state = value["state"].as_str();
    let package_failed = package && (value["status"] == "failed"
        || value["results"].as_array().is_some_and(|entries| entries.iter().any(|v| v["success"] == false)));
    if search || (package && value["tool_name"].as_str().is_some_and(search_tool)) {
        let code = if package { value["result"]["statusCode"].as_i64() } else { value["statusCode"].as_i64() };
        match code {
            Some(408 | 504) => return Outcome::Failed(Failure::Timeout),
            Some(429 | 500..=503) => return Outcome::Failed(Failure::Transient),
            Some(400..=599) => return Outcome::Failed(Failure::WebAccess),
            _ => {}
        }
    }
    if result.success && name == MOSS_SCHEDULE_TOOL_NAME && value["kind"] == "node_settings"
        && value["action"] == "set_plugin" && (value["verified"] != true || !value["after"].is_boolean()) {
        return Outcome::Failed(Failure::Unverified);
    }
    if !result.success || package_failed
        || ((name.contains(':') || search || moss_interaction::location_tool(name)) && value["success"] == false)
        || (package && value["result"]["success"] == false)
        || (name.contains("terminal") && matches!(state, Some("failed" | "timeout" | "nonzero_exit"))) {
        let mut details = String::new();
        for detail in [result.error.as_deref(), value["error"].as_str(), value["message"].as_str(),
            value["result"]["error"].as_str(), value["result"]["message"].as_str(), state]
            .into_iter().flatten() {
            details.push(' ');
            details.extend(detail.chars().take(512));
        }
        if let Some(entries) = value["results"].as_array() {
            for error in entries.iter().filter_map(|entry| entry["error"].as_str()).take(3) {
                details.push(' ');
                details.extend(error.chars().take(256));
            }
        }
        return Outcome::Failed(Failure::classify(value["code"].as_str().unwrap_or(""), &details));
    }
    if name == "sleep" { return Outcome::Delay; }
    if name == "package_wait" && value["status"] == "idle" { return Outcome::Idle; }
    if (package && value["status"] == "running") || (name.contains("terminal")
        && (state == Some("running") || value["commandRunning"] == true)) {
        return Outcome::Pending;
    }
    if search && (value.as_array().is_some_and(Vec::is_empty)
        || value["results"].as_array().is_some_and(Vec::is_empty)
        || value["search_result"].as_array().is_some_and(Vec::is_empty)) {
        return Outcome::EmptySearch;
    }
    if package && value["tool_name"].as_str().is_some_and(search_tool)
        && (value["result"].as_array().is_some_and(Vec::is_empty)
            || value["result"]["results"].as_array().is_some_and(Vec::is_empty)) {
        return Outcome::EmptySearch;
    }
    Outcome::Evidence
}

fn canonical_parameters(call: &MessagePart, result: &ToolResult, value: &Value) -> Value {
    let mut args = call.arguments.as_ref().expect("validated call").to_provider();
    let name = call.toolName.as_deref();
    if name == Some("package_wait") && result.success {
        // Time budget and explicit vs implicit selection do not change
        // which execution actually produced this receipt.
        return json!({"execution_id":value["execution_id"]});
    }
    let json_arg = match name {
        Some("package_proxy") => Some("params"),
        Some(MOSS_SCHEDULE_TOOL_NAME | MOSS_MEMORY_TOOL_NAME | MOSS_BROWSER_TOOL_NAME
            | operit_tools::runtime_support::MOSS_CHECKPOINT_TOOL_NAME) => Some("command"),
        _ => None,
    };
    if let Some(field) = json_arg {
        if let Some(decoded) = args[field].as_str().and_then(|text| serde_json::from_str::<Value>(text).ok()) {
            args[field] = decoded;
        }
    }
    args
}

fn signature(call: &MessagePart, result: &ToolResult, mut value: Value, status: Outcome) -> Signature {
    let mut parameters = canonical_parameters(call, result, &value);
    // A private process receives a new transport handle on each launch.
    // Only a confirmed exit makes this ID irrelevant. Keep live handles,
    // owner, exit status, truncation and output in the evidence identity.
    let closed = (result.toolName == "execute_in_terminal_session"
        && (parameters["one_shot"] == true || parameters["one_shot"] == "true")
        && value["sessionState"] == "closed") || result.toolName == "execute_hidden_terminal_command";
    if closed && parameters.get("session_id").is_none() && value["timedOut"] == false
        && value["exitCode"].is_i64() && value["nodeId"].is_string()
        && matches!(value["state"].as_str(), Some("completed" | "nonzero_exit")) {
        if let Some(fields) = value.as_object_mut() { fields.remove("sessionId"); }
        if let Some(fields) = parameters.as_object_mut() {
            fields.remove("timeout_ms");
            // Node aliases and auto-selection are resolved in the receipt.
            fields.remove("node_id");
            fields.remove("required_programs");
            fields.remove("resource_key");
            fields.remove("one_shot");
        }
    }
    if result.toolName == "visit_web" {
        // The VFS path is unique for each fetch, even for identical results.
        if let Some(text) = value.as_str().filter(|s| s.starts_with("GitHub search: ")
            || s.starts_with("GitHub repo: ") || s.starts_with("README excerpts (author claims)\n")) {
            if let Some((content, _)) = text.rsplit_once("\nFull visit (VFS text with page header, use read_file or grep_code): ") {
                value = Value::String(content.to_owned());
            }
        }
        if let Some(fields) = value.as_object_mut() { fields.remove("visitKey"); }
        if let Some(page) = value.as_str().and_then(|text| text.strip_prefix("Visit key: "))
            .and_then(|text| text.split_once("\n\n").map(|(_, page)| page.to_owned())) {
            value = Value::String(page);
        }
    }
    if let Some(fields) = value.as_object_mut() {
        if result.toolName == "get_terminal_session_screen" {
            if let Some(args) = parameters.as_object_mut() { args.remove("wait_ms"); }
        }
        if result.toolName == "package_wait" { fields.remove("current_time"); }
        if result.toolName.contains(':') && status == Outcome::Pending {
            // A fresh execution handle alone cannot justify relaunching the
            // same package with the same business arguments.
            fields.remove("execution_id");
            if let Some(params) = parameters.as_object_mut() { params.remove("timeout_ms"); }
        }
        if matches!(result.toolName.as_str(), "list_core_nodes" | "list_files" | MOSS_SCHEDULE_TOOL_NAME) {
            for field in ["current_time", "currentTime", "nowUnixMs", "elapsedMs", "observedAt", "snapshotAt"] {
                fields.remove(field);
            }
            for key in ["nodes", "schedules"] {
                if let Some(rows) = fields.get_mut(key).and_then(Value::as_array_mut) {
                    for row in rows {
                        if let Some(entry) = row.as_object_mut() {
                            for field in ["lastSeenAt", "elapsedMs", "nowUnixMs", "snapshotAt", "observedAt", "latencyMs", "ageMs"] {
                                entry.remove(field);
                            }
                        }
                    }
                }
            }
        }
    }
    parameters.sort_all_objects();
    value.sort_all_objects();
    let mut digest = Sha256::new();
    digest.update(result.toolName.as_bytes());
    digest.update([0]);
    digest.update(parameters.to_string().as_bytes());
    digest.update([0]);
    digest.update(format!("{status:?}").as_bytes());
    digest.update([0]);
    digest.update(value.to_string().as_bytes());
    digest.finalize().into()
}

/// Attach guidance only to the ephemeral provider view. Display data,
/// signed parts, stored results and the executor's success flag are untouched.
fn annotate(part: &mut MessagePart, cause: Failure) {
    let text = part.attributes.get("model_content").unwrap_or(&part.content);
    let model = match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(mut fields)) => {
            fields.entry("mossDiagnostic").or_insert_with(|| json!(cause.instruction()));
            Value::Object(fields).to_string()
        }
        _ => format!("[Moss: {}]\n{text}", cause.instruction()),
    };
    part.attributes.insert("model_content".into(), model);
}

fn web_limited(result: &ToolResult) -> bool {
    result.toolName == "visit_web" && !result.success && result.error.as_deref()
        .is_some_and(|error| error.contains("WEB_RATE_LIMITED") || error.contains("HTTP 429"))
}

fn origin(tool: &RuntimeAITool) -> Option<Signature> {
    let url = tool.parameters.iter().find(|p| p.name == "url")?;
    let parsed = url::Url::parse(url.value.trim()).ok()?;
    if !matches!(parsed.scheme(), "https" | "http") { return None; }
    Some(Sha256::digest(parsed.origin().ascii_serialization().as_bytes()).into())
}

// Repeated successful web reads and reads of an immutable visit document
// cannot add evidence in the same research attempt. Different pages, line
// ranges, selectors and request settings retain independent identities.
fn research_read_key(tool: &RuntimeAITool) -> Option<Signature> {
    let mut params = operit_tools::ToolExecutionManager::ToolCall::from(tool).parameters;
    match tool.name.as_str() {
        "visit_web" => {
            let url = url::Url::parse(params.get("url")?.as_str()?.trim()).ok()?;
            if !matches!(url.scheme(), "http" | "https")
                || params.contains_key("headers") || params.contains_key("cookies") {
                return None;
            }
            params.insert("url".into(), json!(url.as_str()));
        }
        "read_file" | "read_file_part" | "read_file_full" | "grep_code" => {
            if !params.get("path")?.as_str()?.starts_with("/operitapp/data/temp/visit_web/") {
                return None;
            }
        }
        _ => return None,
    }
    Some(Sha256::digest(json!([tool.name, params]).to_string().as_bytes()).into())
}

#[derive(Clone, Debug, Default)]
pub(super) struct Progress {
    recent: VecDeque<BTreeSet<Signature>>,
    stagnant: u8,
    pub(super) located: bool,
    last_wait: Option<Signature>,
    blocker: Option<Stop>,
    limited: BTreeSet<Signature>,
    recent_terminal: VecDeque<bool>,
    completed_reads: BTreeSet<Signature>,
    pub(super) research: bool,
}

impl Progress {
    /// Background calls execute in order. Check the very next sibling, even
    /// before the rest of its model batch has settled. Never replay a command.
    pub(super) fn skip(&self, tool: &RuntimeAITool) -> Option<&'static str> {
        if self.research && research_read_key(tool).is_some_and(|key| self.completed_reads.contains(&key)) {
            return Some("RESEARCH_READ_ALREADY_COMPLETED: use the existing receipt. When a preview is incomplete, read the saved source with a new explicit line range or use the exact raw source URL.");
        }
        match tool.name.as_str() {
            "visit_web" if origin(tool).is_some_and(|key| self.limited.contains(&key)) =>
                Some("WEB_RATE_LIMITED: skipped, this source already returned a rate limit in this attempt."),
            "execute_in_terminal_session" | "execute_hidden_terminal_command"
                if tool.parameters.iter().any(|p| p.name == "command"
                    && p.value.replace('\\', "/").contains("/operitapp/data/temp/visit_web/")) =>
                Some("VFS_WEB_DOCUMENT: command not started. This virtual path belongs to visit_web. Use its returned fields or inspect the saved text with read_file or grep_code. It includes a header before Content. Do not scan the host disk."),
            "execute_hidden_terminal_command" | "execute_in_terminal_session"
                if self.recent_terminal.iter().filter(|timed_out| **timed_out).count() >= 3 =>
                Some("Repeated terminal timeout: command not started. Summarize existing evidence and the unresolved work."),
            _ => None,
        }
    }

    pub(super) fn record_background(&mut self, tool: &RuntimeAITool, result: &ToolResult) {
        if tool.name != result.toolName { return; }
        if self.research && result.success && self.completed_reads.len() < 128 {
            self.completed_reads.extend(research_read_key(tool));
        }
        if web_limited(result) {
            if let Some(key) = origin(tool) { self.limited.insert(key); }
        }
        if operit_tools::moss_execution::terminal_command(&tool.name) {
            // Count this tool's own receipts. A successful local inspection
            // between deadline failures must not erase the entire history.
            if self.recent_terminal.len() == 6 { self.recent_terminal.pop_front(); }
            let timeout = !result.success && result.error.as_deref().is_some_and(|e|
                !e.starts_with("[moss_operation_pending]") && Failure::classify("", e) == Failure::Timeout);
            self.recent_terminal.push_back(timeout);
        }
    }

    /// An empty or reasoning-only follow-up did not resolve the preceding
    /// failure. Keep its actual cause across the provider's warning round.
    pub(super) fn no_answer(&mut self, scope: MossScope) -> Option<Stop> {
        let cause = self.blocker?;
        self.stagnant = self.stagnant.saturating_add(1);
        let limit = match scope { MossScope::Foreground => 2, MossScope::Background => 3 };
        (self.stagnant >= limit).then_some(cause)
    }

    pub(super) fn observe(
        &mut self, scope: MossScope, intent: moss_interaction::Intent,
        batch: &[MessagePart], results: &[ToolResult], parts: &mut [MessagePart],
    ) -> Option<Stop> {
        let mut current = BTreeSet::new();
        let mut advances = false;
        let mut repeated = false;
        let mut stop = Stop { outcome: Outcome::Evidence, ask_city: false, search: false };
        let calls = batch.iter().filter(|part| part.kind == MessagePartKind::ToolCall);
        for ((call, result), part) in calls.zip(results).zip(parts) {
            let text = part.attributes.get("model_content").unwrap_or(&part.content).trim();
            let body = match result.error.as_deref().and_then(|e| text.strip_prefix(e.trim())) {
                Some(detail) => detail.trim(),
                None => text,
            };
            let value = match serde_json::from_str::<Value>(body) {
                Ok(value) => value,
                Err(_) => Value::String(body.to_owned()),
            };
            let status = outcome(result, &value);
            let target = if result.toolName == "package_wait" {
                value["tool_name"].as_str()
            } else { Some(result.toolName.as_str()) };
            let location = target.is_some_and(moss_interaction::location_tool);
            self.located |= location;
            let search = target.is_some_and(search_tool);
            let output = has_output(&value);
            let wait = result.toolName == "package_wait";
            let more_output = wait && value["has_more_output"] == true && output;
            let key = signature(call, result, value, status);
            let seen = self.recent.iter().any(|round| round.contains(&key));
            current.insert(key);
            repeated |= seen;
            // Count a batch once. Duplicate siblings cannot exhaust a budget
            // and one real new result carries the entire batch forward.
            let evidence = match status {
                Outcome::Failed(cause) => {
                    annotate(part, cause);
                    more_output
                }
                Outcome::Idle | Outcome::Delay => false,
                Outcome::Pending if wait => {
                    let changed = self.last_wait.replace(key).is_some_and(|old| old != key);
                    output || changed
                }
                Outcome::Pending => true,
                Outcome::EmptySearch | Outcome::Evidence => true,
            };
            advances |= evidence && !seen;
            if !stop.ask_city && (matches!(status, Outcome::Failed(_)) || !matches!(stop.outcome, Outcome::Failed(_))) {
                stop.outcome = status;
                stop.search = search;
            }
            if location && intent.local_weather && matches!(status, Outcome::Failed(_)) {
                stop.ask_city = true;
            }
        }
        if current.is_empty() { return None; }
        if self.recent.len() == HISTORY_BATCHES { self.recent.pop_front(); }
        self.recent.push_back(current);
        self.stagnant = if advances { 0 } else { self.stagnant.saturating_add(1) };
        self.blocker = (!advances).then_some(stop);
        // Changed arguments can be legitimate repairs, but a stream of
        // different invalid commands is still not progress. A worker gets
        // one more unproductive batch. Successful pages have no round cap.
        let limit = match (scope, repeated) {
            (MossScope::Foreground, true) => 2,
            (MossScope::Foreground, false) | (MossScope::Background, true) => 3,
            (MossScope::Background, false) => 4,
        };
        let terminal = !advances && (self.stagnant >= limit || stop.ask_city);
        if self.stagnant > 0 || matches!(stop.outcome, Outcome::Failed(_)) {
            AppLogger::i("MossToolProgress", &format!(
                "scope={scope:?} outcome={:?} repeated={repeated} stagnant={} limit={limit} stopped={terminal}",
                stop.outcome, self.stagnant,
            ));
        }
        terminal.then_some(stop)
    }
}

#[cfg(test)]
#[path = "MossToolProgressTests.rs"]
mod tests;
