//! The local foreground owns exactly one presentation at a time. Its producer
//! may outlive the presentation until the current tool batch has settled.
use super::*;
use crate::services::{MossArtifacts, core::ChatHistoryDelegate::ChatHistoryDelegate};
use operit_model::ChatMessagePresentation::PRESENTATION_EXTENSION;
use operit_providers::chat::EnhancedAIService::{ChatGuidanceInbox, MossRequestIdentity};
use operit_store::{ChatExecutionLease::ChatExecutionLease, repository::ChatHistoryManager::ChatHistoryManager};
use operit_tools::runtime_support::MOSS_SCHEDULE_TOOL_NAME;
use operit_util::AppLogger::AppLogger;
use std::sync::atomic::{AtomicBool, AtomicI64};

const TURN: &str = "host.moss.turn";
const RECEIPT: &str = "host.moss.receipt";

/// Navigation and notifications are replicated. Use only category names,
/// never copy a prompt fragment, URL, account or file name into a public title.
fn handoff_title(input: &str) -> &'static str {
    let text = input.to_ascii_lowercase();
    let has = |terms: &[&str]| terms.iter().any(|term| text.contains(term));
    if has(&["截图", "截屏", "screenshot"]) { "截图任务" }
    else if has(&["调研", "调查", "查一下", "research", "investigate"]) {
        if has(&["github", "开源", "仓库", "第三方实现", "repository", "open source"]) { "项目调研" }
        else { "资料调研" }
    } else if has(&["生成网页", "制作网页", "交互网页", "制作网站"]) { "网页制作" }
    else if has(&["整理文件", "归档文件", "整理文档"]) { "文件整理" }
    else if has(&["打包", "编译", "构建项目"]) { "项目构建" }
    else if has(&["写报告", "生成报告", "撰写报告"]) { "报告撰写" }
    else { "对话续办" }
}

#[cfg(test)]
#[test]
fn automatic_titles_expose_only_the_task_category() {
    assert_eq!(handoff_title("再调研一下 skydive 的第三方实现"), "项目调研");
    assert_eq!(handoff_title("调研 GitHub 上的私有项目 secret-a"), "项目调研");
    assert_eq!(handoff_title("帮我截图发给我"), "截图任务");
    assert_eq!(handoff_title("secret-a"), "对话续办");
}

pub(crate) struct Foreground {
    workers: Workers,
    history: ChatHistoryManager,
    worker: String,
    model: Model,
    id: String,
    pub(crate) user_timestamp: i64,
    assistant: AtomicI64,
    lease: ChatExecutionLease,
    detached: AtomicBool,
    receipt: std::sync::OnceLock<Value>,
    title: std::sync::OnceLock<&'static str>,
}

impl std::fmt::Debug for Foreground {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MossForeground").field("id", &self.id).finish()
    }
}

impl Foreground {
    pub(crate) fn new(
        workers: Workers, history: &ChatHistoryManager, id: Option<&str>,
        user_timestamp: i64, lease: ChatExecutionLease, model: Model,
    ) -> Result<Arc<Self>, String> {
        let worker = CoreNodeIdentityStore::new(history.storageHost()).identity()?.nodeId;
        let id = id.map(str::to_owned).unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
        Ok(Arc::new(Self {
            workers, history: history.clone(), worker, id, user_timestamp, lease, model,
            assistant: AtomicI64::new(0), detached: AtomicBool::new(false), receipt: Default::default(),
            title: Default::default(),
        }))
    }

    pub(crate) fn identity(&self) -> MossRequestIdentity {
        MossRequestIdentity { turn_id: Some(self.id.clone()), ..Default::default() }
    }

    pub(crate) fn metadata(&self, status: &str) -> Value {
        json!({"id":self.id, "worker":self.worker, "userTimestamp":self.user_timestamp, "status":status})
    }

    pub(crate) fn attach(&self, timestamp: i64) {
        self.assistant.store(timestamp, Ordering::Release);
    }

    fn task_id(&self) -> String {
        format!("turn-{}", self.assistant.load(Ordering::Acquire))
    }

    pub(crate) fn receipt(&self, status: &str) -> Value {
        json!({"id":self.task_id(), "worker":self.worker,"dueAt":self.user_timestamp,
            "title":self.title.get().copied().unwrap_or("对话续办"), "status":status})
    }

    pub(crate) fn record_receipt(&self, receipt: Value) {
        let _ = self.receipt.set(receipt);
    }

    pub(crate) fn attach_receipt(&self, message: &mut ChatMessage) {
        if let Some(receipt) = self.receipt.get() {
            message.pluginExtensions.insert(RECEIPT.into(), receipt.clone());
        }
    }

    pub(crate) fn detached(&self) -> bool {
        self.detached.load(Ordering::Acquire)
    }

