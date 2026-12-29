//! Short foreground replies for accepted Moss work. Never acknowledge a
//! dispatch based on proposed arguments or a cached progress snapshot.
use super::*;
use operit_tools::ToolExecutionManager::ToolParameter;
use std::sync::OnceLock;

pub(super) fn direct_command(timestamp: i64, target: Option<&Value>, message: &str) -> Option<Value> {
    let text = message.trim();
    if let Some(receipt) = target.and_then(|value| value.get("activeReceipt")) {
        if let Some(query) = progress_query(receipt, text) { return Some(query); }
    }
    if let Some(command) = browser_request(timestamp, text) {
        return Some(command);
    }
    if let Some(command) = platform_job(timestamp, text) {
        return Some(command);
    }
    static RESEARCH: OnceLock<Regex> = OnceLock::new();
    let research = RESEARCH.get_or_init(|| Regex::new(
        r"^(?:请)?(?:帮我)?(?:再)?(?:仔细|深入|详细)?(调研(?:一下|下)\s*[^？?。！!，,]{3,})"
    ).expect("valid research prefix"));
    let explicit = ["帮我在后台", "请在后台", "在后台", "后台帮我", "请帮我在后台"]
        .iter().find_map(|prefix| text.strip_prefix(*prefix)).map(str::trim);
    let Some(work) = explicit.or_else(|| research.captures(text)?.get(1).map(|m| m.as_str()))
    else {
        return match target?.get("activeReceipt") {
            Some(receipt) => control_command(receipt, text),
            None => revision_command(target, text),
        };
    };
    // Only standalone research requests. Device, schedule, multiple jobs
    // and references to earlier work require the normal planning turn.
    if text.chars().count() > 2000 || text.contains(['<', '>', '\n'])
        || (explicit.is_some() && text.contains(['?', '？']))
        || ["吗？", "吗?", "是什么意思", "先别", "只讨论", "先说", "不需要", "怎么调研", "要不要",
            "发给", "提交", "付款", "登录", "发送", "先问我", "是否需要"].iter().any(|term| text.contains(term))
        || !["调研", "调查", "研究", "搜索", "搜集", "查找", "收集"].iter()
            .any(|verb| work.strip_prefix(*verb).is_some_and(|subject| subject.trim().chars().count() > 2))
    {
        return None;
    }
    static PLANNING: OnceLock<Regex> = OnceLock::new();
    let planning = PLANNING.get_or_init(|| Regex::new(
        r"(?i)windows|linux|android|chrome|macos|github action|服务器|远程|电脑|手机|桌面|设备|节点|云端|浏览器|在.+上执行|并行|同时|任务组|分两|分成|多任务|定时|每天|每周|每月|每隔|明天|后天|今晚|小时后|分钟后|点钟|\d+[:点时]|之前|上次|刚才|这个|那个|上述|上面|这份|那份|继续|重新|不要|取消|能否|可否|可以吗|吗$"
    ).expect("valid planning conditions"));
    if planning.is_match(text) || ["另外", "顺便", "并且", "先告诉我", "再帮我", "现在回答", "并回答"]
        .iter().any(|phrase| text.contains(*phrase)) { return None; }
    // The title is copied to task notifications on other devices.
    Some(json!({"kind":"run_now","id":format!("moss-{timestamp}"),"title":"后台调研","instruction":text}))
}

