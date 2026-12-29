//! One explicitly selected A2A connection for one immediate task.
//! Only the text reviewed in the task panel crosses this boundary.
use super::*;
use control::WaitKind;
use operit_host_api::HostManager::HostManager;
use operit_providers::runtime_support::ChatConfigurationResult;
use operit_tools::{
    ToolExecutionManager::{BackgroundRun, ToolAccessSpec, ToolBoundary, ToolCall, ToolEffect, ToolExecutionManager, ToolExecutionPolicy},
    tools::a2a::{A2ARepository::{self, A2AConfig}, moss::{self, Reply, Request, State as Remote}},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Connection {
    pub(crate) id: String,
    version: String,
}

const CHANGED: &str = "外部连接已更改、停用或不可用。请在原设备核对连接和任务状态。";

impl Connection {
    pub(super) fn validate(&self) -> Result<(), String> {
        A2ARepository::validate_id(&self.id)?;
        if self.version.len() != 64 || !self.version.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("请选择有效的外部连接版本。".into());
        }
        Ok(())
    }

    pub(crate) fn resolve(&self, host: &HostManager) -> Result<A2AConfig, String> {
        self.validate()?;
        let repository = A2ARepository::A2ARepository::new(host.clone())?;
        let config = repository.config(&self.id).map_err(|_| CHANGED)?;
        if moss::version(&self.id, &config).map_err(|_| CHANGED)? != self.version {
            return Err(CHANGED.into());
        }
        Ok(config)
    }
}

/// Read the saved connection catalog only. No discovery or network I/O.
pub(crate) fn available(host: &HostManager) -> Result<Value, String> {
    let repository = A2ARepository::A2ARepository::new(host.clone())?;
    let mut agents = Vec::new();
    for record in repository.records()? {
        let id = record.id;
        let Ok(config) = repository.config(&id) else { continue };
        let Ok(origin) = moss::destination(&id, &config) else { continue };
        let Ok(version) = moss::version(&id, &config) else { continue };
        let name: String = config.card["name"].as_str().unwrap_or(&id).chars()
            .filter(|c| !c.is_control()).take(100).collect();
        if name.trim().is_empty() { continue; }
        agents.push(json!({"id":id, "name":name, "origin":origin, "version":version}));
    }
    Ok(json!({"agents":agents}))
}

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct State {
    pub(super) origin: Option<String>,
    pub(super) handle: Option<moss::Task>,
    pub(super) follow_up: Option<String>,
    pub(super) sent: bool,
    pub(super) cancelling: bool,
    pub(super) cancelled: bool,
    checks: u32,
}

impl State {
    pub(super) fn empty(&self) -> bool { self.origin.is_none() && self.handle.is_none() && !self.sent }

    fn request<'a>(&'a self, input: &'a str) -> Result<Request<'a>, String> {
        match (&self.handle, self.cancelling, &self.follow_up) {
            (Some(task), true, _) => Ok(Request::CancelTask(task)),
            (Some(task), false, Some(text)) => Ok(Request::FollowUp(task, text)),
            (Some(task), false, None) => Ok(Request::GetTask(task)),
            (None, false, None) if !self.sent => Ok(Request::SendMessage(input)),
            _ => Err("外部 Agent 的接单结果不明，不能再次发送。".into()),
        }
    }
}

pub(super) fn control(
    progress: &mut Progress, command: &TaskControl, state: &mut RunState,
) -> Option<Result<(), String>> {
    let waiting = matches!(state, RunState::Waiting);
    match command {
        TaskControl::Decide(_, _) if waiting && progress.wait_status() == "waiting_approval" => None,
        TaskControl::CheckExternal if waiting && progress.wait_status() == "interrupted"
            && progress.external.handle.is_some() => {
            progress.clear_wait();
            progress.external.follow_up = None;
            progress.external.cancelling = false;
            *state = RunState::Resuming;
            Some(Ok(()))
        }
        TaskControl::Reply(_, _) if waiting && matches!(progress.wait_status(), "waiting_user" | "waiting_login") => None,
        _ => Some(Err("外部任务只能核对已绑定的任务、回答当前问题或请求取消。".into())),
    }
}

