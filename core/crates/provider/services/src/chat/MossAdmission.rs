//! Foreground dispatch checks are performed over the entire model batch,
//! before any tool starts. Durable idempotency belongs to the task owner.
use super::*;
use operit_tools::tools::ToolResultDataClasses::stringResultData;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MossDispatchIdentity {
    pub call_id: String,
    pub user_timestamp: Option<i64>,
    pub turn_id: Option<String>,
    pub kind: String,
    pub task_id: String,
    /// A validated tab from this turn, never a model-provided window handle.
    pub browser: Option<Value>,
}

tokio::task_local! {
    static DISPATCH: MossDispatchIdentity;
}

tokio::task_local! {
    static MODEL: ProviderFunctionModelBinding;
}

/// Native metadata for the initiating schedule service. Not a credential.
/// Match both kind and task_id before using it to identify a submission.
pub fn current_moss_dispatch() -> Option<MossDispatchIdentity> {
    DISPATCH.try_with(Clone::clone).ok()
}

pub fn current_moss_model() -> Option<ProviderFunctionModelBinding> {
    MODEL.try_with(Clone::clone).ok()
}

pub(super) async fn scope<T>(
    identity: Option<MossDispatchIdentity>, model: &ProviderFunctionModelBinding,
    work: impl std::future::Future<Output = T>,
) -> T {
    MODEL.scope(model.clone(), async move {
        match identity {
            Some(identity) => DISPATCH.scope(identity, work).await,
            None => work.await,
        }
    }).await
}

pub(super) fn schedule_command(invocation: &ToolInvocation) -> Option<Value> {
    if invocation.tool.name != MOSS_SCHEDULE_TOOL_NAME { return None; }
    let command = invocation.tool.parameters.iter().find(|arg| arg.name == "command")?;
    serde_json::from_str(&command.value).ok()
}

const MULTIPLE: &str = "本批工具均未执行。一次用户请求只能提交一个 ASK、后台任务或计划。请把所有目标合并为一个 plan，按依赖安排步骤。只提交一次，其他操作请另批执行。";
const SUBMITTED: &str = "本批工具均未执行。本轮已经提交过新建请求，禁止再次提交 ASK、run_now 或 plan。仅继续独立的前台操作或回答，不要等待或轮询。未收到确切回执不能宣称已受理。";

pub(super) fn reserve(submitted: &AtomicBool) -> Result<(), &'static str> {
    submitted.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map(|_| ()).map_err(|_| SUBMITTED)
}

/// Do not infer new work from user prose, package parameters, list results,
/// revisions or task-control operations. The actual executor validates fields.
pub(super) fn preflight(
    invocations: &[ToolInvocation], submitted: &AtomicBool, user_timestamp: Option<i64>, turn_id: Option<&str>,
) -> Result<Option<MossDispatchIdentity>, &'static str> {
    let mut creation = None;
    for call in invocations {
        let Some(value) = schedule_command(call) else { continue; };
        match value["kind"].as_str() {
            Some("append_current") if invocations.len() != 1 => {
                return Err("本批工具均未执行。请单独向原任务追加要求，不要同时新建任务或执行工具。");
            }
            Some("run_now" | "plan" | "ask") => {
                if creation.is_some() { return Err(MULTIPLE); }
                creation = Some((call, value));
            }
            _ => {}
        }
    }
    let Some((call, command)) = creation else { return Ok(None); };
    if command["kind"] == "ask" && invocations.len() != 1 {
        return Err("请单独提交 ASK，等待用户回答后再继续操作。");
    }
    // Parallel calls cannot transfer each other's native execution receipts.
    if invocations.iter().any(|item| operit_tools::moss_execution::terminal_tool(&item.tool.name)) {
        return Err("本批工具均未执行。请把终端操作交给后台任务，或等当前操作返回回执后再单独派单。");
    }
    let Some(id) = command["id"].as_str().filter(|id| !id.trim().is_empty()) else {
        return Err("本批工具均未执行。请为本轮唯一的 ASK、run_now 或 plan 提供非空任务 ID，重试时保持 ID 不变。");
    };
    // The same logical turn can span several guided physical sends.
    // Claim the only slot before starting any member of this batch.
    reserve(submitted)?;
    Ok(Some(MossDispatchIdentity {
        call_id: call.callId.clone(), user_timestamp, turn_id: turn_id.map(str::to_owned), browser: None,
        kind: command["kind"].as_str().expect("creation command").to_owned(), task_id: id.to_owned(),
    }))
}