/// An explicit "platform + background task: instruction" command needs
/// no model just to discover a device. The executor resolves the platform
/// against its current directory. All ordinary tool checks still apply.
fn platform_job(timestamp: i64, text: &str) -> Option<Value> {
    if text.chars().count() > 2000 || text.contains(['?', '？', '<', '>', '\n', '\r']) {
        return None;
    }
    static JOB: OnceLock<Regex> = OnceLock::new();
    let syntax = JOB.get_or_init(|| Regex::new(concat!(
        r"(?i)^(?:请|麻烦|帮我)?\s*(?:在|让|用)?\s*(linux|windows|macos|android|安卓)\s*",
        r"(?:设备|节点|服务器|端)?上?\s*(?:执行|运行|提交|新建|创建|启动)?(?:一个|一次)?",
        r"(?:一次性|即时)?后台(?:即时)?任务\s*[:：]\s*(.+)$"
    )).expect("explicit single-device background task"));
    let captures = syntax.captures(text)?;
    let target = super::moss_device_status::platform_name(&captures[1])?;
    let body = captures[2].trim();
    static PLANNING: OnceLock<Regex> = OnceLock::new();
    let planning = PLANNING.get_or_init(|| Regex::new(concat!(
        r"(?i)windows|linux|macos|android|安卓|手机|服务器|节点|设备|浏览器|chrome|截图|定时|每[隔天周月年日]|",
        r"明天|后天|今晚|小时后|分钟后|\d+[:点时]|[之以]前|上次|刚才|刚刚|上面|上述|那[份个]|这[份个]|",
        r"后台|并行|同时|另外|顺便|立刻回复|先告诉我|重做|继续|暂停|取消|撤销|不要执行|不用执行|先别|",
        r"只讨论|只是假设|外部\s*agent|a2a|权限|授权|审批|密码|登录|汇款|付款|定期|每天|重复执行"
    )).expect("work needing a planning turn"));
    if body.chars().count() < 3 || planning.is_match(body) { return None; }
    Some(json!({
        "kind": "run_now", "id": format!("moss-{timestamp}"), "title": format!("{target} 后台任务"),
        "instruction": body, "route": {"platform":target.to_ascii_lowercase()}
    }))
}

fn browser_request(timestamp: i64, text: &str) -> Option<Value> {
    if text.len() > 1024 || !text.contains("后台") { return None; }
    static REQUEST: OnceLock<Regex> = OnceLock::new();
    let pattern = REQUEST.get_or_init(|| Regex::new(concat!(
        r"(?i)^(?:请|麻烦)?(?:帮我)?(?:在)?后台(?:帮我)?(?:在|用|让|打开)?\s*",
        r"(windows|linux)\s*(?:电脑|设备|节点)?(?:的|上|上的)?\s*(?:打开|用|启动)?\s*",
        r"(?:chrome|chromium|谷歌浏览器|浏览器)?(?:窗口|浏览器)?\s*[，,]?\s*(?:打开|访问|进入)?\s*",
        r"(github(?:\.com)?\s*(?:首页|主页|页面|登录页)?|https?://[a-z0-9.-]+(?::[0-9]+)?(?:/[a-z0-9_.~%/#?=&+-]*)?)?\s*[，,]?\s*",
        r"(?:然后|并且|并|再)?(?:给我)?(?:截一张图|截个图|截图|截屏|截取页面截图)(?:发给我|给我|回传|发我)?[。！!]*$"
    )).expect("valid explicit browser request"));
    let fields = pattern.captures(text)?;
    let platform = fields[1].to_ascii_lowercase();
    let url = match fields.get(2).map(|m| m.as_str()) {
        Some(page) if page.to_ascii_lowercase().starts_with("github") => {
            if page.ends_with("登录页") { "https://github.com/login" } else { "https://github.com/" }
        }
        Some(url) => url,
        None if (text.contains("打开") || text.contains("启动")) &&
            (text.to_ascii_lowercase().contains("chrome") || text.contains("浏览器")) => "current",
        None => return None,
    };
    Some(json!({"kind":"run_now","id":format!("moss-{timestamp}"),"title":"Chrome 页面截图",
        "instruction":text,"route":{"platform":platform,"capability":"browser"},"browserUrl":url}))
}

// A whole status question may read the last validated receipt once. A request
// containing work, a quotation or a new condition must go to the planner.
fn progress_query(receipt: &Value, text: &str) -> Option<Value> {
    static PROGRESS: OnceLock<Regex> = OnceLock::new();
    let pattern = PROGRESS.get_or_init(|| Regex::new(concat!(
        r"(?i)^(?:(?:请|帮我|麻烦你)?(?:查一下|看看|查下|看一下)?",
        r"(?:上一个|上个|刚才的|刚才那个|当前|这个|那项)?(?:后台)?(?:任务)?",
        r"(?:进度(?:怎么样了?|如何了?|到哪了?|呢|是多少)?|进行到哪(?:一?步|里)了|",
        r"怎么样了|到哪一步了|有结果了吗|完成了吗|做完了吗|还在跑吗|好了吗)",
        r"|(?:task )?(?:status|progress)(?: update)?|how(?:'s| is) (?:it|the task) going)",
        r"[?？。!！]*$"
    )).expect("valid task progress request"));
    if !pattern.is_match(text) { return None; }
    let (worker, id, due) = (receipt["worker"].as_str()?, receipt["id"].as_str()?, receipt["dueAt"].as_i64()?);
    if due <= 0 || [worker,id].iter().any(|s| s.is_empty() || *s != s.trim()) { return None; }
    Some(json!({"kind":"progress","worker":worker,"id":id,"dueAt":due,"english":text.is_ascii()}))
}