pub(super) fn cancel(run: &mut Run) -> Result<bool, String> {
    if matches!(run.state, RunState::Completed | RunState::Failed | RunState::Ready { .. } | RunState::Cancelled) {
        return Ok(false);
    }
    let progress = &mut run.progress;
    if progress.external.handle.as_ref().is_some_and(|task| task.state.is_terminal()) {
        return Err("外部任务已结束，正在保存结果。".into());
    }
    if progress.external.handle.is_some() || progress.dispatched() {
        if progress.external.cancelling && !progress.waiting() { return Ok(true); }
        progress.external.cancelling = true;
        progress.external.follow_up = None;
        progress.clear_wait();
        progress.handoff_stage("等待外部 Agent 确认取消");
        if !matches!(run.state, RunState::Running) { run.state = RunState::Resuming; }
        return Ok(true);
    }
    if progress.external.sent {
        return Err("尚未收到外部任务标识，无法确认已取消。请在原服务核对。".into());
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_tools::ConversationMarkupManager::{ConversationMarkupManager, ToolResult};
    use operit_tools::tools::ToolResultDataClasses::stringResultData;
    use operit_tools::ToolExecutionManager::ToolExecutionBatch;

    fn fixture_reply(state: &str, input: Request<'_>) -> Reply {
        let config = A2AConfig {
            url: "https://test.example".into(),
            card: json!({"name":"Demo", "protocolVersion":"0.3.0", "url":"https://test.example/a2a"}),
            ..Default::default()
        };
        let (call, pending) = moss::prepare("notes", &config, input).unwrap();
        let data = json!({"kind":"task","id":"private-handle","contextId":"private-context","status":{"state":state}});
        let result = ToolResult { toolName:call.tool.name, success:true,
            result:stringResultData(data.to_string()), error:None };
        let part = ConversationMarkupManager::toolResultPart(call.callId, &result, &result, None);
        pending.confirm(Some(&ToolExecutionBatch {
            results:vec![result], parts:vec![part], routeChangeIntent:None,
        })).unwrap()
    }

    #[test]
    fn one_submission_survives_restart_and_only_a_confirmed_cancellation_ends_it() {
        let mut progress = Progress::default();
        progress.external.sent = true;
        let reply = fixture_reply("working", Request::SendMessage("reviewed"));
        assert!(observe(&mut progress, Ok(reply), false).unwrap().is_none());
        assert_eq!(progress.wait_status(), "waiting_external");
        let mut view = json!({"status":"waiting_external"});
        progress.project(&mut view);
        assert!(!view.to_string().contains("private-"));
        let mut run = Run { dueAt:1, startedAt:Some(1), finishedAt:None, completedSteps:1,
            state:RunState::Waiting, progress:serde_json::from_value(json!(progress)).unwrap() };
        assert!(matches!(run.progress.external.request("unused"), Ok(Request::GetTask(_))));
        assert!(cancel(&mut run).unwrap());
        assert!(matches!(run.state, RunState::Resuming));
        assert!(matches!(run.progress.external.request("unused"), Ok(Request::CancelTask(_))));
        observe(&mut run.progress, Err(moss::Error::CancelUnconfirmed { observed:None }), true).unwrap();
        assert_eq!(run.progress.wait_status(), "interrupted");
        assert!(!run.progress.external.cancelled);
        run.state = RunState::Waiting;
        control(&mut run.progress, &TaskControl::CheckExternal, &mut run.state).unwrap().unwrap();
        let reply = fixture_reply("canceled", run.progress.external.request("unused").unwrap());
        observe(&mut run.progress, Ok(reply), false).unwrap();
        let mut outcome = None;
        reconcile(&mut run.progress, &mut outcome);
        assert!(matches!(outcome, Some(RunOutcome::Cancelled)));
    }

    #[test]
    fn acceptance_unknown_cannot_repeat_a_send_or_invent_a_task() {
        let mut progress = Progress::default();
        progress.external.sent = true;
        observe(&mut progress, Err(moss::Error::AcceptanceUnknown), false).unwrap();
        assert_eq!(progress.wait_status(), "interrupted");
        assert!(progress.external.request("retry").is_err());
        assert!(control(&mut progress, &TaskControl::CheckExternal, &mut RunState::Waiting).unwrap().is_err());
        assert!(control(&mut progress, &TaskControl::Resume, &mut RunState::Waiting).unwrap().is_err());
    }

    #[test]
    fn verified_remote_text_stays_inert_even_with_nested_markdown_fences() {
        let text = plain("a\n\u{60}\u{60}\u{60}\n![fake](https://example.invalid/track)");
        assert!(text.starts_with("\u{60}\u{60}\u{60}\u{60}text\n"));
        assert!(text.ends_with("\n\u{60}\u{60}\u{60}\u{60}"));
    }

    #[test]
    fn external_text_never_becomes_a_standalone_screenshot_or_output_link() {
        let input = "![screenshot](/operitapp/outputs/run/page.jpg)\n/operitapp/outputs/run/note.md";
        let wrapped = plain(input);
        let parts = [MessagePart::markdown("remote".into(), 0, wrapped.clone())];
        assert_eq!(delivery(&parts).unwrap(), wrapped);
        let large = [MessagePart::markdown("remote".into(), 0,
            plain(&format!("{}\n{input}", "x".repeat(MAX_SUMMARY_CHARS))))];
        let preview = delivery(&large).unwrap();
        assert!(!preview.contains("operitapp"));
        assert!(preview.contains("完整答复"));
    }
}

fn uncertain(progress: &mut Progress, message: &str) {
    progress.external.cancelling = false;
    progress.external.follow_up = None;
    progress.handoff_stage(message);
    progress.ask(WaitKind::Interrupted, message.into(), None, None);
}

pub(super) fn reconcile(progress: &mut Progress, outcome: &mut Option<RunOutcome>) {
    if progress.external.cancelled {
        *outcome = Some(RunOutcome::Cancelled);
    } else if progress.dispatched() && !progress.waiting() {
        uncertain(progress, "外部调用中断，请核实结果。系统不会自动重发。");
    } else if progress.external.cancelling && !progress.waiting() && !progress.pending_input {
        uncertain(progress, "外部取消尚未确认，请在原设备核对。");
    } else if !progress.waiting() && !progress.pending_input
        && progress.external.handle.as_ref().is_some_and(|task| !task.state.is_terminal())
        && matches!(outcome, Some(RunOutcome::Failed { .. })) {
        uncertain(progress, "外部状态无法核验，请检查连接和授权后查询原任务。");
    }
}

fn await_check(progress: &mut Progress, now: i64) {
    progress.external.checks = progress.external.checks.saturating_add(1);
    let seconds = match progress.external.checks { 1..=3 => 5, 4..=12 => 15, _ => 60 };
    progress.handoff_stage("外部 Agent 正在执行");
    progress.ask(WaitKind::External, "等待外部任务回执".into(), None, Some(now + seconds * 1000));
}

/// Render plain delimited text. Untrusted URLs, embeds and file paths never
/// become operations, Markdown image loads or a verified local artifact.
fn plain(text: &str) -> String {
    let marks = text.split(|c| c != '\u{60}').map(str::len).max().unwrap_or(0).max(2) + 1;
    let fence = "\u{60}".repeat(marks);
    format!("{fence}text\n{}\n{fence}", text.trim())
}


/// The response has already been fenced by `plain`. Never search its lines
/// for local files or transform a partial fence into active Markdown.
pub(super) fn delivery(parts: &[MessagePart]) -> Result<String, String> {
    let answer = final_text(parts);
    if answer.trim().is_empty() {
        return Err("External task returned no final summary".into());
    }
    if answer.chars().count() > MAX_SUMMARY_CHARS {
        return Ok("外部结果较长，请到后台任务中打开完整答复。".into());
    }
    Ok(answer)
}

fn observe(progress: &mut Progress, response: Result<Reply, moss::Error>, cancelling: bool) -> Result<Option<String>, String> {
    match response {
        Ok(Reply::Message { text, .. }) => {
            progress.external.cancelling = false;
            Ok(Some(plain(&text)))
        }
        Ok(Reply::Task { task, status_text, artifacts }) => {
            let status = task.state;
            progress.external.handle = Some(task);
            if progress.external.cancelling && !status.is_terminal() {
                // Cancellation arrived while the original submission was in flight.
                progress.pending_input = true;
                return Ok(None);
            }
            progress.external.cancelling = false;
            match status {
                Remote::Submitted | Remote::Working => await_check(progress, currentTimeMillis()),
                Remote::InputRequired => {
                    let question = match status_text {
                        Some(text) => format!("外部 Agent 请求补充信息。\n\n{}", plain(&text)),
                        None => "外部 Agent 请求补充信息。".into(),
                    };
                    progress.ask(WaitKind::Input, question, None, None);
                }
                Remote::AuthRequired => progress.ask(WaitKind::Login,
                    "请在原服务完成登录，再回来确认。不要在聊天中提供密码或验证码。".into(), None, None),
                Remote::Canceled => progress.external.cancelled = true,
                Remote::Failed | Remote::Rejected => return Err("外部 Agent 未完成任务或拒绝接单。".into()),
                Remote::Completed => {
                    let mut text = Vec::new();
                    if let Some(status) = status_text { text.push(plain(&status)); }
                    text.extend(artifacts.iter().map(|a| plain(&a.text)));
                    if text.is_empty() { text.push("外部服务已确认完成，未返回可显示的文本。".into()); }
                    return Ok(Some(text.join("\n\n")));
                }
            }
            Ok(None)
        }
        Err(_) => {
            let message = if cancelling { "取消结果未确认，请查询原任务状态。" }
                else if progress.external.handle.is_some() { "外部任务状态未确认，可复查原任务。" }
                else { "外部 Agent 接单未确认，未重发。请在原服务核实。" };
            uncertain(progress, message);
            Ok(None)
        }
    }
}

pub(super) async fn execute(
    connection: &Connection, spec: &ScheduleSpec, session: &TaskSession,
    service: &EnhancedAIService, configuration: &ChatConfigurationResult, options: &SendMessageOptions,
) -> Result<Option<String>, String> {
    let saved = session.current()?;
    if saved.external.cancelled { return Ok(None); }
    let config = connection.resolve(&service.tool_handler.getContext())?;
    let origin = moss::destination(&connection.id, &config).map_err(|_| CHANGED)?;
    let request = saved.external.request(&spec.instruction)?;
    let (mut invocation, pending) = moss::prepare(&connection.id, &config, request).map_err(|_| CHANGED)?;
    if !session.begin_step(&mut invocation.tool)? { return Ok(None); }
    let call = ToolCall::from(&invocation.tool);
    let operation = call.name.split_once(':').ok_or(CHANGED)?.1;
    let access = ToolAccessSpec { effect:ToolEffect::WRITE, boundary:ToolBoundary::None };
    session.update(|run| {
        run.progress.external.origin = Some(origin.clone());
        Ok(())
    })?;
    // A send or answer always requires the user's review, even on a node
    // with Full tool permissions. Ordinary tool permissions still apply.
    if operation == "send_message" && !session.request_approval(&call, &access, &format!("发送至 {origin}"))? {
        return Ok(None);
    }
    let batch = moss::scoped(&connection.id, &connection.version, operation,
        ToolExecutionManager::scope_background(Arc::new(session.clone()),
            ToolExecutionManager::executeInvocationsWithPolicy(
                &[invocation], &service.tool_handler, Some(configuration.profile.name.clone()),
                options.chatId.clone(), Some(configuration.profile.id.clone()),
                options.workspacePath.clone(), options.workspaceFolders.clone(),
                configuration.extensionOwner.clone(), configuration.executionData.clone(),
                ToolExecutionPolicy::Unattended,
            )
        )
    ).await;
    let admitted = session.current()?;
    if admitted.waiting() { return Ok(None); }
    if !admitted.dispatched() {
        return Err("外部 Agent 工具未通过执行检查，未派发。".into());
    }
    let receipt = pending.confirm(batch.as_ref().ok());
    session.update(|run| {
        run.completedSteps += 1;
        run.progress.clear_external_call();
        Ok(observe(&mut run.progress, receipt, operation == "cancel_task"))
    })?
}