    /// The journal is device-private. A new model request only starts after the
    /// host has atomically published the resolved invocation batch.
    pub(crate) fn checkpoint(&self, parts: &[MessagePart]) -> Result<(), String> {
        let path = checkpoint_path(self.assistant.load(Ordering::Acquire));
        let bytes = serde_json::to_vec(parts).map_err(|e| e.to_string())?;
        self.history.storageHost().writeBytesAtomically(&path, &bytes).map_err(|e| e.to_string())
    }

    pub(crate) fn done(&self) {
        remove_checkpoint(self.history.storageHost().as_ref(), self.assistant.load(Ordering::Acquire));
    }

    pub(crate) fn detach(&self, inbox: &ChatGuidanceInbox, lease: &ChatExecutionLease) -> Result<(), String> {
        let storage = self.history.storageHost();
        let id = self.task_id();
        let at = self.user_timestamp;
        let user = self.history.loadChatMessageVariant(MOSS_CHAT_ID, at, 0).map_err(|e| e.to_string())?;
        if user.sender != "user" { return Err("上轮用户消息已变更。".into()); }
        let input = user.displayText();
        let mut live = self.workers.live.lock().map_err(|e| e.to_string())?;
        let mut tasks = load(storage.as_ref())?;
        if tasks.iter().any(|task| task.spec.id == id) {
            return Err("这轮对话已有续办记录。".into());
        }
        // Bound the catalog preview. Restore the full instruction from the
        // original committed message only on its owner device.
        let title = handoff_title(&input);
        let spec = ScheduleSpec {
            id: id.clone(), title: title.into(),
            instruction: crate::core::chat::MossContext::excerpt(&input, 240),
            firstRunAt: at, intervalMinutes: None,
        };
        let mut task = Schedule::handoff(spec)?;
        task.route.node_id = Some(self.worker.clone());
        task.chat_model = Some(self.model.clone());
        tasks.push(task);
        let mut progress = Progress::default();
        progress.source_message = Some((at, digest(input.as_bytes())));
        progress.handoff_stage("等待已发出的请求结束");
        inbox.detach_with(|pending| {
            progress.inherit_guidance(pending);
            tasks.last_mut().expect("inserted task").lastRun = Some(Run {
                dueAt: at, startedAt: Some(at), finishedAt: None, completedSteps: 0,
                state: RunState::Running, progress,
            });
            save(storage.as_ref(), &tasks)?;
            if let Err(error) = lease.settleMossTurn() {
                tasks.pop();
                save(storage.as_ref(), &tasks)?;
                return Err(error.to_string());
            }
            Ok(())
        })?;
        let _ = self.title.set(title);
        self.detached.store(true, Ordering::Release);
        live.insert(id.clone(), Arc::new(ActiveRun { settling: true, ..Default::default() }));
        self.workers.changed.notify_one();
        AppLogger::i("MossTurn", &format!("foreground.released task={id}"));
        Ok(())
    }

    pub(crate) fn settle(
        &self, history: &mut ChatHistoryDelegate, message: ChatMessage,
        failure: Option<String>,
    ) -> Result<(), String> {
        let result = self.settle_owned(history, message, failure);
        let release = self.lease.release().map_err(|e| e.to_string());
        result.and(release)
    }