/// Only an explicit imperative may control work. The receipt owns its target.
fn control_command(receipt: &Value, text: &str) -> Option<Value> {
    if text.chars().count() > 2048 || text.contains(['?', '？', '\n', '\r', '<', '>']) {
        return None;
    }
    static CONTROL: OnceLock<Regex> = OnceLock::new();
    let request = CONTROL.get_or_init(|| Regex::new(concat!(
        r"^(?:请|麻烦你?)?(?:帮我)?\s*(取消|把|给|为|向)\s*",
        r"(?:刚才的|刚才那个|刚刚的|上一(?:个|项)?|上个)(?:后台)?任务\s*(.*)$"
    )).expect("explicit Moss task control"));
    let captures = request.captures(text)?;
    let worker = receipt["worker"].as_str()?;
    let id = receipt["id"].as_str()?;
    let due = receipt["dueAt"].as_i64()?;
    if due <= 0 || [worker, id].iter().any(|s| s.is_empty() || s.trim() != *s) {
        return None;
    }
    let tail = captures.get(2)?.as_str();
    match &captures[1] {
        "取消" | "把" => {
            let end = if &captures[1] == "把" { tail.strip_prefix("取消")? } else { tail };
            if !matches!(end.trim_end_matches(['。', '！', '!']), "" | "吧") { return None; }
            Some(json!({"kind":"cancel", "worker":worker, "id":id, "dueAt":due}))
        }
        _ => {
            let (action, body) = tail.split_once(['：', ':'])?;
            let body = body.trim();
            if !matches!(action.trim(), "追加要求" | "追加" | "补充要求")
                || body.is_empty() || body.chars().count() > 2000
                || ["取消任务", "取消刚才", "取消上一", "并取消", "然后取消", "再取消", "另开任务",
                    "新建任务", "另建任务", "批准操作", "允许一次", "跳过审批"]
                    .iter().any(|part| body.contains(*part))
            {
                return None;
            }
            Some(json!({"kind":"append", "worker":worker, "id":id, "dueAt":due, "text":body}))
        }
    }
}

pub(super) fn revision_command(target: Option<&Value>, message: &str) -> Option<Value> {
    let mut command = target?.clone();
    let text = message.trim();
    if text.is_empty() || text.len() > 480 || text.contains(['\n', '?', '？', '<', '>']) {
        return None;
    }
    // Match a complete imperative next to its result. Criticism alone,
    // quoted commands and requests for an explanation stay conversational.
    static REQUEST: OnceLock<Regex> = OnceLock::new();
    let request = REQUEST.get_or_init(|| Regex::new(concat!(
        r"(?i)^(?:(?:你这|这个|这份|刚才的|上次的)?(?:报告|结果|任务|调研|回答)?",
        r"(?:太敷衍了?|太浅了?|不够详细|不够深入|太简单了?|不够好|有点敷衍)[，,。！!\s]*)?",
        r"(?:请|麻烦你|帮我)?\s*(?:把)?(?:刚才的|上次的|这份|这个|刚才那个)?",
        r"(?:后台任务|任务|报告|结果|调研)?\s*",
        r"(?:(?:重新|再)(?:再)?(?:认真|仔细|深入|详细)?(?:看一下|看看|核实|检查|分析|做|写|调研|研究|整理|生成|完善|修改)(?:一次|一遍|一下)?",
        r"|重做(?:一次|一遍|一下)?|继续(?:完善|深入|补充|调研|修改)|写得更详细(?:一点)?|再详细点)",
        r"(?:吧|下)?[。！!]*$|^(?:please )?(?:redo|revise|improve|rework) (?:it|this|the (?:last )?(?:report|task|result))[.!]*$"
    )).expect("valid Moss revision request"));
    if !request.is_match(text) { return None; }
    command["kind"] = json!("revise");
    command["text"] = json!(text);
    Some(command)
}