/// Only the actual executor can release a failed attempt. A synthetic
/// rejection for a later batch must never clear another call's reservation.
pub(super) fn settled(
    identity: &MossDispatchIdentity, submitted: &AtomicBool, results: &[ToolResult], parts: &[MessagePart],
) {
    let failed = results.iter().zip(parts).any(|(result, part)| {
        part.kind == MessagePartKind::ToolResult && !part.incomplete
            && part.toolCallId.as_deref() == Some(identity.call_id.as_str())
            && result.toolName == MOSS_SCHEDULE_TOOL_NAME && !result.success
    });
    if failed { submitted.store(false, Ordering::Release); }
}

/// Preserve a complete error result for *every* call, including independent
/// tools we deliberately did not start. A provider must see no dangling IDs.
pub(super) fn rejected_batch(invocations: &[ToolInvocation], error: &str) -> ToolResultContinuation {
    let (results, parts) = invocations.iter().map(|invocation| {
        let result = ToolResult {
            toolName: resolveToolDisplayName(&invocation.tool), success: false,
            result: stringResultData(""), error: Some(error.to_owned()),
        };
        let part = ConversationMarkupManager::toolResultPart(invocation.callId.clone(), &result, &result, None);
        (result, part)
    }).unzip();
    ToolResultContinuation { results, parts }
}