    fn settle_owned(
        &self, history: &mut ChatHistoryDelegate, mut message: ChatMessage,
        failure: Option<String>,
    ) -> Result<(), String> {
        let storage = self.history.storageHost();
        let id = self.task_id();
        let at = self.user_timestamp;
        let mut live = self.workers.live.lock().map_err(|e| e.to_string())?;
        // The registry lock excludes the scheduler through the final durable
        // write. On an I/O error a new claim can recover the interrupted run.
        live.remove(&id);
        let mut tasks = load(storage.as_ref())?;
        let task = tasks.iter_mut().find(|task| task.spec.id == id)
            .ok_or("接续任务已变更，请检查后台记录。")?;
        let run = task.lastRun.as_mut().filter(|run| run.dueAt == at)
            .ok_or("接续任务已变更，请检查后台记录。")?;
        let progress = &mut run.progress;
        let delivered = message.pluginExtensions.contains_key(RECEIPT);
        let settled = !message.parts.iter().any(|part| part.kind == MessagePartKind::ToolCall
            && !message.parts.iter().any(|response| response.kind == MessagePartKind::ToolResult
                && response.toolCallId == part.toolCallId));
        if settled && !delivered && !matches!(run.state, RunState::Cancelling) && failure.is_none() {
            run.completedSteps = progress.inherit(&message.parts)?;
        }
        let answer = finalSummary(&message.parts).ok();
        let now = currentTimeMillis();
        let reason = if matches!(run.state, RunState::Cancelling) {
            progress.ended();
            run.state = RunState::Cancelled;
            "cancelled"
        } else if let Some(error) = failure {
            AppLogger::w("MossTurn", &format!("detached task={id} error={error}"));
            MessagePart::settleInterruptedCalls(&mut message.parts, &error);
            progress.failure = Some(failure_details(&error, "foreground"));
            progress.ended();
            run.state = RunState::Failed;
            "failed"
        } else if delivered || (settled && !progress.placement.has_pending()
            && (answer.is_some() || silent(&message)) && !progress.pending_input) {
            progress.ended();
            progress.summary = answer;
            run.state = RunState::Completed;
            "completed"
        } else if settled && !progress.placement.needs_review() {
            progress.handoff_stage(if run.completedSteps == 0 { "已接收上轮请求" } else { "已保存上轮工具结果" });
            run.state = if matches!(run.state, RunState::Pausing) { RunState::Paused } else { RunState::Resuming };
            "background"
        } else {
            MessagePart::settleInterruptedCalls(&mut message.parts, "工具执行结果未确认");
            if progress.placement.needs_review() {
                progress.ask(control::WaitKind::Interrupted,
                    "原命令没有可核实的最终回执。请核对目标状态并说明如何继续，原命令不会自动重发。".into(),
                    None, None);
            } else {
                progress.interrupted();
            }
            progress.prepare_notice(&task.spec, at);
            run.state = RunState::Waiting;
            "interrupted"
        };
        if !matches!(reason, "background" | "interrupted") { run.finishedAt = Some(now); }
        progress.touch();
        let status = match &run.state {
            RunState::Completed => "completed", RunState::Failed => "failed", RunState::Cancelled => "cancelled",
            RunState::Paused => "paused", RunState::Waiting => "interrupted", _ => "resuming",
        };
        if !delivered {
            message.pluginExtensions.insert(RECEIPT.into(), self.receipt(status));
        }
        if let Some(items) = message.pluginExtensions.get("host.moss.artifacts").and_then(|v| v["items"].as_array()) {
            progress.artifacts = items.clone();
        }
        if let Some(usage) = message.pluginExtensions.get("host.moss.usage") {
            progress.usage = Some(usage.clone());
        }
        let outcome = match run.state {
            RunState::Completed => RunOutcome::Completed { summary: progress.summary.clone().unwrap_or_default() },
            RunState::Failed => RunOutcome::Failed { error: "Foreground interrupted before completion".into() },
            RunState::Cancelled => RunOutcome::Cancelled,
            _ => RunOutcome::Suspended,
        };
        let record = RunTrace { taskId:id.clone(), dueAt:at, attempt:progress.attempt, parts:message.parts.clone(), outcome };
        storage.writeBytesAtomically(&tracePath(&id, at), &serde_json::to_vec(&record)
            .map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        save(storage.as_ref(), &tasks)?;
        drop(live);
        self.workers.notify_ready(&tasks);
        if reason == "interrupted" { self.workers.summaries.notify_one(); }
        decorate_terminal(&mut message, reason);
        history.commitAssistantMessageSegment(MOSS_CHAT_ID.into(), message, None)?;
        self.done();
        AppLogger::i("MossTurn", &format!("foreground.settled task={id} outcome={reason}"));
        Ok(())
    }
}

fn checkpoint_path(assistant: i64) -> String {
    format!("{RUNTIME_MOSS_DIR_PATH}/foreground/{assistant}.json")
}

fn remove_checkpoint(storage: &dyn RuntimeStorageHost, timestamp: i64) {
    let path = checkpoint_path(timestamp);
    if let Err(error) = storage.exists(&path).and_then(|exists| if exists {
        storage.delete(&path, false)
    } else { Ok(()) }) {
        AppLogger::w("MossTurn", &format!("checkpoint cleanup failed: {error}"));
    }
}

pub(crate) fn recover_foreground(
    workers: &Workers, history: &mut ChatHistoryDelegate, worker: &str,
) -> Result<(), String> {
    let mut recovered = workers.recovered.lock().map_err(|e| e.to_string())?;
    if *recovered { return Ok(()); }
    let store = history.chatHistoryManager.storageHost();
    let unfinished = history.chatHistoryManager.interruptedMossMessages(worker).map_err(|e| e.to_string())?;
    for mut message in unfinished {
        let path = checkpoint_path(message.timestamp);
        if store.exists(&path).map_err(|e| e.to_string())? {
            message.parts = serde_json::from_slice(&store.readBytes(&path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        }
        let timestamp = message.timestamp;
        MessagePart::settleInterruptedCalls(&mut message.parts, "执行设备已重新启动");
        message.completedAt = currentTimeMillis();
        message.contentStream = None;
        decorate_terminal(&mut message, "interrupted");
        history.commitAssistantMessageSegment(MOSS_CHAT_ID.into(), message, None)?;
        remove_checkpoint(store.as_ref(), timestamp);
    }
    *recovered = true;
    Ok(())
}

fn dispatch_receipt(parts: &[MessagePart]) -> Option<Value> {
    for result in parts.iter().rev().filter(|part| part.kind == MessagePartKind::ToolResult
        && part.toolName.as_deref() == Some(MOSS_SCHEDULE_TOOL_NAME)
        && part.attributes.get("status").is_some_and(|s| s == "success"))
    {
        let call = parts.iter().find(|call| call.isValidatedToolCall() && call.toolCallId == result.toolCallId)?;
        let command: Value = serde_json::from_str(call.toolParameters().ok()?.get("command")?).ok()?;
        if !matches!(command["kind"].as_str(), Some("ask" | "run_now" | "plan" | "revise" | "append" | "resume")) {
            continue;
        }
        let payload: Value = serde_json::from_str(&result.content).ok()?;
        let [row] = payload["schedules"].as_array()?.as_slice() else { return None; };
        if row["id"] != command["id"] || row["snapshot"] == true || !row["worker"].is_string()
            || !row["dueAt"].is_i64() || !row["title"].is_string() { return None; }
        let mut receipt = json!({"id":row["id"],"worker":row["worker"],"dueAt":row["dueAt"],
            "status":row["status"],"title":row["title"]});
        if command["kind"] == "ask" && row["requestId"].is_string() {
            receipt["requestId"] = row["requestId"].clone();
        }
        return Some(receipt);
    }
    None
}

pub(crate) fn turn_metadata(message: &mut ChatMessage, service: &EnhancedAIService) {
    if let Some(usage) = service.getLastMossRequestDiagnostics() {
        message.pluginExtensions.insert("host.moss.usage".into(), json!(usage));
    }
    if let Some(receipt) = dispatch_receipt(&message.parts) {
        message.pluginExtensions.insert(RECEIPT.into(), receipt);
    }
    if let Some(card) = message.parts.iter().rev().find_map(operit_tools::tools::MossBrowserTool::browser_card) {
        message.pluginExtensions.insert("host.moss.browser".into(), card);
    }
    match MossArtifacts::collect(&service.tool_handler.getContext(), &message.parts) {
        Ok(items) if !items.is_empty() => MossArtifacts::attach(message, &items),
        Ok(_) => {}
        Err(e) => { AppLogger::w("MossArtifacts", &e); }
    }
}

fn silent(message: &ChatMessage) -> bool {
    let mut parts = message.parts.iter().filter(|part|
        !(part.kind == MessagePartKind::Markdown && part.content.is_empty()));
    matches!(parts.next(), Some(part) if part.kind == MessagePartKind::Status
        && part.partId == "moss-no-reply" && part.attributes.get("reason").is_some_and(|s| s == "moss_no_reply"))
        && parts.next().is_none()
}

pub(crate) fn decorate_terminal(message: &mut ChatMessage, outcome: &str) {
    if let Some(presentation) = message.pluginExtensions.get_mut(PRESENTATION_EXTENSION) {
        presentation["pending"] = Value::Bool(false);
    }
    if outcome == "completed" && silent(message) {
        if let Some(info) = message.pluginExtensions.get_mut(TURN) { info["status"] = "silent".into(); }
        return;
    }
    let visible = message.parts.iter().rev().take_while(|p|
        !matches!(p.kind, MessagePartKind::ToolCall | MessagePartKind::ToolResult))
        .any(|p| p.kind == MessagePartKind::Markdown && !p.incomplete && !p.content.trim().is_empty());
    let outcome = if outcome == "completed" && !visible { "empty" } else { outcome };
    if let Some(info) = message.pluginExtensions.get_mut(TURN) { info["status"] = outcome.into(); }
    let text = match outcome {
        "completed" => return,
        "cancelled" => "本轮已取消。",
        "failed" => "本轮执行失败，已保留收到的结果。请核对后再继续。",
        "background" => "已转入后台继续处理，可以在任务中查看进度。",
        "interrupted" => "本轮在应用退出时中断。请先核对已完成的操作，再决定是否继续。",
        _ if message.pluginExtensions.contains_key(RECEIPT) => "已收到任务回执，可在后台任务中查看进度。",
        _ if message.pluginExtensions.contains_key("host.moss.artifacts") => "文件已生成。",
        _ => "本轮已结束，未收到可显示的答复。请检查执行记录后重试。",
    };
    let next = message.parts.iter().map(|p| p.sequence).max().unwrap_or(-1).saturating_add(1);
    let content = if visible { format!("\n\n{text}") } else { text.into() };
    message.parts.push(MessagePart::markdown(format!("moss-status-{next}"), next, content));
}