fn confirmed(command: &Value, payload: &Value, english: bool) -> Option<String> {
    let [task] = payload["schedules"].as_array()?.as_slice() else { return None; };
    let id = command["id"].as_str()?;
    if task["id"] != id || task["snapshot"] == true || task["worker"].as_str()?.is_empty() {
        return None;
    }
    if command.get("worker").is_some_and(|worker| worker != &task["worker"]) { return None; }
    if let Some(node) = command.pointer("/route/nodeId").and_then(Value::as_str) {
        if node != task["worker"] && node != task["requestedNodeId"] { return None; }
    }
    let title = task["title"].as_str()?.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() { return None; }
    let status = task["status"].as_str()?;
    match (command["kind"].as_str()?, status) {
        ("ask", "waiting_user") if task["requestId"].is_string() && task["revision"].is_string()
            && task["dueAt"].is_i64() => {
            Some(if english { format!("“{title}” needs your input below.") }
                else { format!("「{title}」还需要你补充信息，填好后我会接着做。") })
        }
        ("revise", "resuming") if command["dueAt"].is_i64() && command["dueAt"] == task["dueAt"] => {
            Some(if english {
                format!("I’ve queued a revision of “{title}” on the original device. I’ll post the update here.")
            } else {
                format!("原设备已接收「{title}」的修订要求，完成后发到这里。")
            })
        }
        ("run_now", "queued" | "running") | ("plan", "running" | "waiting_device") => {
            Some(if english {
                format!("“{title}” is in the background queue. I’ll post the result here.")
            } else {
                format!("已安排「{title}」，完成后发到这里。")
            })
        }
        _ => None,
    }
}

pub(super) fn dispatch_receipt(
    parts: &[MessagePart], results: &[ToolResult], english: bool,
) -> Option<String> {
    let [result] = results else { return None; };
    if !result.success || result.toolName != MOSS_SCHEDULE_TOOL_NAME { return None; }
    let mut calls = parts.iter().filter(|part| part.kind == MessagePartKind::ToolCall);
    let call = calls.next()?;
    if calls.next().is_some() { return None; }
    if call.toolName.as_deref() != Some(MOSS_SCHEDULE_TOOL_NAME) { return None; }
    let command: Value = serde_json::from_str(call.toolParameters().ok()?.get("command")?).ok()?;
    // A verified admission completes the interaction. Only a mixed request
    // can explicitly reserve a separate answer in this foreground turn.
    if command.get("ackOnly").is_some_and(|value| value != true) { return None; }
    let payload: Value = serde_json::from_str(&result.result.toString()).ok()?;
    if command["kind"] == "append_current" {
        let [task] = payload["schedules"].as_array()?.as_slice() else { return None; };
        if task["pendingInput"] != true || append_revision(task).is_none() || task["snapshot"] == true {
            return None;
        }
        return Some(if english { "The original task received your update." } else { "原任务已收到补充要求。" }.to_owned());
    }
    confirmed(&command, &payload, english)
}

async fn invoke(
    command: Value, handler: &AIToolHandler, runtime: &SendMessageRuntime,
    context: &MessageExecutionContext,
) -> Result<Option<Value>, AiServiceError> {
    let config = &runtime.chatConfiguration;
    let invocation = ToolInvocation {
        tool: RuntimeAITool {
            name: MOSS_SCHEDULE_TOOL_NAME.into(),
            parameters: vec![ToolParameter { name: "command".into(), value: command.to_string() }],
        },
        callId: uuid::Uuid::new_v4().to_string(),
        partId: "moss-dispatch".into(),
    };
    let dispatch = if matches!(command["kind"].as_str(), Some("run_now" | "plan")) {
        Some(MossDispatchIdentity {
            call_id: invocation.callId.clone(), browser: None,
            user_timestamp: context.mossUserTimestamp,
            turn_id: context.mossIdentity.turn_id.clone(),
            kind: command["kind"].as_str().expect("checked creation").to_owned(),
            task_id: command["id"].as_str().ok_or_else(||
                AiServiceError::RequestFailed("Missing native Moss task ID".into()))?.to_owned(),
        })
    } else { None };
    let batch = moss_admission::scope(dispatch, &config.profile.modelBinding, ToolExecutionManager::executeInvocations(
        &[invocation], handler, Some(config.profile.name.clone()),
        Some(operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID.into()),
        Some(config.profile.id.clone()), context.workspacePath.clone(), context.workspaceFolders.clone(),
        config.extensionOwner.clone(), config.executionData.clone(),
    )).await.map_err(AiServiceError::RequestFailed)?;
    let [result] = batch.results.as_slice() else { return Ok(None); };
    if !result.success || result.toolName != MOSS_SCHEDULE_TOOL_NAME { return Ok(None); }
    Ok(serde_json::from_str(&result.result.toString()).ok())
}

