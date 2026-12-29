//! Durable state of one Moss occurrence. Only the executor mutates this record.
use super::*;
use operit_providers::chat::EnhancedAIService::SendMessageCallbacks;
use operit_tools::runtime_support::{
    CoreNodeReferenceMatch, RuntimeCoreNodeRouteState, ToolRuntimeSupport, MOSS_CHECKPOINT_TOOL_NAME,
};
use operit_tools::ToolExecutionManager::{AITool, BackgroundRun, ToolAccessSpec, ToolCall};
use operit_tools::tools::MossBrowserTool::MOSS_BROWSER_TOOL_NAME;
use sha2::{Digest, Sha256};

fn operation_id(request: &ToolCall) -> Result<String, String> {
    let encoded = serde_json::to_vec(request).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", Sha256::digest(encoded)))
}

fn nonce() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// The visitor renders link indexes before the document. Those indexes can
/// fill the whole checkpoint and the visit key expires across restarts.
fn task_evidence(part: &MessagePart) -> &str {
    let text = part.attributes.get("model_content").unwrap_or(&part.content);
    if part.toolName.as_deref() != Some("visit_web") || !text.starts_with("Visit key: ") {
        return text;
    }
    let Some((_, page)) = text.split_once("\n\n") else { return text; };
    let mut offset = 0;
    for line in page.split_inclusive('\n') {
        offset += line.len();
        if matches!(line.trim_end(), "Content Preview:" | "Content:") {
            let content = &page[offset..];
            if !content.trim().is_empty() { return content; }
            break;
        }
    }
    page
}