pub(super) fn feedback(batch: &[MessagePart], results: &[ToolResult], english: bool) -> Option<String> {
    let calls = batch.iter().filter(|part| part.kind == MessagePartKind::ToolCall);
    let mut replies = Vec::new();
    for (call, result) in calls.zip(results) {
        if call.toolName.as_deref() != Some(MOSS_SCHEDULE_TOOL_NAME) { continue; }
        if let Some(text) = moss_task_feedback::dispatch_receipt(
            std::slice::from_ref(call), std::slice::from_ref(result), english,
        ) {
            replies.push(text);
        }
    }
    if !replies.is_empty() {
        let failed = results.iter().filter(|item| !item.success).count();
        if failed > 0 {
            replies.push(if english {
                format!("{failed} other operations in this batch failed. Check their tool results.")
            } else {
                format!("同批另有 {failed} 项操作失败，详情见工具结果。")
            });
        }
        return Some(replies.join("\n\n"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_tools::ToolExecutionManager::ToolParameter;

    fn job(call_id: &str, kind: &str) -> ToolInvocation {
        let command = json!({"kind":kind,"id":"request","ackOnly":false});
        ToolInvocation {
            callId: call_id.into(), partId: format!("part-{call_id}"),
            tool: RuntimeAITool {
                name: MOSS_SCHEDULE_TOOL_NAME.into(),
                parameters: vec![ToolParameter { name:"command".into(), value:command.to_string() }],
            },
        }
    }

    #[test]
    fn ask_requires_its_own_batch_and_claims_the_turn_once() {
        let gate = AtomicBool::new(false);
        assert!(preflight(&[job("ask", "ask"), job("list", "list")], &gate, Some(5), Some("t")).is_err());
        let first = preflight(&[job("ask", "ask")], &gate, Some(5), Some("t")).unwrap().unwrap();
        assert_eq!(first.kind, "ask");
        assert!(preflight(&[job("again", "run_now")], &gate, Some(5), Some("t")).is_err());
    }

    #[test]
    fn new_tasks_are_mutually_exclusive_before_any_member_of_a_batch_runs() {
        for (a,b) in [("plan","run_now"), ("run_now","plan"), ("plan","plan"), ("run_now","run_now")] {
            let gate = AtomicBool::new(false);
            let mut write = job("write", "run_now");
            write.tool.name = "write_file".into();
            let calls = vec![write, job("a",a), job("b",b)];
            let error = preflight(&calls, &gate, Some(42), None).unwrap_err();
            assert!(error.contains("plan"));
            assert!(!gate.load(Ordering::Acquire));
            let rejected = rejected_batch(&calls, error);
            assert_eq!(rejected.results.len(), 3);
            assert!(rejected.results.iter().all(|result| !result.success));
            assert_eq!(rejected.parts.len(), 3);
            for (part, call) in rejected.parts.iter().zip(&calls) {
                assert_eq!(part.toolCallId.as_ref(), Some(&call.callId));
                assert_eq!(part.attributes["status"], "error");
                assert!(part.content.contains("plan"));
            }
        }
    }

    #[test]
    fn mixed_handoffs_do_not_run_tools_or_spend_the_dispatch_slot() {
        for kind in ["run_now", "plan"] {
            for separate in [MOSS_SCHEDULE_TOOL_NAME, "execute_in_terminal_session", "get_terminal_session_screen"] {
                let mut other = job("other", "append_current");
                other.tool.name = separate.into();
                let gate = AtomicBool::new(false);
                let mut calls = [job("new", kind), other];
                for _ in 0..2 {
                    assert!(preflight(&calls, &gate, None, None).is_err());
                    assert!(!gate.load(Ordering::Acquire));
                    calls.reverse();
                }
                assert!(preflight(&[job("new", kind)], &gate, None, None).unwrap().is_some());
            }
        }
    }

    #[test]
    fn a_compound_request_retains_its_slot_across_tool_rounds() {
        let gate = AtomicBool::new(false);
        let calls = [job("read", "list"), job("create","run_now")];
        let identity = preflight(&calls, &gate, Some(77), Some("turn")).unwrap().unwrap();
        assert_eq!(identity.call_id, "create");
        assert_eq!(identity.user_timestamp, Some(77));
        assert_eq!(identity.turn_id.as_deref(), Some("turn"));
        let mut result = ToolResult {
            toolName:MOSS_SCHEDULE_TOOL_NAME.into(), success:true,
            result:stringResultData("ok"), error:None,
        };
        let mut part = ConversationMarkupManager::toolResultPart("create".into(), &result, &result, None);
        settled(&identity, &gate, std::slice::from_ref(&result), std::slice::from_ref(&part));
        assert_eq!(preflight(&[job("second", "plan")], &gate, Some(77), Some("turn")), Err(SUBMITTED));
        assert!(preflight(&[job("second","run_now")], &gate, Some(77), Some("turn")).is_err());
        assert_eq!(preflight(&[job("edit","append")], &gate, Some(77), Some("turn")), Ok(None));
        let retry = AtomicBool::new(true);
        result.success = false;
        part.toolCallId = Some("unrelated".into());
        settled(&identity, &retry, std::slice::from_ref(&result), std::slice::from_ref(&part));
        assert!(retry.load(Ordering::Acquire));
        part.toolCallId = Some("create".into());
        settled(&identity, &retry, &[result], &[part]);
        assert!(preflight(&[job("retry","run_now")], &retry, Some(77), Some("turn")).is_ok());
    }

    #[tokio::test]
    async fn concurrent_turns_never_share_native_dispatch_identity() {
        async fn run(id: &str, at: i64) -> MossDispatchIdentity {
            let gate = AtomicBool::new(false);
            let intent = preflight(&[job(id, "plan")], &gate, Some(at), None).unwrap();
            let model = ProviderFunctionModelBinding { providerId: id.into(), modelId: at.to_string() };
            scope(intent, &model, async {
                tokio::task::yield_now().await;
                assert_eq!(current_moss_model().unwrap().providerId, id);
                current_moss_dispatch().unwrap()
            }).await
        }
        let (a,b) = tokio::join!(run("a",1), run("b",2));
        assert_eq!((a.call_id.as_str(), a.user_timestamp), ("a",Some(1)));
        assert_eq!((b.call_id.as_str(), b.user_timestamp), ("b",Some(2)));
        assert!(current_moss_dispatch().is_none());
    }
}