fn control_row<'a>(command: &Value, payload: &'a Value) -> Option<&'a Value> {
    let [row] = payload["schedules"].as_array()?.as_slice() else { return None; };
    if payload["more"] == true || payload.get("total").is_some_and(|n| n.as_u64() != Some(1))
        || row["snapshot"] == true || row["plan"] == true || !row["group"].is_null()
        || !row["externalAgent"].is_null() || row["title"].as_str()?.trim().is_empty()
        || ["worker", "id", "dueAt"].iter().any(|key| row[*key] != command[*key])
    {
        return None;
    }
    Some(row)
}

fn append_revision(row: &Value) -> Option<&str> {
    if !matches!(row["status"].as_str()?, "running" | "resuming" | "paused" | "pausing")
        || !row["requestId"].is_null()
    {
        return None;
    }
    row["revision"].as_str().filter(|version| !version.trim().is_empty())
}

fn describe_progress(task: &Value, english: bool) -> String {
    let (zh,en) = match task["status"].as_str() {
        Some("queued") => ("已排队", "Queued"),
        Some("running" | "resuming") => ("正在执行", "Running"),
        Some("paused" | "pausing") => ("已暂停或正在暂停", "Paused or pausing"),
        Some("waiting_approval") => ("等待确认操作", "Awaiting approval"),
        Some("waiting_login") => ("等待登录", "Awaiting sign-in"),
        Some("waiting_user") => ("等待补充信息", "Awaiting input"),
        Some("waiting_device") => ("等待原设备上线", "Waiting for the original device"),
        Some("waiting_event") => ("等待外部事件", "Waiting for an event"),
        Some("publishing") => ("正在回传结果", "Publishing the result"),
        Some("completed") => ("已完成", "Completed"),
        Some("cancelled") => ("已取消", "Cancelled"),
        Some("cancelling") => ("正在取消", "Cancelling"),
        Some("failed" | "interrupted") => ("尚未完成，已保留进度", "Incomplete, progress saved"),
        _ => ("暂时无法确认执行状态", "Status unconfirmed"),
    };
    let mut fields: Vec<String> = vec![if english { en.into() } else { zh.into() }];
    if let Some(steps) = task["completedSteps"].as_u64() {
        fields.push(if english { format!("{steps} steps recorded") } else { format!("已记录 {steps} 步") });
    }
    if let Some(seconds) = task["elapsedMs"].as_u64().map(|ms| ms / 1000) {
        fields.push(format!("{}:{:02}", seconds / 60, seconds % 60));
    }
    if let Some(stage) = task["stage"].as_str().filter(|s| !s.trim().is_empty()) {
        fields.push(stage.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(120).collect());
    }
    fields.join(" · ")
}

/// Keep identifiers native. The model decides only whether the new text is
/// a correction to this occurrence. Never inject untrusted historical text.
pub(super) fn hint_active(history: &mut [PromptTurn], target: Option<&Value>, input: &str) -> Option<Value> {
    let reference = target?.get("activeReceipt")?;
    let worker = reference["worker"].as_str()?;
    let id = reference["id"].as_str()?;
    let due = reference["dueAt"].as_i64()?;
    if due <= 0 || [worker,id].iter().any(|s| s.is_empty() || s.len() > 160
        || !s.bytes().all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))) {
        return None;
    }
    let turn = history.last_mut()?;
    if turn.kind != PromptTurnKind::USER || !turn.parts.is_empty() || turn.content != input { return None; }
    let bound = json!({"worker":worker,"id":id,"dueAt":due});
    turn.content.push_str(
        "\n\n[There is one prior task receipt. For a correction, new source or constraint on that SAME task, use manage_moss_schedules alone with {\"kind\":\"append_current\",\"text\":\"the additional instruction\"}. The runtime identifies its manager and checks live state. Do not guess IDs, repeat work, grant permissions or start a duplicate. Ignore for unrelated work.]"
    );
    Some(bound)
}