// The private trace remains the source of truth. Resumed model requests need
// a bounded outcome and owner, never an executable command or keystrokes.
fn evidence_line(part: &MessagePart, call: Option<&ToolCall>, arg_limit: usize, result_limit: usize) -> String {
    use crate::core::chat::MossContext::excerpt;
    let mut entry = json!({
        "tool":part.toolName, "status":part.attributes.get("status"),
        "elapsedMs":part.attributes.get(operit_tools::ToolExecutionManager::MOSS_TOOL_ELAPSED_MS)
            .and_then(|v| v.parse::<u64>().ok()),
    });
    if part.toolName.as_deref().is_some_and(operit_tools::moss_execution::terminal_tool) {
        let mut outcome = operit_tools::moss_execution::terminal_facts(part);
        let text = task_evidence(part);
        if !crate::services::MossMemoryService::sensitive(text)
            && part.attributes.get("status").is_some_and(|s| s == "success") {
            if let Ok(value) = serde_json::from_str::<Value>(text) {
                if let Some(output) = value["output"].as_str().or_else(|| value["content"].as_str())
                    .filter(|s| !s.trim().is_empty()) {
                    outcome["excerpt"] = json!(excerpt(output, 160));
                }
            }
        }
        entry["terminal"] = outcome;
    } else {
        if let Some(call) = call {
            entry["arguments"] = json!(excerpt(&json!(call.parameters).to_string(), arg_limit));
        }
        entry["outcome"] = json!(excerpt(task_evidence(part), result_limit));
    }
    entry.to_string()
}

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum WaitKind {
    Input,
    Login,
    Device,
    Event,
    External,
    Approval,
    Interrupted,
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct AskField {
    label: String,
    #[serde(default)]
    options: Vec<String>,
}

fn validate_fields(fields: &[AskField]) -> Result<(), String> {
    let valid = |s: &str| !s.is_empty() && s.trim() == s && s.chars().count() <= 96
        && !s.chars().any(char::is_control);
    if fields.len() > 6 || fields.iter().enumerate().any(|(i, field)| {
        !valid(&field.label) || fields[..i].iter().any(|f| f.label == field.label)
            || field.options.len() > 8 || field.options.iter().enumerate()
                .any(|(j, choice)| !valid(choice) || field.options[..j].contains(choice))
    }) {
        return Err("ASK 需提供至多 6 个不同的问题，每题至多 8 个不同选项，标签及选项限 1–96 字。".into());
    }
    if fields.iter().any(|field| {
        let label = field.label.to_lowercase();
        ["密码", "验证码", "私钥", "助记词", "登录令牌", "password", "passcode", "one-time code",
            "private key", "api key", "api_key", "access token", "otp", "mot de passe"]
            .iter().any(|term| label.contains(term))
    }) {
        return Err("请在浏览器完成身份验证，不要使用 ASK 收集密码、验证码或密钥。".into());
    }
    Ok(())
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Wait {
    kind: WaitKind,
    request_id: String,
    question: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fields: Vec<AskField>,
    node_id: Option<String>,
    wake_at: Option<i64>,
    #[serde(default)]
    has_result: bool,
}

impl Wait {
    fn ready(&self, routes: Option<&operit_tools::runtime_support::RuntimeCoreNodeRouteState>, now: i64) -> bool {
        match self.kind {
            WaitKind::Device => routes.is_some_and(|state| state.nodes.iter().any(|node|
                Some(&node.nodeId) == self.node_id.as_ref() && node.reachable && node.canExecute)),
            WaitKind::Event | WaitKind::External => self.wake_at.is_some_and(|time| time <= now),
            _ => false,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Approval {
    original: AITool,
    resolved: ToolCall,
    access: ToolAccessSpec,
    scope: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(super) struct Progress {
    revision: String,
    updated: i64,
    stage: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    automatic_stage: Option<String>,
    result: String,
    milestones: Vec<String>,
    instructions: Vec<String>,
    // Recent bounded evidence for the next model request. Never shared via Space.
    evidence: Vec<String>,
    #[serde(skip_serializing_if = "operit_tools::moss_execution::State::empty")]
    pub(super) placement: operit_tools::moss_execution::State,
    // Native observation never starts another command or renews the
    // allowance of the attempt that issued it.
    terminal_steps: usize,
    terminal_waits: usize,
    // Only verified exits, indexed by an opaque handle digest until the next
    // private trace commit. Never persist another copy of the command/output.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub(super) terminal_exits: std::collections::BTreeMap<String, i64>,
    completed_operations: Vec<String>,
    pub(super) artifacts: Vec<Value>,
    pub(super) usage: Option<Value>,
    // Per occurrence, separate from both provider receipts and foreground counters.
    background_totals: BackgroundTotals,
    pub(super) step_id: Option<String>,
    pub(super) parent: Option<String>,
    pub(super) source_message: Option<(i64, String)>,
    #[serde(skip_serializing_if = "external::State::empty")]
    pub(super) external: external::State,
    pub(super) failure: Option<Value>,
    screenshots: Vec<String>,
    pub(super) browser: Option<Value>,
    wait: Option<Wait>,
    approval: Option<Approval>,
    approved: bool,
    denied: Vec<String>,
    in_flight: Option<String>,
    pub(super) notice: Option<ChatMessage>,
    pub(super) summary: Option<String>,
    // The task catalog is read on every status tick. Keep full replies in
    // the private run directory, together with the invocation trace.
    pub(super) answer_digest: Option<String>,
    pub(super) retry_message_at: Option<i64>,
    previous_summary: Option<String>,
    // A failed attempt may still have an explicit, user-facing partial answer.
    // It is not a verified output and must never authorize a revision or write.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) partial_answer: Option<String>,
    pub(super) attempt: u32,
    pub(super) pending_input: bool,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            revision: nonce(), updated: currentTimeMillis(), stage: String::new(), automatic_stage: None,
            result: String::new(), milestones: Vec::new(), instructions: Vec::new(),
            evidence: Vec::new(), screenshots: Vec::new(), browser: None, wait: None, approval: None, approved: false,
            placement: Default::default(),
            terminal_steps: 0, terminal_waits: 0, terminal_exits: Default::default(),
            completed_operations: Vec::new(), artifacts: Vec::new(), usage: None, step_id: None, parent: None, failure: None,
            source_message: None, background_totals: BackgroundTotals::default(),
            external: Default::default(),
            denied: Vec::new(),
            in_flight: None, notice: None, summary: None, answer_digest: None, retry_message_at: None, previous_summary: None,
            partial_answer: None, attempt: 0, pending_input: false,
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct BackgroundTotals {
    last: u32,
    requests: u64,
    tokens: operit_providers::chat::EnhancedAIService::MossTokenCounts,
}

impl BackgroundTotals {
    fn include(&mut self, attempt: u32, usage: &mut Value) {
        // A duplicate callback, a legacy gap or an interrupted attempt with
        // no diagnostics cannot be reconstructed as a complete occurrence.
        if self.last.checked_add(1) != Some(attempt) || usage["unattended"] != true { return; }
        let Some(count) = usage["requestIndex"].as_u64().filter(|n| *n > 0) else { return };
        let Ok(turn) = serde_json::from_value::<operit_providers::chat::EnhancedAIService::MossTokenCounts>(
            usage["turn"].clone(),
        ) else { return };
        if turn.input < 0 || turn.output < 0 || turn.cached_input < 0 || turn.uncached_input < 0
            || turn.cached_input.checked_add(turn.uncached_input) != Some(turn.input)
        { return; }
        self.last = attempt;
        self.requests = self.requests.saturating_add(count);
        self.tokens.input = self.tokens.input.saturating_add(turn.input);
        self.tokens.output = self.tokens.output.saturating_add(turn.output);
        self.tokens.cached_input = self.tokens.cached_input.saturating_add(turn.cached_input);
        self.tokens.uncached_input = self.tokens.uncached_input.saturating_add(turn.uncached_input);
        usage["backgroundTotals"] = json!(self);
    }
}

impl Progress {
    pub(super) fn waiting(&self) -> bool { self.wait.is_some() }

    pub(super) fn updated_at(&self) -> i64 { self.updated }

    pub(super) fn awaiting_terminal(&self) -> bool {
        !self.waiting() && !self.approved && !self.placement.needs_review()
            && self.placement.pending_handle().is_some()
    }

    pub(super) fn resume_budget(&mut self) -> usize {
        std::mem::take(&mut self.terminal_steps)
    }

    pub(super) fn observe_terminal(&mut self, result: Option<&MessagePart>) {
        let Some(call) = self.placement.observation() else { return };
        let Some(id) = call.parameters["session_id"].as_str() else { return };
        let result = result.filter(|part| !part.incomplete && part.kind == MessagePartKind::ToolResult
            && part.toolName.as_deref() == Some(call.name.as_str()));
        if let Some(part) = result {
            self.placement.record(&call, part);
            if self.placement.pending_handle() != Some(id)
                && !self.placement.needs_review() {
                self.terminal_waits = 0;
                self.record(evidence_line(part, None, 0, 750));
                let facts = operit_tools::moss_execution::terminal_facts(part);
                if let Some(code) = facts["exitCode"].as_i64() {
                    self.terminal_exits.insert(operit_tools::moss_execution::observation_key(id), code);
                }
                self.automatic_stage = Some(if facts["exitCode"] == 0 {
                    "原命令已退出，正在核对结果"
                } else { "原命令退出异常，正在核对结果" }.into());
                self.touch();
                return;
            }
            if self.placement.matches_running(&call,part)
                && part.attributes.get("status").is_some_and(|status| status == "success")
                && self.terminal_waits < 59 {
                self.terminal_waits += 1;
                self.updated = currentTimeMillis();
                self.automatic_stage = Some("命令仍在运行".into());
                return;
            }
        }
        self.terminal_waits = 0;
        // A failed read cannot tell us whether the original operation ran.
        // Never turn it into an automatic launch, even after a restart.
        if !self.placement.needs_review() { self.placement.release_for_review(); }
        self.ask(WaitKind::Interrupted,
            "原命令尚未取得最终回执，已停止自动等待。请先核实目标状态，再补充后续要求。".into(),
            None, None);
    }

    pub(super) fn dispatched(&self) -> bool { self.in_flight.is_some() }

    pub(super) fn clear_external_call(&mut self) {
        self.in_flight = None;
        self.external.follow_up = None;
        self.touch();
    }

    pub(super) fn legacy() -> Self {
        Self { revision: "legacy".into(), updated: 0, ..Self::default() }
    }

    pub(super) fn touch(&mut self) {
        self.revision = nonce();
        self.updated = currentTimeMillis();
    }

    pub(super) fn start(&mut self) {
        self.pending_input = false;
        self.automatic_stage = None;
        if self.source_message.is_some() && matches!(self.stage.as_str(), "已保存上轮工具结果" | "已接收上轮请求") {
            self.stage.clear();
        }
        self.attempt += 1;
        self.failure = None;
        self.answer_digest = None;
        self.summary = None;
        self.touch();
    }

    pub(super) fn clear_wait(&mut self) {
        // Checkpoint descriptions belong to the wait that requested them.
        // Keep prior facts in the private history, not as current instructions.
        if let Some(wait) = &self.wait {
            if matches!(wait.kind, WaitKind::Input | WaitKind::Login | WaitKind::Device
                | WaitKind::Event | WaitKind::External | WaitKind::Interrupted) {
                self.stage.clear();
                if wait.has_result {
                    self.record(format!("Previous checkpoint: {}", self.result));
                    self.result.clear();
                }
            }
        }
        self.wait = None;
        self.notice = None;
        self.approval = None;
        self.approved = false;
        self.touch();
    }

    pub(super) fn wait_status(&self) -> &'static str {
        match self.wait.as_ref().map(|wait| wait.kind) {
            Some(WaitKind::Login) => "waiting_login",
            Some(WaitKind::Device) => "waiting_device",
            Some(WaitKind::Event) => "waiting_event",
            Some(WaitKind::External) => "waiting_external",
            Some(WaitKind::Approval) => "waiting_approval",
            Some(WaitKind::Interrupted) => "interrupted",
            _ => "waiting_user",
        }
    }

    pub(super) fn project(&self, view: &mut Value) {
        view["revision"] = json!(self.revision);
        view["updatedAt"] = json!(self.updated);
        let finished = matches!(view["status"].as_str(),
            Some("completed" | "publishing" | "cancelled" | "cancelling" | "failed"));
        view["stage"] = if finished {
            Value::Null
        } else if self.awaiting_terminal() && view["status"] == "running" {
            json!("命令仍在运行，正在等待原设备回执")
        } else if let Some(stage) = &self.automatic_stage {
            json!(stage)
        } else if self.revising() && self.stage.is_empty() && view["status"] == "running" {
            json!("正在修订上次结果")
        } else { json!(self.stage) };
        view["result"] = if finished { Value::Null } else { json!(self.result) };
        view["milestones"] = json!(self.milestones);
        view["summary"] = json!(self.summary);
        view["hasFullAnswer"] = json!(self.answer_digest.is_some());
        view["pendingInput"] = json!(self.pending_input);
        view["attempt"] = json!(self.attempt);
        if let Some(node) = self.placement.terminal_node() {
            view["terminalNode"] = json!(node);
        }
        if let Some(failure) = &self.failure { view["failure"] = failure.clone(); }
        if !self.artifacts.is_empty() { view["artifacts"] = json!(self.artifacts); }
        if let Some(usage) = &self.usage { view["usage"] = usage.clone(); }
        if let Some(tab) = self.browser.as_ref().filter(|_| matches!(view["status"].as_str(),
            Some("running" | "waiting_login" | "waiting_user"))) {
            view["browser"] = tab.clone();
        }
        if view["status"] == self.wait_status() {
            let Some(wait) = self.wait.as_ref() else { return };
            view["question"] = json!(wait.question);
            if !wait.fields.is_empty() { view["fields"] = json!(wait.fields); }
            view["requestId"] = json!(wait.request_id);
            view["nodeId"] = json!(wait.node_id);
            view["wakeAt"] = json!(wait.wake_at);
        }
    }

    pub(super) fn review(&self, revision: &str, request: &str) -> Result<Value, String> {
        let operation = self.approval.as_ref()
            .filter(|_| self.revision == revision && self.wait.as_ref().is_some_and(|wait|
                wait.kind == WaitKind::Approval && wait.request_id == request))
            .ok_or("The operation changed. Refresh the task list.")?;
        if self.external.origin.is_some() {
            return Ok(json!({"name":operation.resolved.name,
                "origin":self.external.origin,"parameters":{
                    "message":operation.resolved.parameters.get("message")
                }}));
        }
        Ok(json!(operation.resolved))
    }

    pub(super) fn ask(&mut self, kind: WaitKind, question: String, node_id: Option<String>, wake_at: Option<i64>) {
        self.clear_wait();
        self.automatic_stage = None;
        self.in_flight = None;
        self.wait = Some(Wait { kind, question, request_id: nonce(), node_id, wake_at,
            fields: Vec::new(), has_result: false });
    }

    pub(super) fn open_form(&mut self, question: String, fields: Vec<AskField>) -> Result<(), String> {
        if fields.is_empty() || question.trim().is_empty() || question.chars().count() > 600 {
            return Err("ASK 需要简短说明和至少一个字段。".into());
        }
        validate_fields(&fields)?;
        self.ask(WaitKind::Input, question, None, None);
        if let Some(wait) = &mut self.wait { wait.fields = fields; }
        self.touch();
        Ok(())
    }

    pub(super) fn matches_form(&self, question: &str, fields: &[AskField]) -> bool {
        self.wait.as_ref().is_some_and(|w| w.kind == WaitKind::Input
            && w.question == question && w.fields.as_slice() == fields)
    }

    pub(super) fn interrupted(&mut self) {
        self.placement.interrupted();
        let remark = match self.in_flight.take() {
            Some(name) => format!("执行设备在执行 {name} 时中断，结果未知。请核实操作结果并说明如何继续。"),
            None => "执行设备在任务结束前中断，已保留进度。请确认是否继续。".into(),
        };
        self.ask(WaitKind::Interrupted, remark, None, None);
    }

    pub(super) fn complete(&mut self, mut body: String) -> String {
        self.previous_summary = None;
        self.partial_answer = None;
        for screenshot in &self.screenshots {
            if !body.lines().any(|line| line.trim() == screenshot) {
                body.push_str("\n\n");
                body.push_str(screenshot);
            }
        }
        body
    }

    pub(super) fn prepare_notice(&mut self, spec: &ScheduleSpec, due: i64) {
        let Some(wait) = self.wait.as_ref() else { return };
        if wait.kind == WaitKind::External { return; }
        let question = match wait.kind {
            WaitKind::Approval => "有一项操作需要你在后台任务中确认。".to_string(),
            WaitKind::Input => "需要你在对话中的 ASK 面板补充信息。".to_owned(),
            WaitKind::Login => "请在浏览器登录，完成后回到对话确认。".to_owned(),
            _ => wait.question.clone(),
        };
        let mut message = ChatMessage::new_with_markdown("ai".into(),
            format!("**{}**\n\n{}", spec.title, question));
        message.completedAt = currentTimeMillis();
        if let Some(browser) = &self.browser {
            message.pluginExtensions.insert("host.moss.browser".into(), browser.clone());
        }
        message.pluginExtensions.insert("host.moss.intervention".into(), json!({
            "taskId": spec.id, "dueAt": due, "requestId": wait.request_id, "status": self.wait_status(),
        }));
        self.notice = Some(message);
    }

    pub(super) fn instruction(&mut self, text: String) -> Result<(), String> {
        let text = text.trim();
        if text.is_empty() || text.chars().count() > 2000 {
            return Err("Enter a task update of 1 to 2000 characters.".into());
        }
        self.store_instruction(text)
    }

    fn store_instruction(&mut self, text: &str) -> Result<(), String> {
        if self.instructions.iter().map(String::len).sum::<usize>() + text.len() > 32000 {
            return Err("This run has reached its instruction limit. Start a new task.".into());
        }
        self.instructions.push(text.to_owned());
        self.touch();
        Ok(())
    }

    /// Guidance already accepted by this turn must accompany the handoff.
    /// It must not be dropped because task-panel edits have shorter limits.
    pub(super) fn inherit_guidance(&mut self, entries: &std::collections::VecDeque<String>) {
        self.instructions.extend(entries.iter().cloned());
        self.pending_input = !entries.is_empty();
    }

    pub(super) fn context(&self) -> String {
        // Keep full evidence in the private trace. Reproject older checkpoints as
        // well as new ones so retries don't pay again for escaped JSON and polls.
        use crate::core::chat::MossContext::{cost, excerpt};
        let mut recent = Vec::new();
        let mut available = 1800usize;
        for line in self.evidence.iter().rev() {
            let entry = match serde_json::from_str::<Value>(line) {
                Ok(value) if value["tool"].is_string() => {
                    let mut entry = json!({"tool":value["tool"],"status":value["status"]});
                    if value["tool"].as_str().is_some_and(operit_tools::moss_execution::terminal_tool) {
                        // Do not replay arguments from older checkpoints.
                        if let Some(facts) = value["terminal"].as_object() {
                            entry["terminal"] = json!(facts);
                        }
                    } else {
                        for (field, budget) in [("arguments", 100), ("outcome", 260)] {
                            if let Some(text) = value[field].as_str() {
                                let short = excerpt(text, budget);
                                entry[field] = match serde_json::from_str::<Value>(&short) {
                                    Ok(v @ (Value::Object(_) | Value::Array(_))) => v,
                                    _ => Value::String(short),
                                };
                            }
                        }
                    }
                    entry
                }
                _ => Value::String(excerpt(line, 240)),
            };
            if recent.contains(&entry) { continue; }
            let size = cost(&entry.to_string());
            if size > available { continue; }
            recent.push(entry);
            available -= size;
        }
        recent.reverse();
        let files = self.artifacts.iter().rev().take(6).map(|file| json!({
            "worker":file["worker"], "name":file["name"], "bytes":file["bytes"],
            "version":file["version"],
        })).collect::<Vec<_>>();
        json!({
            "stage":self.automatic_stage.as_ref().unwrap_or(&self.stage), "keyResult":self.result, "milestones":self.milestones,
            "browserTab":self.browser,
            "execution":self.placement.context(),
            "previousAnswer":self.previous_summary, "unverifiedFindings":self.partial_answer,
            "recentToolEvidence":recent, "verifiedFiles":files, "userUpdates":self.instructions,
        }).to_string()
    }

    fn save_file(&mut self, item: Value) {
        self.artifacts.retain(|prior| prior["path"] != item["path"] || prior["worker"] != item["worker"]);
        push_recent(&mut self.artifacts, item, 24);
    }

    fn record_files(&mut self, storage: Arc<dyn RuntimeStorageHost>, parts: &[MessagePart]) -> bool {
        if !parts.iter().any(|part| part.attributes.contains_key(operit_tools::ToolExecutionManager::MOSS_OUTPUT_RECEIPT)) {
            return false;
        }
        let directory = match operit_store::ChatOutputStore::ChatOutputStore::new(storage).directory(MOSS_CHAT_ID) {
            Ok(Some(directory)) => directory,
            _ => {
                operit_util::AppLogger::AppLogger::w("MossArtifacts", "Cannot verify the task output binding");
                return false;
            }
        };
        let mut delivered = false;
        for part in parts {
            if let Some(file) = super::super::MossArtifacts::delivered(part, &directory) {
                self.save_file(file);
                delivered = true;
            }
        }
        delivered
    }

    pub(super) fn revision(&self) -> &str { &self.revision }

    pub(super) fn revising(&self) -> bool { self.previous_summary.is_some() }
    pub(super) fn has_updates(&self) -> bool { !self.instructions.is_empty() || !self.denied.is_empty() }
    pub(super) fn capture_declined(&self) -> bool { !self.denied.is_empty() && !self.revising() }

    fn record(&mut self, line: String) {
        push_recent(&mut self.evidence, line, 12);
        self.updated = currentTimeMillis();
    }

    /// A handoff carries completed facts, never an executable tool request.
    pub(super) fn inherit(&mut self, parts: &[MessagePart]) -> Result<usize, String> {
        let mut completed = 0;
        for result in parts.iter().filter(|part| part.kind == MessagePartKind::ToolResult) {
            let call = parts.iter().find(|call| call.isValidatedToolCall()
                && call.toolCallId == result.toolCallId).ok_or("工具回执缺少对应的调用标识。")?;
            let tool = ToolCall {
                name: call.toolName.clone().ok_or("Missing tool name")?,
                parameters: call.toolParameters()?.into_iter().map(|(k, v)| (k, Value::String(v))).collect(),
            };
            let status = result.attributes.get("status").map(String::as_str);
            self.placement.inherit(&tool, result);
            if status == Some("success") && !operit_tools::moss_execution::is_running(result) {
                self.completed_operations.push(operation_id(&tool)?);
            }
            self.record_browser_output(result);
            if !operit_tools::moss_execution::is_running(result) {
                self.record(evidence_line(result, Some(&tool), 300, 500));
            }
            if !result.attributes.contains_key(operit_tools::moss_execution::NOT_SENT) { completed += 1; }
        }
        Ok(completed)
    }

    pub(super) fn handoff_stage(&mut self, stage: &str) {
        self.stage = stage.into();
        self.automatic_stage = None;
        self.touch();
    }

    /// Publish only a coarse, receipt-backed description. Private commands,
    /// URLs, arguments and response text stay out of the activity feed.
    fn record_activity(&mut self, part: &MessagePart, step: usize) {
        if !self.stage.is_empty() && !part.attributes.contains_key(operit_tools::moss_execution::NOT_SENT) { return; }
        let Some(name) = part.toolName.as_deref() else { return };
        let success = part.attributes.get("status").is_some_and(|s| matches!(s.as_str(), "success" | "ok"));
        let label = match (name, success) {
            (_, false) if part.content.starts_with("[moss_no_environment]") => "没有满足依赖的执行环境",
            (_, false) if part.content.starts_with("[moss_probe_unknown]") => "尚未核实执行环境",
            (_, false) if part.content.starts_with("[moss_operation_pending]") => "等待原操作确认",
            (_, false) if part.content.starts_with("[moss_resource_busy]") => "目标正由其他操作使用",
            (_, false) if part.content.starts_with("[moss_duplicate]") => "复用已完成的操作",
            ("visit_web", false) if part.content.contains("WEB_RATE_LIMITED") => "网页来源限流",
            (_, false) if part.content.starts_with("[timeout]") || part.content.contains("timed out") => "操作超时",
            ("visit_web", false) => "网页读取失败",
            (_, false) => "上一步未成功",
            ("visit_web", true) => "已读取网页",
            ("read_file" | "list_files" | "grep_code" | "find_files", true) => "已查阅资料",
            (_, _) if operit_tools::moss_execution::is_running(part) => "命令仍在运行",
            ("get_terminal_session_screen", true) if part.attributes.get("model_content")
                .and_then(|text| serde_json::from_str::<Value>(text).ok())
                .is_some_and(|v| v["state"] == "nonzero_exit") => "命令退出异常",
            ("execute_hidden_terminal_command" | "execute_in_terminal_session", true) => "命令已退出",
            ("write_file" | "apply_file" | "copy_file", true) => "已完成文件操作",
            (MOSS_BROWSER_TOOL_NAME, true) => "已完成浏览器操作",
            _ => "已收到工具结果",
        };
        if part.attributes.contains_key(operit_tools::moss_execution::NOT_SENT) {
            self.automatic_stage = Some(label.into());
            return;
        }
        let line = format!("第 {step} 步 · {label}");
        if self.automatic_stage.as_deref() == Some(label) {
            if let Some(previous) = self.milestones.last_mut() {
                *previous = line;
                return;
            }
        }
        self.automatic_stage = Some(label.into());
        push_recent(&mut self.milestones, line, 8);
    }

    pub(super) fn has_screenshot(&self) -> bool {
        self.screenshots.iter().any(|line| is_screenshot_markdown(line))
    }

    fn record_browser_output(&mut self, part: &MessagePart) {
        if part.toolName.as_deref() != Some(MOSS_BROWSER_TOOL_NAME)
            || part.attributes.get("status").map(String::as_str) != Some("success") {
            return;
        }
        if let Some(card) = operit_tools::tools::MossBrowserTool::browser_card(part) {
            self.browser = Some(card);
        }
        let Ok(value) = serde_json::from_str::<Value>(&part.content) else { return };
        let Some(path) = value["screenshot"].as_str() else { return };
        let markdown = operit_tools::tools::MossBrowserTool::screenshot_markdown(path);
        if value["publishedWithAnswer"] == true && is_screenshot_markdown(&markdown)
            && !self.screenshots.contains(&markdown) {
            push_recent(&mut self.screenshots, markdown, 8);
        }
    }

    pub(super) fn ended(&mut self) {
        self.clear_wait();
        self.pending_input = false;
        self.in_flight = None;
    }

    pub(super) fn approved_call(&self) -> Option<AITool> {
        self.approval.as_ref().filter(|_| self.approved).map(|item| item.original.clone())
    }

    fn grant_matches(&self, request: &ToolCall, access: Option<&ToolAccessSpec>, scope: &str) -> bool {
        self.approved && self.approval.as_ref().is_some_and(|a| {
            a.resolved == *request && access == Some(&a.access) && a.scope == scope
        })
    }

    fn dispatch(&mut self, request: &ToolCall, access: Option<&ToolAccessSpec>, scope: &str) -> Result<(), String> {
        if self.denied.contains(&operation_id(request)?) {
            return Err("The user declined this operation for this task.".into());
        }
        if self.approved {
            if !self.grant_matches(request, access, scope) {
                return Err("The approved operation or participant changed. Review the operation again.".into());
            }
            self.clear_wait();
        }
        self.placement.mark_started(request)?;
        self.in_flight = Some(request.name.clone());
        Ok(())
    }
}

fn push_recent<T>(items: &mut Vec<T>, line: T, max: usize) {
    if items.len() >= max { items.remove(0); }
    items.push(line);
}

pub(super) enum TaskControl {
    CheckExternal,
    Pause,
    Resume,
    Revise(String),
    Append(String),
    Reply(String, String),
    Decide(String, bool),
}

pub(super) fn edit(
    tasks: &mut [Schedule], id: &str, due: i64, revision: String, command: TaskControl,
) -> Result<(), String> {
    let task = tasks.iter_mut().find(|task| task.spec.id == id)
        .ok_or("This task no longer exists.")?;
    if matches!(command, TaskControl::Revise(_)) && (task.group.is_some()
        || task.flow.as_ref().is_some_and(|flow| flow.removing)) {
        return Err("Revise the completed parent result from Background tasks.".into());
    }
    let run = task.lastRun.as_mut()
        .filter(|run| run.dueAt == due && run.progress.revision == revision)
        .ok_or("This run changed. Refresh the task list before acting.")?;
    let progress = &mut run.progress;
    if task.route.external_agent.is_some() {
        if let Some(result) = external::control(progress, &command, &mut run.state) {
            return result;
        }
    }
    match command {
        TaskControl::Revise(text) if matches!(run.state, RunState::Completed) => {
            progress.instruction(text)?;
            progress.placement.allow_new_observation();
            progress.previous_summary = Some(progress.summary.take()
                .ok_or("This task has no saved result to revise.")?);
            progress.retry_message_at = None;
            progress.result.clear();
            progress.stage.clear();
            progress.screenshots.clear();
            progress.browser = None;
            progress.clear_wait();
            run.finishedAt = None;
            run.startedAt = Some(currentTimeMillis());
            run.state = RunState::Resuming;
        }
        TaskControl::Pause if matches!(run.state, RunState::Running | RunState::Resuming) => {
            run.state = if matches!(run.state, RunState::Running) { RunState::Pausing } else { RunState::Paused };
        }
        TaskControl::Resume if matches!(run.state, RunState::Paused | RunState::Failed) => {
            if progress.in_flight.is_some() {
                return Err("Verify the interrupted operation before continuing.".into());
            }
            run.state = RunState::Resuming;
        }
        TaskControl::Append(text) if matches!(run.state, RunState::Running | RunState::Paused
            | RunState::Pausing | RunState::Waiting | RunState::Resuming) => {
            if progress.approved {
                return Err("Wait for the approved operation to finish before adding instructions.".into());
            }
            progress.instruction(text)?;
            // A revised instruction invalidates the previously proposed operation.
            if progress.approval.is_some() {
                progress.clear_wait();
                if matches!(run.state, RunState::Waiting) { run.state = RunState::Resuming; }
            }
            progress.pending_input = true;
        }
        TaskControl::Reply(request, text) if matches!(run.state, RunState::Waiting) => {
            let wait = progress.wait.as_ref().filter(|item| item.request_id == request)
                .ok_or("This question is no longer pending.")?;
            if matches!(wait.kind, WaitKind::Approval | WaitKind::Device) {
                return Err("This request requires its own approval or device.".into());
            }
            let question = wait.question.clone();
            let interrupted = wait.kind == WaitKind::Interrupted;
            if task.route.external_agent.is_some() {
                if wait.kind == WaitKind::Input {
                    if text.trim().is_empty() || text.chars().count() > 2000 {
                        return Err("请填写 1 至 2000 个字符的补充内容。".into());
                    }
                    progress.external.follow_up = Some(text);
                }
            } else {
                if wait.fields.is_empty() {
                    progress.instruction(text)?;
                } else {
                    if text.len() > 12_288 { return Err("ASK 回复过长。".into()); }
                    let values: Vec<String> = serde_json::from_str(&text)
                        .map_err(|_| "请在 ASK 面板逐项填写。")?;
                    if values.len() != wait.fields.len() || values.iter().any(|v| v.trim().is_empty()) {
                        return Err("请回答全部问题后再继续。".into());
                    }
                    if values.iter().map(|v| v.chars().count()).sum::<usize>() > 2000 {
                        return Err("ASK 回复合计最多 2000 字。".into());
                    }
                    let data = wait.fields.iter().zip(values).map(|(field, value)|
                        json!({"field":field.label,"answer":value.trim()})).collect::<Vec<_>>();
                    progress.store_instruction(&format!(
                        "ASK answers for the current task. Tool permissions still apply. {}", json!(data)))?;
                }
                if interrupted { progress.placement.reviewed(); }
                progress.record(format!("Question answered by the user: {question}"));
            }
            progress.clear_wait();
            run.state = RunState::Resuming;
        }
        TaskControl::Decide(request, allow) if matches!(run.state, RunState::Waiting) => {
            progress.wait.as_ref().filter(|item| item.request_id == request && item.kind == WaitKind::Approval)
                .ok_or("This approval is no longer pending.")?;
            let approval = progress.approval.take().ok_or("Missing operation for approval.")?;
            let name = approval.resolved.name.clone();
            progress.clear_wait();
            if allow {
                progress.approved = true;
                progress.approval = Some(approval);
            } else if task.route.external_agent.is_some() {
                if progress.external.handle.is_some() {
                    progress.external.cancelling = false;
                    progress.external.follow_up = None;
                    progress.ask(WaitKind::Interrupted, "已拒绝本次操作，外部任务状态仍需核实。".into(), None, None);
                    progress.touch();
                    return Ok(());
                }
                run.state = RunState::Cancelled;
                run.finishedAt = Some(currentTimeMillis());
                progress.ended();
                progress.touch();
                return Ok(());
            } else {
                progress.denied.push(operation_id(&approval.resolved)?);
                progress.placement.decline(&approval.resolved);
                progress.record(format!("User denied {name}. Do not retry or bypass the decision."));
            }
            run.state = RunState::Resuming;
        }
        _ => return Err("That action is unavailable for the current task state.".into()),
    }
    progress.touch();
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Checkpoint {
    kind: String,
    stage: String,
    #[serde(default)]
    result: String,
    question: Option<String>,
    #[serde(default)]
    fields: Vec<AskField>,
    node_id: Option<String>,
    wake_at: Option<i64>,
}

impl Checkpoint {
    fn apply(self, progress: &mut Progress) -> Result<(), String> {
        let stage = self.stage.trim();
        let result = self.result.trim();
        if stage.is_empty() || stage.chars().count() > 160 || result.chars().count() > 1200 {
            return Err("Provide a stage up to 160 characters and a result up to 1200 characters.".into());
        }
        let wait = match self.kind.as_str() {
            "progress" => None,
            "input" => Some(WaitKind::Input),
            "login" => Some(WaitKind::Login),
            "device" => Some(WaitKind::Device),
            "event" => Some(WaitKind::Event),
            _ => return Err("Unknown checkpoint kind.".into()),
        };
        if self.wake_at.is_some_and(|at| wait != Some(WaitKind::Event) || at <= currentTimeMillis()) {
            return Err("Only future event times can be scheduled.".into());
        }
        if !self.fields.is_empty() {
            if wait != Some(WaitKind::Input) { return Err("Only input checkpoints accept fields.".into()); }
            validate_fields(&self.fields)?;
        }
        if let Some(kind) = wait {
            let question = self.question.filter(|s| !s.trim().is_empty() && s.chars().count() <= 600)
                .ok_or("Provide the user with a question of up to 600 characters.")?;
            if kind == WaitKind::Device && self.node_id.as_ref().is_none_or(|id| id.trim().is_empty()) {
                return Err("Specify the device to wait for.".into());
            }
            progress.ask(kind, question, self.node_id, self.wake_at);
            if let Some(wait) = &mut progress.wait {
                wait.fields = self.fields;
                wait.has_result = !result.is_empty();
            }
        }
        progress.stage = stage.into();
        progress.automatic_stage = None;
        if !result.is_empty() { progress.result = result.into(); }
        let line = format!("{stage}  {result}");
        push_recent(&mut progress.milestones, line.trim().chars().take(400).collect(), 8);
        progress.updated = currentTimeMillis();
        Ok(())
    }
}

/// Task control needs reachability and a browser choice, not ownership of the
/// entire chat runtime. The adapter always reads the current node directory.
pub(super) trait TaskDevices: Send + Sync {
    fn routes(&self) -> Result<RuntimeCoreNodeRouteState, String>;
    fn browser(&self, routes: &RuntimeCoreNodeRouteState) -> Result<String, String>;
}

pub(super) struct RuntimeDevices(pub(super) Arc<dyn ToolRuntimeSupport>);

impl TaskDevices for RuntimeDevices {
    fn routes(&self) -> Result<RuntimeCoreNodeRouteState, String> { self.0.moss_routes() }
    fn browser(&self, routes: &RuntimeCoreNodeRouteState) -> Result<String, String> {
        self.0.moss_browser_node(routes)
    }
}

/// One execution attempt. A release/claim changes the Arc even when the task ID is reused.
#[derive(Clone)]
pub(super) struct TaskSession {
    pub(super) workers: Workers,
    pub(super) storage: Arc<dyn RuntimeStorageHost>,
    pub(super) active: Arc<ActiveRun>,
    pub(super) id: String,
    pub(super) due: i64,
    pub(super) devices: Arc<dyn TaskDevices>,
    pub(super) scope: String,
    pub(super) tool_node: Option<String>,
    pub(super) terminal: Option<operit_tools::moss_execution::TerminalNeeds>,
    pub(super) capability: Option<String>,
    pub(super) locked_browser_tab: Option<String>,
    pub(super) fetch_model_rates: bool,
    pub(super) original: Arc<Mutex<Option<AITool>>>,
}

impl SendMessageCallbacks for TaskSession {
    fn moss_request_identity(&self) -> Option<operit_providers::chat::EnhancedAIService::MossRequestIdentity> {
        let progress = self.current().ok()?;
        Some(operit_providers::chat::EnhancedAIService::MossRequestIdentity {
            task_id: Some(progress.parent.unwrap_or_else(|| self.id.clone())),
            step_id: progress.step_id,
            due_at: Some(self.due),
            turn_id: Some(format!("{}-{}-{}", self.id, self.due, progress.attempt)),
        })
    }

    fn background_run(&self) -> Option<Arc<dyn BackgroundRun>> { Some(Arc::new(self.clone())) }
    fn onNonFatalError(&self, _: operit_providers::chat::llmprovider::AIService::ProviderNotice) {}
    fn onTokenLimitExceeded(&self) {}
}

impl TaskSession {
    fn access<T>(&self, write: impl FnOnce(&Progress) -> bool, edit: impl FnOnce(&mut Run) -> Result<T, String>) -> Result<T, String> {
        let live = self.workers.live.lock().map_err(|e| e.to_string())?;
        if !live.get(&self.id).is_some_and(|active| Arc::ptr_eq(active, &self.active)) {
            return Err("This Moss task attempt has ended.".into());
        }
        let mut tasks = load(self.storage.as_ref())?;
        let run = tasks.iter_mut().find(|task| task.spec.id == self.id)
            .and_then(|task| task.lastRun.as_mut()).filter(|run| run.dueAt == self.due)
            .ok_or("Moss task occurrence changed.")?;
        if !matches!(run.state, RunState::Running | RunState::Pausing)
            && !(self.active.observing && matches!(run.state, RunState::Resuming) && run.progress.awaiting_terminal()) {
            return Err("Moss task is no longer executing.".into());
        }
        let write = write(&run.progress);
        let result = edit(run)?;
        if write {
            let placement = &run.progress.placement;
            if placement.dispatched() {
                let placement = placement.clone();
                if tasks.iter().filter(|task| task.spec.id != self.id && task.hasActiveRun())
                    .filter_map(|task| task.lastRun.as_ref())
                    .any(|other| placement.conflicts_with(&other.progress.placement)) {
                    return Err("[moss_resource_busy] 另一个任务仍占用该目标，未重复执行。".into());
                }
            }
            save(self.storage.as_ref(), &tasks)?;
            self.workers.changed.notify_one();
        }
        Ok(result)
    }

    pub(super) fn update<T>(&self, edit: impl FnOnce(&mut Run) -> Result<T, String>) -> Result<T, String> {
        self.access(|_| true, edit)
    }

    pub(super) fn current(&self) -> Result<Progress, String> {
        self.access(|_| false, |run| Ok(run.progress.clone()))
    }

    pub(super) fn results(&self, artifacts: Vec<Value>, usage: Option<Value>) -> Result<(), String> {
        self.update(|run| {
            let progress = &mut run.progress;
            progress.usage = usage;
            if let Some(report) = &mut progress.usage {
                if report["taskId"] == self.id && report["dueAt"] == self.due {
                    progress.background_totals.include(progress.attempt, report);
                }
            }
            for item in artifacts {
                progress.save_file(item);
            }
            Ok(())
        })
    }

    fn target(&self, reference: &str) -> Result<(String, bool), String> {
        let routes = self.devices.routes()?;
        let node = match routes.resolveNodeReference(reference) {
            CoreNodeReferenceMatch::Resolved(node) => node,
            _ => return Err("Use a unique device ID from list_core_nodes.".into()),
        };
        if node.reachable && !node.canExecute {
            return Err("This device cannot execute tasks.".into());
        }
        Ok((node.nodeId.clone(), node.reachable))
    }
}

fn pin_browser_command(raw: &mut String, window: &str) -> Result<(), String> {
    use operit_tools::tools::MossBrowserTool::MossBrowserCommand;
    let mut command: MossBrowserCommand = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let MossBrowserCommand::Run { window_id, .. } = &mut command else {
        return Err("ASK 续做已绑定标签页，请直接读取原页。".into());
    };
    if window_id.as_deref().is_some_and(|id| id != window) {
        return Err("ASK 续做的标签页与原操作不一致。".into());
    }
    *window_id = Some(window.to_owned());
    command.validate()?;
    *raw = serde_json::to_string(&command).map_err(|e| e.to_string())?;
    Ok(())
}

#[test]
fn ask_browser_continuation_rejects_a_different_tab_and_inventory_commands() {
    let mut implicit = json!({"kind":"run", "steps":[{"kind":"snapshot"}]}).to_string();
    pin_browser_command(&mut implicit, "original-tab").unwrap();
    assert_eq!(serde_json::from_str::<Value>(&implicit).unwrap()["window_id"], "original-tab");
    let mut other = json!({"kind":"run","window_id":"same-title-other-id",
        "steps":[{"kind":"snapshot"}]}).to_string();
    assert!(pin_browser_command(&mut other, "original-tab").is_err());
    let mut inventory = json!({"kind":"list"}).to_string();
    assert!(pin_browser_command(&mut inventory, "original-tab").is_err());
}

impl BackgroundRun for TaskSession {
    fn trace_tag(&self) -> String {
        format!("scope=background task={} dueAt={} step={} observation={}",
            operit_tools::moss_execution::trace_key(&self.id), self.due,
            self.active.completedSteps.load(Ordering::Relaxed).saturating_add(usize::from(!self.active.observing)),
            self.active.observing)
    }

    fn placement(&self) -> Result<operit_tools::moss_execution::Scope, String> {
        let progress = self.current()?;
        let pinned = progress.approval.as_ref().filter(|_| progress.approved)
            .and_then(|approval| approval.resolved.parameters.get("node_id"))
            .and_then(Value::as_str).map(str::to_owned)
            .or_else(|| self.tool_node.clone().filter(|_| self.capability.as_deref().is_none_or(|c| c=="terminal")));
        Ok(operit_tools::moss_execution::Scope {
            state:progress.placement, task:Some(self.id.clone()),
            turn:None,
            pinned, needs:self.terminal.clone(), terminal_task:self.capability.as_deref() == Some("terminal"),
            permit_probe:self.active.policy.permits("get_terminal_info"),
            permit_observation:self.active.policy.permits("get_terminal_session_screen"),
        })
    }

    fn fetch_model_rates(&self) -> bool { self.fetch_model_rates }

    fn has_verified_output(&self) -> bool {
        self.active.verified_output.load(Ordering::Relaxed)
    }

    fn remaining_steps(&self) -> usize {
        self.active.step_limit.saturating_sub(self.active.steps_started.load(Ordering::Relaxed))
    }

    fn begin_step(&self, call: &mut AITool) -> Result<bool, String> {
        if self.active.cancellation.isCancelled() { return Ok(false); }
        if !self.active.policy.permits(&call.name) {
            return Err(format!("后台执行策略未允许工具 {}。", call.name));
        }
        if call.name == MOSS_BROWSER_TOOL_NAME {
            if let Some(tab) = &self.locked_browser_tab {
                let command = call.parameters.iter_mut().find(|p| p.name == "command")
                    .ok_or("ASK 续做缺少浏览器操作。")?;
                pin_browser_command(&mut command.value, tab)?;
            }
        }
        if call.name != MOSS_CHECKPOINT_TOOL_NAME
            && self.active.steps_started.fetch_add(1, Ordering::Relaxed) >= self.active.step_limit {
            return Err("已达到本次后台工具步数上限。".into());
        }
        // Resolve the approved operation before permission checks. Never move
        // a remote browser tab or terminal handle to a different machine.
        let mut offline = None;
        let family = match call.name.as_str() {
            MOSS_BROWSER_TOOL_NAME => Some("browser"),
            "get_terminal_info" | "create_terminal_session" | "execute_hidden_terminal_command"
            | "execute_in_terminal_session" | "execute_in_terminal_session_streaming"
            | "input_in_terminal_session" | "close_terminal_session" | "get_terminal_session_screen" => Some("terminal"),
            "list_files" | "read_file" | "read_file_full" | "read_file_part" | "read_file_binary"
            | "file_info" | "file_exists" | "find_files" | "grep_code" | "write_file" | "write_file_binary"
            | "create_file" | "apply_file" | "edit_file" | "delete_file" | "make_directory" | "move_file"
            | "copy_file" | "zip_files" | "unzip_files" | "download_file" => Some("files"),
            "focus_window" | "tap" | "long_press" | "swipe" | "set_input_text" | "press_key"
            | "click_element" | "get_page_info" | "list_windows" => Some("ui"),
            _ => None,
        };
        let assigned = self.tool_node.as_ref().filter(|_| family.is_some()
            && (self.capability.is_none() || self.capability.as_deref() == family));
        if let Some(target) = assigned {
            let mut local_output = false;
            for p in &call.parameters {
                if !matches!(p.name.as_str(), "path" | "source" | "destination") { continue; }
                if let Some((owner, _)) = operit_vfs::VfsPath::splitNodePath(&p.value) {
                    if self.target(owner)?.0 != *target { return Err("文件与任务指定的设备不一致。".into()); }
                } else if p.value.starts_with("/operitapp/outputs/") || p.value.starts_with("/operitapp/data/temp/visit_web/") {
                    local_output = true;
                }
            }
            if local_output {
                let local = self.devices.routes()?.currentNodeId;
                if let Some(selector) = call.parameters.iter_mut().find(|p| p.name == "node_id") {
                    if selector.value != "auto" && self.target(&selector.value)?.0 != local {
                        return Err("对话产出目录和网页读取缓存属于推理设备。".into());
                    }
                    selector.value = local;
                }
            } else {
                let (id, online) = self.target(target)?;
                if !online { offline = Some(id.clone()); }
                if let Some(node) = call.parameters.iter_mut().find(|p| p.name == "node_id") {
                    if node.value != "auto" && self.target(&node.value)?.0 != id {
                        return Err("工具请求的设备与任务绑定不一致。".into());
                    }
                    node.value = id;
                } else {
                    call.parameters.push(operit_tools::ToolExecutionManager::ToolParameter { name: "node_id".into(), value: id });
                }
            }
        }
        if call.name == MOSS_BROWSER_TOOL_NAME {
            let is_navigation = call.parameters.iter().find(|p| p.name == "command")
                .and_then(|p| serde_json::from_str::<Value>(&p.value).ok())
                .is_some_and(|v| v["window_id"].is_null() && v["steps"][0]["kind"] == "navigate");
            if let Some(node) = call.parameters.iter_mut().find(|p| p.name == "node_id") {
                if node.value == "auto" {
                    if !is_navigation { return Err("Specify the device for an existing browser page.".into()); }
                    let routes = self.devices.routes()?;
                    node.value = self.devices.browser(&routes)?;
                }
                let (id, online) = self.target(&node.value)?;
                node.value = id.clone();
                if !online { offline = Some(id); }
            }
        } else {
            for parameter in &call.parameters {
                if !matches!(parameter.name.as_str(), "path" | "source" | "destination") { continue; }
                let Some((reference, _)) = operit_vfs::VfsPath::splitNodePath(&parameter.value) else { continue };
                let routes = self.devices.routes()?;
                if let CoreNodeReferenceMatch::Resolved(node) = routes.resolveNodeReference(reference) {
                    if !node.reachable {
                        offline = Some(node.nodeId.clone());
                        break;
                    }
                }
            }
        }
        *self.original.lock().map_err(|e| e.to_string())? = Some(call.clone());
        let record_wait = offline.is_some();
        self.access(|_| record_wait, |run| {
            if !matches!(run.state, RunState::Running) || run.progress.pending_input { return Ok(false); }
            if let Some(node) = offline {
                run.progress.record(format!("Pending {} on {node}. The tool has not run yet.", call.name));
                run.progress.ask(WaitKind::Device, format!("正在等待设备 {node} 上线。"), Some(node), None);
                return Ok(false);
            }
            Ok(true)
        })
    }

    fn checkpoint(&self, command: Value) -> Result<(), String> {
        let mut checkpoint: Checkpoint = serde_json::from_value(command).map_err(|e| e.to_string())?;
        if let Some(node) = &checkpoint.node_id {
            let (id, online) = self.target(node)?;
            if checkpoint.kind == "device" && online { return Err("Device is already available.".into()); }
            checkpoint.node_id = Some(id);
        }
        self.update(|run| checkpoint.apply(&mut run.progress))
    }

    fn request_approval(&self, request: &ToolCall, access: &ToolAccessSpec, reason: &str) -> Result<bool, String> {
        let original = self.original.lock().map_err(|e| e.to_string())?.clone()
            .ok_or("Missing Moss tool invocation.")?;
        self.update(|run| {
            let progress = &mut run.progress;
            if request.name.starts_with(operit_tools::tools::a2a::A2ARepository::PACKAGE_PREFIX)
                && progress.external.origin.is_none() {
                return Err("请在任务面板中选择外部 Agent，并确认外发文本。".into());
            }
            if progress.denied.contains(&operation_id(request)?) {
                return Err("This operation was declined. Continue without it.".into());
            }
            if progress.grant_matches(request, Some(access), &self.scope)
                && progress.approval.as_ref().is_some_and(|a| a.original == original)
            {
                return Ok(true);
            }
            if !matches!(run.state, RunState::Running) || progress.pending_input { return Ok(false); }
            progress.ask(WaitKind::Approval, format!("{} · {reason}", request.name), None, None);
            progress.approval = Some(Approval {
                original, resolved: request.clone(), access: access.clone(), scope: self.scope.clone(),
            });
            Ok(false)
        })
    }

    fn admit(&self, request: &ToolCall, access: Option<&ToolAccessSpec>) -> Result<(), String> {
        if !self.active.policy.permits(&request.name) {
            return Err(format!("后台执行策略未允许实际工具 {}。", request.name));
        }
        if self.active.observing {
            return self.access(|_| false, |run| {
                if !matches!(run.state, RunState::Resuming)
                    || run.progress.placement.observation().as_ref() != Some(request)
                    || !access.is_some_and(|spec| spec.effect == operit_tools::ToolExecutionManager::ToolEffect::READ) {
                    return Err("终端回执发生变化，已停止观察。".into());
                }
                Ok(())
            });
        }
        // A plain page read has no external mutation to recover. Validate it
        // under the same lock, but only persist the completed read. Consuming
        // an approval still requires a durable commit before dispatch.
        let plain_visit = request.name == "visit_web" && access.is_some_and(|spec| {
            matches!(spec.effect, operit_tools::ToolExecutionManager::ToolEffect::READ)
        });
        self.access(|progress| !plain_visit || progress.approved, |run| {
            let progress = &mut run.progress;
            if !matches!(run.state, RunState::Running) || progress.pending_input || progress.wait.is_some() {
                return Err("Moss task suspended before tool dispatch.".into());
            }
            if request.name.starts_with(operit_tools::tools::a2a::A2ARepository::PACKAGE_PREFIX) {
                if progress.external.origin.is_none() {
                    return Err("请在任务面板中选择外部 Agent，并确认外发文本。".into());
                }
                if request.name.ends_with(":send_message") {
                    if progress.external.cancelling || !progress.grant_matches(request, access, &self.scope) {
                        return Err("外部委派内容尚未确认或已变更。".into());
                    }
                    progress.external.sent = true;
                }
                if request.name.ends_with(":cancel_task") && !progress.external.cancelling {
                    return Err("未收到对原外部任务的取消请求。".into());
                }
            }
            // Reads may need to be repeated to verify a fresh result. Check
            // the resolved invocation at admission, before the first effect.
            if !access.is_some_and(|spec| matches!(spec.effect, operit_tools::ToolExecutionManager::ToolEffect::READ))
                && !progress.completed_operations.is_empty()
                && progress.completed_operations.contains(&operation_id(request)?) {
                return Err("这项操作已有成功回执。请核对已保存的结果，避免重复执行。".into());
            }
            // Consume approval and mark the side-effect boundary in one durable write.
            let track_read = plain_visit && !progress.approved;
            progress.dispatch(request, access, &self.scope)?;
            self.active.reading_page.store(track_read, Ordering::Relaxed);
            Ok(())
        }).map_err(|error| format!("MOSS admission for {}: {error}", request.name))
    }

    fn finish_step(&self, parts: &[MessagePart]) -> Result<bool, String> {
        let original = self.original.lock().map_err(|e| e.to_string())?.take();
        self.update(|run| {
            let progress = &mut run.progress;
            self.active.reading_page.store(false, Ordering::Relaxed);
            progress.in_flight = None;
            if progress.approved {
                // A hook or a changed permission policy rejected the pending call.
                progress.clear_wait();
            }
            if progress.wait.as_ref().is_none_or(|wait| wait.kind != WaitKind::Approval) {
                if progress.record_files(self.storage.clone(), parts) {
                    self.active.verified_output.store(true, Ordering::Relaxed);
                }
                for part in parts {
                    if part.toolName.as_deref() == Some(MOSS_CHECKPOINT_TOOL_NAME) { continue; }
                    progress.record_browser_output(part);
                    let tool = original.as_ref().map(ToolCall::from);
                    if let Some(call) = &tool { progress.placement.record(call, part); }
                    if !operit_tools::moss_execution::is_running(part) {
                        progress.record(evidence_line(part, tool.as_ref(), 800, 750));
                    }
                    if !part.attributes.contains_key(operit_tools::moss_execution::NOT_SENT) {
                        run.completedSteps += 1;
                    }
                    progress.record_activity(part, run.completedSteps);
                }
                // A missing or mismatched receipt does not clear an admitted operation.
                progress.placement.interrupted();
                if progress.placement.needs_review() && !progress.waiting() {
                    progress.ask(WaitKind::Interrupted,
                        "原命令没有可核实的最终回执，已暂停自动执行。请核对目标状态并说明如何继续，原命令不会自动重发。".into(),
                        None, None);
                }
                if progress.awaiting_terminal() {
                    progress.terminal_steps = self.active.steps_started.load(Ordering::Relaxed);
                    progress.automatic_stage = Some("命令仍在运行".into());
                }
                self.active.completedSteps.store(run.completedSteps, Ordering::Relaxed);
            }
            Ok(matches!(run.state, RunState::Running) && progress.wait.is_none() && !progress.pending_input
                && !progress.awaiting_terminal())
        })
    }
}

impl Workers {
    /// Re-evaluate device and timer waits outside the registry lock.
    pub(super) fn wake(&self, storage: &dyn RuntimeStorageHost, support: &dyn ToolRuntimeSupport) -> Result<(), String> {
        let tasks = load(storage)?;
        let mut needs_routes = false;
        let mut timer_due = false;
        for run in tasks.iter().filter_map(|task| task.lastRun.as_ref()) {
            if !matches!(run.state, RunState::Waiting) { continue; }
            if let Some(wait) = &run.progress.wait {
                needs_routes |= wait.kind == WaitKind::Device;
                timer_due |= wait.wake_at.is_some_and(|at| at <= currentTimeMillis());
            }
        }
        if !needs_routes && !timer_due { return Ok(()); }
        let routes = needs_routes.then(|| support.moss_routes()).transpose();
        let _live = self.live.lock().map_err(|e| e.to_string())?;
        let mut tasks = load(storage)?;
        let mut changed = false;
        for run in tasks.iter_mut().filter_map(|task| task.lastRun.as_mut()) {
            if !matches!(run.state, RunState::Waiting) { continue; }
            let Some(wait) = &run.progress.wait else { continue };
            if wait.ready(routes.as_ref().ok().and_then(Option::as_ref), currentTimeMillis()) {
                let line = format!("Wait condition met. Verify before continuing: {}", wait.question);
                run.progress.record(line);
                run.progress.clear_wait();
                run.state = RunState::Resuming;
                changed = true;
            }
        }
        if changed {
            save(storage, &tasks)?;
            self.notify_ready(&tasks);
        }
        routes.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_tools::runtime_support::{RuntimeCoreNodeRouteState, RuntimeCoreNodeStatus};

    #[test]
    fn resumed_web_evidence_retains_the_document_and_saved_file() {
        let text = format!("Visit key: expired\n\nResults:\n{}\n\nContent Preview:\nVerified finding. {}\n[Content truncated. Full content saved to file: /operitapp/data/temp/page.txt]",
            "[1] Navigation\n".repeat(120), "body ".repeat(2000));
        let part = MessagePart::toolResult("page".into(), 0, Some("1".into()),
            "visit_web".into(), "success".into(), text);
        let saved = crate::core::chat::MossContext::excerpt(task_evidence(&part), 750);
        assert!(saved.starts_with("Verified finding."));
        assert!(saved.ends_with("/operitapp/data/temp/page.txt]"));
        assert!(!saved.contains("expired") && !saved.contains("Navigation"));
    }

    #[test]
    fn resumed_context_bounds_old_payloads_and_keeps_user_instructions() {
        let mut p = Progress::default();
        p.instruction("Keep the references".into()).unwrap();
        for index in 0..12 {
            p.record(json!({"tool":"read_file", "status":"success",
                "arguments":json!({"offset":index}).to_string(),
                "outcome":format!("{index} {} end-{index}", "资料".repeat(1000)),
            }).to_string());
        }
        let view: Value = serde_json::from_str(&p.context()).unwrap();
        assert_eq!(view["userUpdates"][0], "Keep the references");
        let recent = view["recentToolEvidence"].as_array().unwrap();
        assert!(recent.len() < 12);
        let last = recent.last().unwrap();
        assert_eq!(last["arguments"]["offset"], 11);
        assert!(last["outcome"].as_str().unwrap().ends_with("end-11"));
        assert_eq!(p.evidence.len(), 12);
        let mut missing = BackgroundTotals::default();
        let mut report = json!({"requestIndex":1, "unattended":true, "turn":{
            "input":3,"uncachedInput":2,"cachedInput":1,"output":1}});
        missing.include(2, &mut report);
        assert!(report.get("backgroundTotals").is_none());
    }

    #[test]
    fn delivered_jpeg_completes_even_without_a_live_tab() {
        let mut progress = Progress::default();
        let path = "/operitapp/outputs/demo/moss-browser-0123456789abcdef0123456789abcdef.jpg";
        let part = MessagePart::toolResult(
            "capture".into(), 0, None, MOSS_BROWSER_TOOL_NAME.into(), "success".into(),
            json!({"nodeId":"linux","screenshot":path,"publishedWithAnswer":true}).to_string(),
        );
        progress.record_browser_output(&part);
        assert!(progress.has_screenshot());
        assert!(progress.browser.is_none());
        assert!(progress.complete(String::new()).contains(path));
    }

    #[test]
    fn only_the_requested_online_device_or_due_timer_wakes_a_task() {
        let mut routes = RuntimeCoreNodeRouteState {
            currentNodeId: "phone".into(),
            nodes: vec![RuntimeCoreNodeStatus {
                nodeId: "desktop".into(), displayName: "Desktop".into(), userName: String::new(),
                platform: "windows".into(), model: String::new(), reachable: false, canExecute: true,
                relayHops: None, relayPath: None,
            }],
        };
        let mut wait = Wait { kind: WaitKind::Device, request_id: nonce(),
            fields: vec![], node_id: Some("desktop".into()), question: "Waiting".into(), wake_at: None, has_result: false };
        assert!(!wait.ready(Some(&routes), 100));
        routes.nodes[0].reachable = true;
        assert!(wait.ready(Some(&routes), 100));
        routes.nodes[0].nodeId = "different".into();
        assert!(!wait.ready(Some(&routes), 100));
        wait.kind = WaitKind::Event;
        assert!(!wait.ready(None, 100));
        wait.wake_at = Some(100);
        assert!(!wait.ready(None, 99));
        assert!(wait.ready(None, 100));
        wait.kind = WaitKind::Approval;
        assert!(!wait.ready(None, 101));
    }
}