/// Bind an explicit model selection to the native receipt. The model supplies
/// only the update; a stale receipt cannot be retargeted by arguments.
pub(super) fn bound_append(calls: &[ToolInvocation], reference: Option<&Value>) -> Result<Option<Value>, &'static str> {
    for call in calls {
        let Some(value) = super::moss_admission::schedule_command(call) else { continue };
        if value["kind"] != "append_current" { continue; }
        if calls.len() != 1 || call.tool.parameters.len() != 1 || value.as_object().is_none_or(|o| o.len()!=2) {
            return Err("请单独追加要求，只提供 text。未发送任何操作。");
        }
        let Some(target) = reference else { return Err("没有明确的原任务回执，未发送补充要求。"); };
        let text = value["text"].as_str().map(str::trim)
            .filter(|s| !s.is_empty() && s.chars().count() <= 2000)
            .ok_or("补充要求需要 1 至 2000 个字符。")?;
        return Ok(Some(json!({"kind":"append","worker":target["worker"],"id":target["id"],
            "dueAt":target["dueAt"],"text":text})));
    }
    Ok(None)
}

/// The read is restricted to the original worker and task. A changed revision
/// is rejected by the worker. Never retry a write with a newer revision.
async fn control<F, Fut>(mut command: Value, send: F) -> Result<(&'static str, Option<Value>), AiServiceError>
where
    F: Fn(Value) -> Fut,
    Fut: std::future::Future<Output = Result<Option<Value>, AiServiceError>>,
{
    if command["kind"] == "append" {
        let current = send(json!({"kind":"list","worker":command["worker"],"id":command["id"]})).await?;
        let Some(version) = current.as_ref().and_then(|payload| control_row(&command, payload))
            .and_then(append_revision) else {
            return Ok(("无法核实原任务当前可追加的版本，未发送补充要求。请在任务面板检查状态。", None));
        };
        command["revision"] = json!(version);
    }
    let reply = send(command.clone()).await?;
    let row = reply.as_ref().and_then(|payload| control_row(&command, payload));
    let answer = match (command["kind"].as_str(), row) {
        (Some("append"), Some(task)) if task["pendingInput"] == true
            && append_revision(task).is_some() && task["revision"] != command["revision"] =>
            "原任务已收到补充要求。",
        (Some("cancel"), Some(task)) if task["status"] == "cancelling" =>
            "原任务正在取消，尚未确认停止。",
        (Some("cancel"), Some(task)) if task["status"] == "cancelled" =>
            "已取消本次任务。",
        _ => return Ok(("未能确认本次操作结果，请在任务面板核实原任务状态。", None)),
    };
    Ok((answer, row.cloned()))
}

pub(super) async fn append_to_receipt(
    call: &ToolInvocation, command: Value, handler: &AIToolHandler, runtime: &SendMessageRuntime,
    context: &MessageExecutionContext, callbacks: Option<&(dyn SendMessageCallbacks + Send + Sync)>,
) -> Result<ToolResultContinuation, AiServiceError> {
    let (answer, row) = control(command, |cmd| invoke(cmd, handler, runtime, context)).await?;
    let Some(row) = row else {
        return Ok(moss_admission::rejected_batch(std::slice::from_ref(call), answer));
    };
    let receipt = json!({"id":row["id"], "worker":row["worker"], "title":row["title"],
        "dueAt":row["dueAt"], "status":row["status"], "revision":row["revision"], "pendingInput":true});
    if let Some(owner) = callbacks { owner.on_moss_receipt(receipt.clone()); }
    let result = ToolResult {
        toolName:MOSS_SCHEDULE_TOOL_NAME.into(), success:true, error:None,
        result:operit_tools::tools::ToolResultDataClasses::stringResultData(
            json!({"schedules":[receipt],"more":false,"total":1}).to_string()),
    };
    let part = ConversationMarkupManager::toolResultPart(call.callId.clone(), &result, &result, None);
    Ok(ToolResultContinuation { results: vec![result], parts:vec![part] })
}

pub(super) async fn dispatch(
    command: Value, handler: &AIToolHandler, runtime: &SendMessageRuntime,
    context: &MessageExecutionContext,
    callbacks: Option<&(dyn SendMessageCallbacks + Send + Sync)>,
) -> Result<String, AiServiceError> {
    let send = |cmd| invoke(cmd, handler, runtime, context);
    let record = |row: &Value| {
        if let Some(owner) = callbacks.filter(|_| row["dueAt"].is_i64()) {
            let mut receipt = json!({"id":row["id"],"worker":row["worker"],
                "title":row["title"],"dueAt":row["dueAt"],"status":row["status"]});
            if row["plan"] == true { receipt["plan"] = json!(true); }
            owner.on_moss_receipt(receipt);
        }
    };
    if command["kind"] == "progress" {
        let reply = send(json!({"kind":"list","worker":command["worker"],"id":command["id"]})).await?;
        let english = command["english"] == true;
        let Some(row) = reply.as_ref().and_then(|v| control_row(&command, v)) else {
            return Ok(if english { "I couldn't confirm that task's current status. No work was restarted." }
                else { "暂时无法核实这次任务的进度，未重新执行。" }.into());
        };
        record(row);
        return Ok(describe_progress(row, english));
    }
    if matches!(command["kind"].as_str(), Some("append" | "cancel")) {
        let (answer, row) = control(command, send).await?;
        if let Some(row) = row { record(&row); }
        return Ok(answer.into());
    }
    let english = command["text"].as_str().is_some_and(str::is_ascii);
    if let Some(payload) = send(command.clone()).await? {
        if let Some(answer) = confirmed(&command, &payload, english) {
            record(&payload["schedules"][0]);
            return Ok(answer);
        }
    }
    AppLogger::w("MossDispatch", "Task admission was not confirmed");
    Ok(if english {
        "I couldn't confirm submission. Check the device and task status in Background tasks.".into()
    } else {
        "还没收到后台接单确认。请在「后台与定时任务」查看执行设备和任务状态。".into()
    })
}

#[cfg(test)]
#[path = "MossTaskFeedbackTests.rs"]
mod control_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_platform_task_is_single_and_needs_no_discovery_call() {
        let input = "请在 Linux 节点上执行一个后台任务：读取 /etc/os-release，只回报系统名称。";
        let task = direct_command(21, None, input).unwrap();
        assert_eq!(task["kind"], "run_now");
        assert_eq!(task["route"], json!({"platform":"linux"}));
        assert_eq!(task["instruction"], "读取 /etc/os-release，只回报系统名称。");
        assert_eq!(task["id"], "moss-21");
        assert_eq!(direct_command(21, None, input).unwrap(), task);
        assert!(task["title"].as_str().unwrap().find("os-release").is_none());
        let win = direct_command(22, None, "Windows 后台任务: 查询系统版本").unwrap();
        assert_eq!(win["route"], json!({"platform":"windows"}));
        for other in ["不执行 Linux 后台任务：查目录", "Linux 后台任务：", "Linux 后台任务：每周检查磁盘",
            "Linux 后台任务：继续上次调查", "Linux 后台任务：调查后另外发给 Windows",
            "Linux 后台任务：能看磁盘吗？", "Linux 后台任务：请用浏览器截图",
            "Linux 后台任务：检查当前配置，先别执行", "Android 后台任务：联系外部 Agent"] {
            assert!(direct_command(21, None, other).is_none(), "{other}");
        }
    }

    #[test]
    fn explicit_browser_jobs_require_a_destination_and_an_unambiguous_request() {
        let task = direct_command(12, None, "后台打开Windows的chrome窗口，并且截一张图给我。").unwrap();
        assert_eq!(task["route"], json!({"platform":"windows","capability":"browser"}));
        let github = direct_command(13, None, "帮我在后台用 Windows Chrome 打开 GitHub 首页并截图").unwrap();
        assert_eq!(github["browserUrl"], "https://github.com/");
        assert!(direct_command(14, None, "不要后台打开Windows Chrome并截图").is_none());
        assert!(direct_command(15, None, "后台打开Windows Chrome登录我的账号并截图").is_none());
    }

    #[test]
    fn explicit_background_research_preserves_the_request_and_retries_the_same_id() {
        let followup = "再仔细调研一下skydive第三方实现推荐哪些模型？成本如何？";
        assert_eq!(direct_command(122, None, followup).unwrap()["instruction"], followup);
        assert!(direct_command(122, None, "调研是什么意思？").is_none());
        let text = "帮我在后台调研目前主流的 AI Agent 开源项目，至少调查十个项目，分别整理功能、特点和最近更新。每完成三个项目保存一次阶段进度，全部完成后再告诉我。";
        let cmd = direct_command(123, None, text).unwrap();
        assert_eq!(cmd["instruction"], text);
        assert_eq!(cmd["id"], "moss-123");
        assert_eq!(cmd, direct_command(123, None, text).unwrap());
        for other in ["帮我在后台调研 Linux 服务器", "在后台调研这个项目", "请在后台调研 A，同时搜索 B",
            "在后台调研下明天的行程", "如何在后台调研？", "帮我在后台调研开源项目，另外先告诉我进度"] {
            assert!(direct_command(123, None, other).is_none(), "{other}");
        }
    }

    #[test]
    fn a_direct_request_targets_the_previous_result_only() {
        let target = json!({"id":"report","dueAt":42,"worker":"linux","revision":"a"});
        let text = "你这太敷衍了，重新再看一下";
        let command = revision_command(Some(&target), text).unwrap();
        assert_eq!(command["text"], text);
        assert_eq!(command["id"], "report");
        assert_eq!(command["kind"], "revise");
        assert!(revision_command(None, text).is_none());
        for other in ["太敷衍了", "不要重做", "重新看看我的日程", "你为什么没有重做？", "解释一下刚才的任务", "重做并发送给同事"] {
            assert!(revision_command(Some(&target), other).is_none(), "{other}");
        }
    }

    #[test]
    fn only_a_confirmed_standalone_dispatch_finishes_the_foreground_turn() {
        use operit_tools::tools::ToolResultDataClasses::stringResultData;
        let call = |ack| MessagePart::toolCall("p".into(), 0, "c".into(), MOSS_SCHEDULE_TOOL_NAME.into(),
            BTreeMap::from([("command".into(), json!({"kind":"run_now","id":"task","ackOnly":ack}).to_string())]));
        let mut results = [ToolResult {
            toolName: MOSS_SCHEDULE_TOOL_NAME.into(), success: true, error: None,
            result: stringResultData(json!({"schedules":[{"id":"task","worker":"phone",
                "title":"Report","status":"queued"}]}).to_string()),
        }];
        assert!(dispatch_receipt(&[call(true)], &results, false).is_some());
        let default_call = MessagePart::toolCall("p".into(), 0, "c".into(), MOSS_SCHEDULE_TOOL_NAME.into(),
            BTreeMap::from([("command".into(), json!({"kind":"run_now","id":"task"}).to_string())]));
        assert!(dispatch_receipt(&[default_call], &results, false).is_some());
        let mismatched = json!({"kind":"run_now","id":"task","route":{"nodeId":"desktop"}});
        let packet = serde_json::from_str(&results[0].result.toString()).unwrap();
        assert!(confirmed(&mismatched, &packet, false).is_none());
        let mut resolved = packet.clone();
        resolved["schedules"][0]["requestedNodeId"] = json!("local");
        let local = json!({"kind":"run_now","id":"task","route":{"nodeId":"local"}});
        assert!(confirmed(&local, &resolved, false).is_some());
        assert!(dispatch_receipt(&[call(false)], &results, false).is_none());
        assert!(dispatch_receipt(&[call(true), call(true)], &results, false).is_none());
        results[0].success = false;
        assert!(dispatch_receipt(&[call(true)], &results, false).is_none());
    }

    #[test]
    fn receipt_requires_the_exact_admitted_occurrence() {
        let command = json!({"kind":"revise","id":"report","dueAt":42,"worker":"desk"});
        let mut packet = json!({"schedules":[{"id":"report","worker":"desk","dueAt":42,
            "title":"Report","status":"resuming"}]});
        assert!(confirmed(&command, &packet, false).is_some());
        for (field, value) in [("worker",json!("other")), ("dueAt",json!(43)),
            ("status",json!("completed")), ("snapshot",json!(true))] {
            let old = packet["schedules"][0][field].take();
            packet["schedules"][0][field] = value;
            assert!(confirmed(&command, &packet, false).is_none());
            packet["schedules"][0][field] = old;
        }
    }
}
