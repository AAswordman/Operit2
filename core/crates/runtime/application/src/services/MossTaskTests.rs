use super::*;
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_tools::ToolExecutionManager::{AITool, BackgroundRun, ToolAccessSpec, ToolBoundary, ToolCall, ToolEffect};
use std::path::PathBuf;
use operit_tools::runtime_support::RuntimeCoreNodeRouteState;

struct TestDevices;

impl control::TaskDevices for TestDevices {
    fn routes(&self) -> Result<RuntimeCoreNodeRouteState, String> { Ok(devices()) }
    fn browser(&self, _: &RuntimeCoreNodeRouteState) -> Result<String, String> { Ok("desk".into()) }
}

struct Fixture {
    storage: Arc<NativeRuntimeStorageHost>,
    workers: Workers,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        crate::data::preferences::PreferenceSpaceMerge::installTestHostSecrets();
        let root = std::env::temp_dir().join(format!("moss-controls-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&root).unwrap();
        let storage = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
        Self { storage, workers: Workers::default(), root }
    }

    fn command(&self, value: Value) -> Value {
        self.workers.manage(self.storage.as_ref(), value).unwrap()
    }

    fn task(&self, id: &str) {
        self.command(json!({"kind":"run_now","id":id,"title":"Report","instruction":"private request"}));
    }

    fn claim(&self) -> TaskSession {
        let claimed = self.workers.claim(self.storage.as_ref(), Lane::Background, currentTimeMillis()).unwrap().unwrap();
        let due = claimed.schedule.lastRun.unwrap().dueAt;
        TaskSession {
            storage: self.storage.clone(), workers: self.workers.clone(), active: claimed.active.unwrap(),
            id: claimed.schedule.spec.id, due, devices: Arc::new(TestDevices), scope: "participant-a".into(),
            tool_node: None, terminal: claimed.schedule.route.terminal, capability: None, locked_browser_tab: None,
            fetch_model_rates: false, original: Default::default(),
        }
    }

    fn settle(&self, session: &TaskSession) {
        self.workers.finish(self.storage.as_ref(), &session.id, session.due,
            Some(RunOutcome::Failed { error: "stopped at boundary".into() }), Vec::new()).unwrap();
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        assert_eq!(self.root.parent().unwrap(), std::env::temp_dir());
        assert!(self.root.file_name().unwrap().to_string_lossy().starts_with("moss-controls-"));
        std::fs::remove_dir_all(&self.root).unwrap();
    }
}

#[test]
fn failed_research_keeps_verified_boundaries_and_reuses_partial_findings() {
    let f = Fixture::new();
    let storage = f.storage.as_ref();
    f.task("research");
    let job = f.claim();
    let partial = MessagePart::markdown("answer".into(), 0, "[INCOMPLETE] Found two candidates, no report yet.".into());
    let internal = MessagePart::thinking("private".into(), 0, "private notes".into());
    f.workers.finish(storage, "research", job.due,
        Some(RunOutcome::Failed { error:"已达到后台工具步数上限".into() }), vec![internal, partial]).unwrap();
    let (_, _, first, success) = f.workers.pendingSummary(storage).unwrap().unwrap();
    assert!(!success && first.displayText().contains("Found two candidates"));
    assert!(!first.displayText().contains("private notes"));
    assert!(!first.displayText().contains("[INCOMPLETE]"));
    f.workers.recordRunState(storage, "research", job.due, RunState::Failed).unwrap();
    let rows = f.command(json!({"kind":"list"}));
    f.command(json!({"kind":"resume","id":"research","dueAt":job.due,"revision":rows[0]["revision"]}));
    let next = f.claim();
    let progress = next.current().unwrap();
    assert!(!progress.revising() && !next.has_verified_output());
    assert!(progress.context().contains("Found two candidates"));
    f.workers.finish(storage, "research", job.due,
        Some(RunOutcome::Failed { error:"拒绝访问。 (os error 5)".into() }), vec![]).unwrap();
    let (_, _, second, success) = f.workers.pendingSummary(storage).unwrap().unwrap();
    assert!(!success);
    assert_eq!(first.timestamp, second.timestamp);
    assert_eq!(second.pluginExtensions["host.moss.schedule"]["failure"]["code"], "access_denied");
    assert!(second.displayText().contains("Found two candidates"));
    assert_eq!(failure_details("MOSS catalog write: 拒绝访问。 (os error 5)", "test")["code"], "task_storage");
    assert_eq!(failure_details("MOSS_NO_PROGRESS: 网页来源限流", "test")["code"], "web_rate_limited");
}

#[test]
fn older_failed_run_recovers_explicit_partial_markdown_only_on_resume() {
    let f = Fixture::new();
    f.task("old");
    let job = f.claim();
    let storage = f.storage.as_ref();
    let parts = vec![
        MessagePart::markdown("first".into(), 0, "[INCOMPLETE] first findings".into()),
        MessagePart::toolResult("raw".into(), 1, Some("read".into()), "visit_web".into(),
            "success".into(), "[INCOMPLETE] raw content".into()),
    ];
    f.workers.finish(storage, "old", job.due, Some(RunOutcome::Failed { error:"os error 5".into() }), parts).unwrap();
    f.workers.recordRunState(storage, "old", job.due, RunState::Failed).unwrap();
    let rows = f.command(json!({"kind":"list"}));
    assert!(!rows.to_string().contains("first findings"));
    f.command(json!({"kind":"resume","id":"old","dueAt":job.due,"revision":rows[0]["revision"]}));
    let progress = f.claim().current().unwrap();
    assert_eq!(progress.partial_answer.as_deref(), Some("first findings"));
}

#[test]
fn ordinary_page_read_tracks_pause_without_a_second_catalog_publish() {
    let f = Fixture::new();
    f.task("page");
    let job = f.claim();
    let request = ToolCall { name:"visit_web".into(), parameters:Default::default() };
    let access = ToolAccessSpec { effect:ToolEffect::READ, boundary:ToolBoundary::None };
    assert!(job.begin_step(&mut request.toLegacyTool()).unwrap());
    job.admit(&request, Some(&access)).unwrap();
    assert!(job.active.reading_page.load(Ordering::Relaxed));
    assert!(!job.current().unwrap().dispatched());
    let list = f.command(json!({"kind":"list"}));
    f.command(json!({"kind":"pause","id":"page","dueAt":job.due,"revision":list[0]["revision"]}));
    assert!(!job.active.cancellation.isCancelled());
    let result = MessagePart::toolResult("read".into(), 0, Some("1".into()),
        "visit_web".into(), "error".into(), "WEB_RATE_LIMITED: private detail".into());
    assert!(!job.finish_step(&[result]).unwrap());
    let list = f.command(json!({"kind":"list"}));
    assert_eq!(list[0]["stage"], "网页来源限流");
    assert_eq!(list[0]["milestones"][0], "第 1 步 · 网页来源限流");
    assert!(!list.to_string().contains("private detail"));
    f.settle(&job);
}

#[test]
fn page_approval_is_consumed_durably_even_for_read_access() {
    let f = Fixture::new();
    f.task("page");
    let job = f.claim();
    let request = ToolCall { name:"visit_web".into(), parameters:Default::default() };
    let access = ToolAccessSpec { effect:ToolEffect::READ, boundary:ToolBoundary::None };
    let mut call = request.toLegacyTool();
    assert!(job.begin_step(&mut call).unwrap());
    assert!(!job.request_approval(&request, &access, "Approve this page").unwrap());
    f.settle(&job);
    let rows = f.command(json!({"kind":"list"}));
    f.command(json!({"kind":"decide","id":"page","dueAt":job.due,"allow":true,
        "requestId":rows[0]["requestId"],"revision":rows[0]["revision"]}));
    let next = f.claim();
    assert!(next.begin_step(&mut call).unwrap());
    next.admit(&request, Some(&access)).unwrap();
    let state = next.current().unwrap();
    assert!(state.approved_call().is_none() && state.dispatched());
    assert!(!next.active.reading_page.load(Ordering::Relaxed));
}

#[test]
fn pause_update_restart_resume_and_ignore_late_callbacks() {
    let mut f = Fixture::new();
    f.task("job");
    let job = f.claim();
    job.checkpoint(json!({"kind":"progress","stage":"Collected","result":"Three reports"})).unwrap();
    let list = f.command(json!({"kind":"list"}));
    let paused = f.command(json!({"kind":"pause","id":"job","dueAt":job.due,"revision":list[0]["revision"]}));
    assert_eq!(paused[0]["status"], "pausing");
    assert!(job.active.cancellation.isCancelled());
    f.settle(&job);
    f.workers = Workers::default();
    let list = f.command(json!({"kind":"list"}));
    assert_eq!(list[0]["status"], "paused");
    assert_eq!(list[0]["result"], "Three reports");
    checkWorkerChange(f.storage.as_ref()).unwrap();
    let update = json!({"kind":"append","id":"job","dueAt":job.due,
        "revision":list[0]["revision"],"text":"Only show December"});
    let updated = f.command(update.clone());
    assert!(f.workers.manage(f.storage.as_ref(), update).is_err());
    f.command(json!({"kind":"resume","id":"job","dueAt":job.due,"revision":updated[0]["revision"]}));
    let resumed = f.claim();
    assert_eq!(resumed.due, job.due);
    assert!(resumed.current().unwrap().context().contains("Only show December"));
    assert!(!resumed.current().unwrap().pending_input);
    assert!(job.current().is_err());
}

#[test]
fn verified_file_survives_handoff_and_exhausted_budget_without_claiming_success() {
    use operit_tools::ToolExecutionManager::MOSS_OUTPUT_RECEIPT;
    let f = Fixture::new();
    let root = "/operitapp/outputs/moss-fixture";
    operit_store::ChatOutputStore::ChatOutputStore::new(f.storage.clone())
        .bind(MOSS_CHAT_ID, 1, Some(root)).unwrap();
    f.task("report");
    let job = f.claim();
    let mut call = AITool { name: "copy_file".into(), parameters: vec![] };
    assert!(job.begin_step(&mut call).unwrap());
    let mut part = MessagePart::toolResult("step".into(), 0, Some("copy".into()),
        "copy_file".into(), "success".into(), "OK".into());
    part.attributes.insert(MOSS_OUTPUT_RECEIPT.into(), json!({
        "worker":"linux", "path":format!("{root}/report.html"), "bytes":25885, "version":"a".repeat(64)
    }).to_string());
    assert!(job.finish_step(&[part]).unwrap());
    assert!(job.has_verified_output());
    let current = job.current().unwrap();
    assert!(current.context().contains("report.html"));
    let report = |input: u64| json!({
        "taskId":"report", "dueAt":job.due, "requestIndex":2, "unattended":true,
        "turn":{"input":input, "cachedInput":2, "uncachedInput":input - 2, "output":7}
    });
    job.results(Vec::new(), Some(report(100))).unwrap();
    f.command(json!({"kind":"append","id":"report","dueAt":job.due,
        "revision":current.revision(),"text":"Double check sources"}));
    f.settle(&job);
    let next = f.claim();
    assert!(!next.has_verified_output(), "an old write cannot satisfy a new request");
    next.results(Vec::new(), Some(report(120))).unwrap();
    f.workers.finish(f.storage.as_ref(), "report", next.due,
        Some(RunOutcome::Failed { error:"step budget".into() }), vec![]).unwrap();
    let (_, _, message, succeeded) = f.workers.pendingSummary(f.storage.as_ref()).unwrap().unwrap();
    assert!(!succeeded);
    let meta = &message.pluginExtensions;
    assert_eq!(meta["host.moss.schedule"]["failure"]["code"], "step_budget");
    assert_eq!(meta["host.moss.artifacts"]["items"][0]["worker"], "linux");
    assert_eq!(meta["host.moss.usage"]["turn"]["input"], 120);
    assert_eq!(meta["host.moss.usage"]["backgroundTotals"]["tokens"]["input"], 220);
    assert_eq!(meta["host.moss.usage"]["backgroundTotals"]["requests"], 4);
    assert!(message.displayText().contains("已保留 1 份文件"));
}

#[test]
fn instruction_during_a_tool_waits_for_the_result_and_continues_once() {
    let f = Fixture::new();
    f.task("changes");
    let run = f.claim();
    let request = ToolCall { name: "read_file".into(), parameters: Default::default() };
    let mut tool = request.toLegacyTool();
    assert!(run.begin_step(&mut tool).unwrap());
    run.admit(&request, None).unwrap();
    let list = f.command(json!({"kind":"list"}));
    f.command(json!({"kind":"append","id":"changes","dueAt":run.due,
        "revision":list[0]["revision"],"text":"Group by month"}));
    assert!(!run.active.cancellation.isCancelled());
    let part = MessagePart::toolResult("step".into(), 0, Some("one".into()),
        "read_file".into(), "success".into(), "private content".into());
    assert!(!run.finish_step(&[part]).unwrap());
    f.settle(&run);
    let tasks = f.command(json!({"kind":"list"}));
    assert_eq!(tasks[0]["status"], "resuming");
    assert_eq!(tasks[0]["completedSteps"], 1);
    assert!(!tasks.to_string().contains("private content"));
    let resumed = f.claim();
    let context = resumed.current().unwrap().context();
    assert!(context.contains("private content") && context.contains("Group by month"));
    assert!(f.workers.claim(f.storage.as_ref(), Lane::Background, currentTimeMillis()).unwrap().is_none());
}

#[test]
fn structured_input_is_private_requires_every_answer_and_resumes_once() {
    let f = Fixture::new();
    f.task("application");
    let job = f.claim();
    let mut checkpoint = json!({"kind":"input","stage":"Application","question":"Confirm details",
        "fields":[{"label":"Name"},{"label":"Role","options":["Owner","Owner"]}]});
    assert!(job.checkpoint(checkpoint.clone()).is_err());
    assert!(job.checkpoint(json!({"kind":"input","stage":"Sign in","question":"Sign in",
        "fields":[{"label":"Password"}]})).is_err());
    checkpoint["fields"][1]["options"][1] = json!("Contributor");
    job.checkpoint(checkpoint).unwrap();
    f.settle(&job);
    let storage = f.storage.as_ref();
    let row = sync::public_view(&load(storage).unwrap()[0], "phone");
    assert!(row.get("fields").is_none() && row.get("question").is_none());
    let mut request = json!({"kind":"ask_view","id":"application","dueAt":job.due,
        "revision":row["revision"],"requestId":row["requestId"]});
    let form = f.command(request.clone());
    assert_eq!(form["fields"][1]["options"][0], "Owner");
    assert!(form.get("instruction").is_none());
    let previous = request.clone();
    request["kind"] = json!("reply");
    request["text"] = json!(json!(["Kai"]).to_string());
    assert!(f.workers.manage(storage, request.clone()).is_err());
    request["text"] = json!(json!(["Kai","Maintainer"]).to_string());
    assert_eq!(f.command(request.clone())[0]["status"], "resuming");
    assert!(f.workers.manage(storage, request).is_err());
    assert!(f.workers.manage(storage, previous).is_err());
    assert!(f.claim().current().unwrap().context().contains("Maintainer"));
    assert!(!sync::public_view(&load(storage).unwrap()[0], "phone").to_string().contains("Maintainer"));
}

#[test]
fn deferred_terminal_constraints_keep_the_initiating_model_and_are_validated_before_claim() {
    let f = Fixture::new();
    let storage = f.storage.as_ref();
    let mut request = json!({"kind":"run_now","id":"portable","title":"Build","instruction":"Inspect",
        "route":{"capability":"terminal","terminal":{"programs":["render","convert"],"resourceKey":"project"}}});
    let route = f.workers.pin_immediate(storage, &request, "phone", |_| Ok("desk".into())).unwrap();
    assert_eq!(route.node_id.as_deref(), Some("phone"));
    assert!(route.tool_node.is_none());
    request["route"] = json!(route);
    request["chatModel"] = json!({"providerId":"original","modelId":"selected"});
    assert_eq!(f.command(request)[0]["model"]["modelId"], "selected");
    let job = f.claim();
    assert_eq!(job.placement().unwrap().needs.unwrap().programs, ["render","convert"]);
    for invalid in [
        json!({"capability":"terminal","terminal":{"programs":[]}}),
        json!({"capability":"terminal","terminal":{"programs":["render --all"]}}),
        json!({"capability":"terminal","terminal":{"programs":["a"],"resourceKey":"path/to/asset"}}),
        json!({"capability":"browser","terminal":{"programs":["a"]}}),
    ] {
        assert!(serde_json::from_value::<TaskRoute>(invalid).unwrap().validate().is_err());
    }
    for hard in [json!({"platform":"linux","capability":"terminal"}), json!({"nodeId":"desk"})] {
        assert!(serde_json::from_value::<TaskRoute>(hard).unwrap().pin_tools());
    }
}

#[test]
fn a_terminal_receipt_outlives_evidence_eviction_but_not_the_next_task() {
    let f = Fixture::new();
    f.task("portable");
    let job = f.claim();
    let call = ToolCall {
        name:"execute_in_terminal_session".into(),
        parameters:std::collections::BTreeMap::from([
            ("one_shot".into(),json!("true")), ("command".into(),json!("private command")),
        ]),
    };
    assert!(job.begin_step(&mut call.toLegacyTool()).unwrap());
    let mut result = MessagePart::toolResult("result".into(),1,Some("c".into()),call.name.clone(),
        "success".into(),json!({"nodeId":"worker","state":"completed","sessionState":"closed",
        "exitCode":0,"timedOut":false,"output":"password=private-output"}).to_string());
    result.attributes.insert(operit_tools::moss_execution::ROUTE.into(),
        json!({"node":"worker","resource":"","reason":"programs_available"}).to_string());
    assert!(job.finish_step(&[result]).unwrap());
    let state = job.current().unwrap().context();
    assert!(state.contains("worker") && !state.contains("private"));
    for step in 0..14 {
        let mut tool = AITool{name:"read_file".into(), parameters:vec![]};
        assert!(job.begin_step(&mut tool).unwrap());
        assert!(job.finish_step(&[MessagePart::toolResult("x".into(),0,Some(step.to_string()),
            "read_file".into(),"success".into(),format!("file {step}"))]).unwrap());
    }
    let restored = job.placement().unwrap().state;
    assert_eq!(restored.terminal_node(), Some("worker"));
    let view = sync::public_view(&load(f.storage.as_ref()).unwrap()[0],"phone");
    assert_eq!(view["worker"],"phone");
    assert_eq!(view["terminalNode"],"worker");
    assert!(!view.to_string().contains("private"));
    assert!(view.get("placement").is_none());
    f.settle(&job);
    f.task("separate");
    assert!(f.claim().placement().unwrap().state.empty());
}

#[test]
fn pending_receipt_releases_model_slot_survives_updates_and_preserves_budget() {
    let f = Fixture::new();
    f.task("long");
    let storage = f.storage.as_ref();
    let mut job = f.claim();
    let budget = job.remaining_steps();
    let mut tool = ToolCall {
        name:"execute_in_terminal_session".into(),
        parameters:std::collections::BTreeMap::from([
            ("one_shot".into(),json!("true")), ("command".into(),json!("run task")),
        ]),
    }.toLegacyTool();
    assert!(job.begin_step(&mut tool).unwrap());
    let mut result = MessagePart::toolResult("launch".into(), 0, Some("launch".into()), tool.name,
        "success".into(),json!({"nodeId":"worker","sessionId":"terminal://worker/job",
            "timedOut":true,"sessionState":"running","state":"running","exitCode":null}).to_string());
    result.attributes.insert(operit_tools::moss_execution::ROUTE.into(),
        json!({"node":"worker","resource":"","reason":"programs_available"}).to_string());
    assert!(!job.finish_step(std::slice::from_ref(&result)).unwrap());
    let mut trace = [result];
    assert_eq!(successful_steps(&trace), 0);
    f.settle(&job);
    let claim = |lane| f.workers.claim(storage, lane, currentTimeMillis()).unwrap();
    assert!(claim(Lane::Background).is_none());
    let observer = claim(Lane::Observation).unwrap();
    job.active = observer.active.unwrap();
    assert!(!job.active.occupies_slot());
    assert!(claim(Lane::Observation).is_none());
    let ticket = job.placement().unwrap().state.observation().unwrap();
    assert_eq!(ticket.parameters["session_id"],"terminal://worker/job");
    let access = ToolAccessSpec { effect:ToolEffect::READ,boundary:ToolBoundary::None };
    assert!(job.admit(&ticket,Some(&access)).is_ok());
    let mut unrelated = ticket.clone();
    unrelated.parameters.insert("session_id".into(),json!("terminal://worker/other"));
    assert!(job.admit(&unrelated,Some(&access)).is_err());
    let list = f.command(json!({"kind":"list"}));
    assert_eq!(list[0]["status"],"running");
    f.command(json!({"kind":"append","id":"long","dueAt":job.due,
        "revision":list[0]["revision"],"text":"Add references"}));
    let receipt = |running:bool| MessagePart::toolResult("observe".into(),0,Some("o".into()),
        "get_terminal_session_screen".into(),"success".into(),json!({
            "sessionId":"terminal://worker/job","nodeId":"worker","commandRunning":running,
            "state":if running {"running"} else {"completed"},
            "sessionState":if running {"running"} else {"closed"},
            "exitCode":(!running).then_some(0),"content":"result returned"
        }).to_string());
    f.workers.finish_observation(storage,&job,Some(Ok(receipt(true)))).unwrap();
    assert!(claim(Lane::Background).is_none());
    job.active = claim(Lane::Observation).unwrap().active.unwrap();
    assert!(job.current().unwrap().terminal_exits.is_empty());
    f.workers.finish_observation(storage,&job,Some(Ok(receipt(false)))).unwrap();
    assert!(claim(Lane::Observation).is_none());
    let resumed = f.claim();
    assert_eq!(resumed.remaining_steps(),budget - 1);
    let progress = resumed.current().unwrap();
    assert!(!progress.placement.has_pending());
    assert!(progress.context().contains("Add references"));
    assert!(progress.context().contains("result returned"));
    assert_eq!(resumed.active.completedSteps.load(Ordering::Relaxed),1);
    let mut exits = progress.terminal_exits;
    assert_eq!(exits.len(), 1);
    let mut failed = trace.clone();
    let mut errors = exits.clone();
    *errors.values_mut().next().unwrap() = 23;
    operit_tools::moss_execution::attach_exits(&mut failed, &mut errors);
    assert!(errors.is_empty());
    assert_eq!(successful_steps(&failed), 0);
    operit_tools::moss_execution::attach_exits(&mut trace, &mut exits);
    assert!(exits.is_empty());
    assert_eq!(successful_steps(&trace), 1);
}

#[test]
fn late_observation_after_cancellation_does_not_wake_the_original_job() {
    let f = Fixture::new();
    f.task("cancel-wait");
    let storage = f.storage.as_ref();
    let mut job = f.claim();
    let mut command = ToolCall {
        name:"execute_in_terminal_session".into(),
        parameters:std::collections::BTreeMap::from([
            ("one_shot".into(),json!("true")), ("command".into(),json!("job")),
        ]),
    }.toLegacyTool();
    assert!(job.begin_step(&mut command).unwrap());
    let mut launch = MessagePart::toolResult("launch".into(),0,Some("c".into()),command.name,
        "success".into(),json!({"state":"running","sessionState":"running",
            "sessionId":"terminal://worker/id","nodeId":"worker","timedOut":true}).to_string());
    launch.attributes.insert(operit_tools::moss_execution::ROUTE.into(),
        json!({"node":"worker","reason":"pinned","resource":""}).to_string());
    assert!(!job.finish_step(&[launch]).unwrap());
    f.settle(&job);
    let claim = |lane| f.workers.claim(storage,lane,currentTimeMillis()).unwrap();
    job.active = claim(Lane::Observation).unwrap().active.unwrap();
    let cancelled = f.command(json!({"kind":"cancel","id":"cancel-wait","dueAt":job.due}));
    assert_eq!(cancelled[0]["status"],"cancelled");
    assert!(job.active.cancellation.isCancelled());
    let late = MessagePart::toolResult("late".into(),0,Some("r".into()),"get_terminal_session_screen".into(),
        "success".into(),json!({"state":"completed","sessionId":"terminal://worker/id","nodeId":"worker",
            "sessionState":"closed","commandRunning":false,"exitCode":0}).to_string());
    f.workers.finish_observation(storage,&job,Some(Ok(late))).unwrap();
    assert!(claim(Lane::Observation).is_none());
    assert!(claim(Lane::Background).is_none());
    assert_eq!(f.command(json!({"kind":"list"}))[0]["status"],"cancelled");
}

#[test]
fn unsuccessful_placement_is_bounded_but_not_recorded_as_an_execution() {
    let f = Fixture::new();
    f.task("unplaced");
    let job = f.claim();
    let limit = job.remaining_steps();
    let mut call = AITool{name:"execute_hidden_terminal_command".into(), parameters:vec![]};
    assert!(job.begin_step(&mut call).unwrap());
    let mut result = MessagePart::toolResult("r".into(),0,Some("a".into()),call.name,
        "error".into(),"[moss_probe_unknown] Unverified".into());
    result.attributes.insert(operit_tools::moss_execution::NOT_SENT.into(),"true".into());
    assert!(job.finish_step(&[result]).unwrap());
    assert_eq!(job.remaining_steps(),limit-1);
    let items = f.command(json!({"kind":"list"}));
    assert_eq!(items[0]["completedSteps"],0);
    assert_eq!(items[0]["stage"],"尚未核实执行环境");
}

#[test]
fn local_inference_pins_the_selected_model_and_only_routes_the_assigned_tools() {
    let f = Fixture::new();
    let storage = f.storage.as_ref();
    let model = json!({"providerId":"chat-profile","modelId":"selected"});
    let mut command = json!({"kind":"run_now","id":"files","title":"Read","instruction":"Inspect files",
        "chatModel":model,"route":{"nodeId":"phone","toolNode":"desk","capability":"files"}});
    f.command(command.clone());
    command["chatModel"]["modelId"] = json!("changed");
    assert_eq!(f.command(command)[0]["model"], model);
    let saved = load(storage).unwrap().remove(0);
    assert!(sync::public_view(&saved, "phone").get("model").is_none());
    let mut job = f.claim();
    job.tool_node = saved.route.tool_node;
    job.capability = saved.route.capability;
    let mut tool = AITool { name: "read_file".into(), parameters: vec![] };
    assert!(job.begin_step(&mut tool).unwrap());
    assert_eq!(tool.parameters[0].value, "desk");
    tool.parameters[0].value = "worker".into();
    assert!(job.begin_step(&mut tool).is_err());
    assert_eq!(failure_details("Connection refused (os error 111)", "model")["retryable"], false);
}

#[test]
fn chat_plan_keeps_inference_local_and_dispatches_with_the_original_binding() {
    let f = Fixture::new();
    let storage = f.storage.as_ref();
    let model = Model { provider_id: "chat".into(), model_id: "active".into() };
    f.workers.plan(storage, report_plan(), "phone", Some(model), |route| {
        route.select(&devices(), "worker", &json!({}), || unreachable!())
    }).unwrap();
    let operations = f.workers.operations(storage, &devices()).unwrap();
    assert_eq!(operations.len(), 2);
    assert!(operations.iter().all(|op| op.worker == "phone" && op.command["route"]["model"]["modelId"] == "active"));
    assert_eq!(operations[1].command["route"]["toolNode"], "desk");
}

#[test]
fn login_wait_releases_lane_and_replies_are_occurrence_scoped() {
    let f = Fixture::new();
    f.task("login");
    let job = f.claim();
    job.checkpoint(json!({"kind":"login","stage":"Sign in","question":"Please sign in."})).unwrap();
    f.settle(&job);
    f.task("other");
    let other = f.claim();
    assert_eq!(other.id, "other");
    let list = f.command(json!({"kind":"list"}));
    assert_eq!(list[0]["status"], "waiting_login");
    let reply = json!({"kind":"reply","id":"login","dueAt":job.due,"revision":list[0]["revision"],
        "requestId":list[0]["requestId"],"text":"Signed in"});
    let updated = f.command(reply.clone());
    assert_eq!(updated[0]["status"], "resuming");
    assert_eq!(updated[0]["stage"], "");
    assert_eq!(updated[0]["milestones"][0], "Sign in");
    assert!(f.workers.manage(f.storage.as_ref(), reply).is_err());
    assert_eq!(updated[1]["status"], "running");
    assert!(!other.active.cancellation.isCancelled());
}

#[test]
fn answered_input_stays_in_history_but_is_not_the_current_stage_or_result() {
    let f = Fixture::new();
    f.task("venue");
    let job = f.claim();
    job.checkpoint(json!({"kind":"input","stage":"Waiting for venue","result":"Venue unknown",
        "question":"Which venue?"})).unwrap();
    f.settle(&job);
    let waiting = f.command(json!({"kind":"list"}));
    assert_eq!(waiting[0]["stage"], "Waiting for venue");
    assert_eq!(waiting[0]["result"], "Venue unknown");
    let updated = f.command(json!({"kind":"reply","id":"venue","dueAt":job.due,
        "revision":waiting[0]["revision"],"requestId":waiting[0]["requestId"],"text":"Hall A"}));
    assert!(updated[0].get("question").is_none());
    assert_eq!(updated[0]["stage"], "");
    assert_eq!(updated[0]["result"], "");
    let resumed = f.claim();
    assert_eq!(job.due, resumed.due);
    let context = resumed.current().unwrap().context();
    assert!(context.contains("Hall A") && context.contains("Which venue?"));
    resumed.checkpoint(json!({"kind":"progress","stage":"Drafting","result":"Ready"})).unwrap();
    f.workers.finish(f.storage.as_ref(), "venue", job.due, Some(RunOutcome::Completed {
        summary:"Hall A".into(),
    }), vec![]).unwrap();
    f.workers.recordRunState(f.storage.as_ref(), "venue", job.due, RunState::Completed).unwrap();
    let done = f.command(json!({"kind":"list"}));
    assert_eq!(done[0]["summary"], "Hall A");
    assert!(done[0]["stage"].is_null() && done[0]["result"].is_null());
    assert_eq!(done[0]["milestones"].as_array().unwrap().len(), 2);
}

#[test]
fn approval_only_admits_the_shown_call_once_and_stays_out_of_snapshots() {
    let f = Fixture::new();
    f.task("approved");
    let job = f.claim();
    let request = ToolCall {
        name:"write_file".into(),
        parameters: std::collections::BTreeMap::from([("path".into(), json!("private-name.md"))]),
    };
    let access = ToolAccessSpec { effect: ToolEffect::WRITE, boundary: ToolBoundary::None };
    let mut tool: AITool = request.toLegacyTool();
    assert!(job.begin_step(&mut tool).unwrap());
    assert!(!job.request_approval(&request, &access, "Write permission").unwrap());
    f.settle(&job);
    let tasks = load(f.storage.as_ref()).unwrap();
    let snapshot = sync::public_view(&tasks[0], "worker").to_string();
    assert!(!snapshot.contains("private-name") && !snapshot.contains("private request"));
    let list = f.command(json!({"kind":"list"}));
    assert!(list[0]["approval"].is_null());
    let review = json!({"kind":"review","id":"approved","dueAt":job.due,
        "requestId":list[0]["requestId"],"revision":list[0]["revision"]});
    assert_eq!(f.command(review.clone())["parameters"]["path"], "private-name.md");
    let mut decide = json!({"kind":"decide","id":"approved","dueAt":job.due,
        "revision":list[0]["revision"], "requestId":"old", "allow":true});
    assert!(f.workers.manage(f.storage.as_ref(), decide.clone()).is_err());
    decide["requestId"] = list[0]["requestId"].clone();
    f.command(decide.clone());
    assert!(f.workers.manage(f.storage.as_ref(), review).is_err());
    assert!(f.workers.manage(f.storage.as_ref(), decide).is_err());
    let resumed = f.claim();
    assert_eq!(resumed.current().unwrap().approved_call().unwrap(), tool);
    assert!(resumed.begin_step(&mut tool).unwrap());
    let mut changed = request.clone();
    changed.parameters.insert("path".into(), json!("different.md"));
    assert!(resumed.admit(&changed, Some(&access)).is_err());
    let mut other_scope = resumed.clone();
    other_scope.scope = "participant-b".into();
    assert!(other_scope.admit(&request, Some(&access)).is_err());
    assert!(resumed.request_approval(&request, &access, "Write permission").unwrap());
    resumed.admit(&request, Some(&access)).unwrap();
    assert!(resumed.current().unwrap().approved_call().is_none());
    let restarted = Workers::default();
    restarted.finish(f.storage.as_ref(), "approved", resumed.due, None, Vec::new()).unwrap();
    let state = restarted.manage(f.storage.as_ref(), json!({"kind":"list"})).unwrap();
    assert_eq!(state[0]["status"], "interrupted");
    assert!(state[0]["approval"].is_null());
}

#[test]
fn refusal_survives_a_new_attempt_without_reopening_the_same_question() {
    let f = Fixture::new();
    f.task("decline");
    let run = f.claim();
    let request = ToolCall { name:"write_file".into(), parameters:Default::default() };
    let access = ToolAccessSpec { effect: ToolEffect::WRITE, boundary: ToolBoundary::None };
    let mut tool = request.toLegacyTool();
    assert!(run.begin_step(&mut tool).unwrap());
    assert!(!run.request_approval(&request, &access, "Write").unwrap());
    f.settle(&run);
    let list = f.command(json!({"kind":"list"}));
    f.command(json!({"kind":"decide","id":"decline","dueAt":run.due,"allow":false,
        "requestId":list[0]["requestId"],"revision":list[0]["revision"]}));
    let resumed = f.claim();
    assert!(resumed.begin_step(&mut tool).unwrap());
    assert!(resumed.request_approval(&request, &access, "Write").is_err());
    assert!(resumed.admit(&request, Some(&access)).is_err());
    assert!(resumed.current().unwrap().approved_call().is_none());
}

#[test]
fn late_cancel_beats_a_reply_and_never_publishes() {
    let f = Fixture::new();
    f.task("ask");
    let job = f.claim();
    job.checkpoint(json!({"kind":"input","stage":"Choosing","question":"Which period?"})).unwrap();
    f.settle(&job);
    let list = f.command(json!({"kind":"list"}));
    let cancelled = f.command(json!({"kind":"cancel","id":"ask","dueAt":job.due}));
    assert_eq!(cancelled[0]["status"], "cancelled");
    assert!(cancelled[0]["stage"].is_null());
    assert!(f.workers.manage(f.storage.as_ref(),json!({"kind":"reply","id":"ask",
        "dueAt":job.due,"requestId":list[0]["requestId"],"revision":list[0]["revision"],"text":"June"})).is_err());
    assert!(f.workers.pendingSummary(f.storage.as_ref()).unwrap().is_none());
    checkWorkerChange(f.storage.as_ref()).unwrap();
}

#[test]
fn revision_keeps_the_occurrence_and_rejects_an_old_or_duplicate_request() {
    use futures_util::FutureExt;
    let mut fixture = Fixture::new();
    fixture.task("report");
    assert!(fixture.workers.signal(Lane::Background).notified().now_or_never().is_some());
    let session = fixture.claim();
    session.checkpoint(json!({"kind":"progress","stage":"Collected","result":"12 projects"})).unwrap();
    let storage = fixture.storage.clone();
    fixture.workers.finish(storage.as_ref(), "report", session.due,
        Some(RunOutcome::Completed { summary:"Saved /outputs/report.md".into() }), vec![]).unwrap();
    assert!(fixture.workers.signal(Lane::Publish).notified().now_or_never().is_some());
    let (_, due, mut summary, _) = fixture.workers.pendingSummary(storage.as_ref()).unwrap().unwrap();
    mark_worker(&mut summary, "desk");
    fixture.workers.recordRunState(storage.as_ref(), "report", due, RunState::Completed).unwrap();
    let mut command = preceding_result(&[summary.clone()]).unwrap();
    assert_eq!(command.as_object_mut().unwrap().remove("worker"), Some(json!("desk")));
    assert_eq!(command["revision"], fixture.command(json!({"kind":"list"}))[0]["revision"]);
    command["kind"] = json!("revise");
    command["text"] = json!("补充来源、架构和限制");
    let mut stale = command.clone();
    stale["revision"] = json!("stale");
    assert!(fixture.workers.manage(storage.as_ref(), stale).is_err());
    let status = fixture.command(command.clone());
    assert!(fixture.workers.signal(Lane::Background).notified().now_or_never().is_some());
    assert_eq!(status[0]["status"], "resuming");
    assert_eq!(status[0]["dueAt"], due);
    assert!(fixture.workers.manage(storage.as_ref(), command.clone()).is_err());
    fixture.workers = Workers::default();
    let resumed = fixture.claim();
    assert_eq!(resumed.due, due);
    let context = resumed.current().unwrap().context();
    assert!(context.contains("12 projects") && context.contains("report.md") && context.contains("补充来源"));
    fixture.workers.finish(storage.as_ref(), "report", due, Some(RunOutcome::Completed {
        summary:"Revised report".into(),
    }), vec![]).unwrap();
    let (_, _, revised, _) = fixture.workers.pendingSummary(storage.as_ref()).unwrap().unwrap();
    assert!(revised.displayText().contains("Revised report"));
    assert_ne!(summary.timestamp, revised.timestamp);
    fixture.workers.recordRunState(storage.as_ref(), "report", due, RunState::Completed).unwrap();
    assert!(fixture.workers.manage(storage.as_ref(), command).is_err());
}

#[test]
fn revising_a_scheduled_result_does_not_move_the_next_occurrence() {
    let f = Fixture::new();
    let storage = f.storage.as_ref();
    let due = currentTimeMillis() + 60_000;
    f.command(json!({"kind":"create", "schedule":{"id":"day","title":"Report",
        "firstRunAt":due,"intervalMinutes":60,"instruction":"Review the daily news"}}));
    f.workers.claim(storage, Lane::Scheduled, due).unwrap().unwrap();
    f.workers.finish(storage, "day", due, Some(RunOutcome::Completed {
        summary:"News report".into(),
    }), vec![]).unwrap();
    f.workers.recordRunState(storage, "day", due, RunState::Completed).unwrap();
    let previous = f.command(json!({"kind":"list"}));
    let revision = json!({"kind":"revise","id":"day","dueAt":due,
        "revision":previous[0]["revision"],"text":"Add sources"});
    assert!(f.workers.require_immediate(storage, &revision).is_err());
    let updated = f.command(revision);
    assert_eq!(updated[0]["nextRunAt"], due + 3_600_000);
    assert!(f.workers.claim(storage, Lane::Background, due).unwrap().is_none());
    let revised = f.workers.claim(storage, Lane::Scheduled, due).unwrap().unwrap();
    assert_eq!(revised.schedule.lastRun.unwrap().dueAt, due);
    assert!(f.workers.claim(storage, Lane::Scheduled, due + 3_600_000).unwrap().is_none());
}

#[test]
fn legacy_results_match_by_occurrence_and_unrelated_messages_break_the_reference() {
    let mut result = ChatMessage::new_with_markdown("ai".into(), "Daily report".into());
    result.pluginExtensions.insert("host.moss.schedule".into(),
        json!({"taskId":"daily","dueAt":123,"succeeded":true}));
    assert_eq!(preceding_result(&[result.clone()]), Some(json!({"id":"daily","dueAt":123})));
    let other = ChatMessage::new_with_markdown("ai".into(), "Other answer".into());
    assert!(preceding_result(&[result.clone(), other]).is_none());
    let question = ChatMessage::new_with_markdown("user".into(), "Different task".into());
    assert!(preceding_result(&[result.clone(), question]).is_none());
    let mut external = result.clone();
    external.pluginExtensions.get_mut("host.moss.schedule").unwrap()["externalAgent"] = json!("notes");
    assert!(preceding_result(&[external]).is_none());
    result.pluginExtensions.get_mut("host.moss.schedule").unwrap()["succeeded"] = json!(false);
    assert!(preceding_result(&[result]).is_none());
}

fn devices() -> operit_tools::runtime_support::RuntimeCoreNodeRouteState {
    use operit_tools::runtime_support::{RuntimeCoreNodeRouteState, RuntimeCoreNodeStatus};
    RuntimeCoreNodeRouteState {
        currentNodeId: "phone".into(),
        nodes: [("phone", "android"), ("desk", "windows"), ("worker", "linux")]
            .into_iter().map(|(id, platform)| RuntimeCoreNodeStatus {
                nodeId: id.into(), displayName: id.into(), platform: platform.into(),
                userName: String::new(), model: String::new(), reachable: true, canExecute: true,
                relayHops: None, relayPath: None,
            }).collect(),
    }
}

#[test]
fn welcome_is_local_until_explicitly_selected_and_verifies_membership() {
    use crate::services::MossDeployment::{panel, restrict};
    let fixture = Fixture::new();
    let storage = fixture.storage.as_ref();
    let mut routes = devices();
    let inspect = json!({"kind":"deployment","action":"inspect","nodeId":"phone"});
    let initial = panel(storage, "phone", &routes, inspect.clone()).unwrap();
    assert_eq!(initial["configured"], false);
    assert_eq!(initial["devices"].as_array().unwrap().len(), 2);
    assert_eq!(restrict(storage, routes.clone()).unwrap().nodes.len(), 1);
    let save = |peers: Value, version: &str| json!({
        "kind":"deployment","action":"save","nodeId":"phone","peers":peers,"expectedRevision":version
    });
    for peers in [json!(["phone"]), json!(["unknown"]), json!(["desk","desk"])] {
        assert!(panel(storage, "phone", &routes, save(peers, "initial")).is_err());
    }
    assert!(panel(storage, "desk", &routes, inspect.clone()).is_err());
    routes.nodes[1].reachable = false;
    let response = panel(storage, "phone", &routes, save(json!(["desk"]), "initial")).unwrap();
    assert_eq!(response["configured"], true);
    assert_eq!(response["devices"][0]["selected"], true);
    assert_eq!(response["devices"][0]["online"], false);
    let selected = restrict(storage, routes.clone()).unwrap();
    assert_eq!(selected.nodes.len(), 2);
    assert!(!selected.nodes[1].reachable);
    assert!(!selected.nodes.iter().any(|n| n.nodeId == "worker"));
    assert!(panel(storage, "phone", &routes, save(json!([]), "initial")).is_err());
    let revision = response["revision"].as_str().unwrap();
    routes.nodes[1].canExecute = false;
    assert!(panel(storage, "phone", &routes, save(json!(["desk"]), revision)).is_err());
    assert_eq!(restrict(storage, routes.clone()).unwrap().nodes.len(), 1);
    let local = panel(storage, "phone", &routes, save(json!([]), revision)).unwrap();
    assert_eq!(local["configured"], true);
    routes.nodes[1].canExecute = true;
    assert_eq!(restrict(storage, routes.clone()).unwrap().nodes.len(), 1);
    assert_eq!(routes.nodes.len(), 3);
}

#[test]
fn local_execution_wins_until_a_device_or_capability_is_required() {
    let mut routes = devices();
    let features = json!({"phone":{"files":true}, "desk":{"files":true,"browser":true}, "worker":{"terminal":true}});
    let select = |route: Value| serde_json::from_value::<TaskRoute>(route).unwrap()
        .select(&routes, "worker", &features, || Ok("desk".into()));
    assert_eq!(select(json!({})).unwrap(), "phone");
    assert_eq!(select(json!({"capability":"files"})).unwrap(), "phone");
    assert_eq!(select(json!({"capability":"terminal"})).unwrap(), "worker");
    assert_eq!(select(json!({"capability":"browser"})).unwrap(), "desk");
    assert_eq!(select(json!({"platform":"linux"})).unwrap(), "worker");
    assert!(select(json!({"nodeId":"phone", "capability":"browser"})).is_err());
    assert!(select(json!({"nodeId":"missing"})).is_err());
    routes.nodes[1].canExecute = false;
    let pinned = TaskRoute { node_id: Some("desk".into()), ..Default::default() };
    assert!(pinned.select(&routes, "worker", &features, || unreachable!()).is_err());
}

fn report_plan() -> Value {
    json!({"kind":"plan","id":"report","title":"Daily report","steps":[
        {"key":"notes","title":"Notes","instruction":"Read local notes"},
        {"key":"web","title":"Page","instruction":"Read title","route":{"nodeId":"desk"}},
        {"key":"merge","title":"Combine","instruction":"Write digest","dependsOn":["notes","web"]}
    ]})
}

#[test]
fn immediate_retry_after_a_route_change_uses_the_original_device() {
    let phone = Fixture::new();
    let storage = phone.storage.as_ref();
    let mut command = json!({"kind":"run_now","id":"read-1","title":"Read",
        "instruction":"Read a report","route":{"capability":"files"}});
    let first = phone.workers.pin_immediate(storage, &command, "phone", |_| Ok("desk".into())).unwrap();
    assert_eq!(first.node_id.as_deref(), Some("phone"));
    assert_eq!(first.tool_node.as_deref(), Some("desk"));
    let restarted = Workers::default();
    assert_eq!(restarted.pin_immediate(storage, &command, "phone", |_| unreachable!()).unwrap(), first);
    command["instruction"] = json!("Different task");
    assert!(restarted.pin_immediate(storage, &command, "phone", |_| unreachable!()).is_err());
}

impl Fixture {
    fn plan(&self, input: Value) -> Result<Value, String> {
        self.workers.plan(self.storage.as_ref(), input, "phone", None, |route| {
            route.select(&devices(), "worker", &json!({}), || unreachable!())
        })
    }

    fn run_operation(&self, operation: &orchestration::Operation) -> Value {
        self.command(operation.command.clone())
    }

    fn complete_step(&self, summary: &str) {
        let session = self.claim();
        self.workers.finish(self.storage.as_ref(), &session.id, session.due,
            Some(RunOutcome::Completed { summary:summary.into() }), vec![]).unwrap();
        assert!(self.workers.pendingSummary(self.storage.as_ref()).unwrap().is_none());
    }
}

#[test]
fn invalid_plan_is_atomic_and_idempotent_admission_keeps_step_ids() {
    let phone = Fixture::new();
    for dependency in ["merge", "unknown", "notes"] {
        let mut plan = report_plan();
        plan["steps"][0]["dependsOn"] = json!([dependency]);
        assert!(phone.plan(plan).is_err());
    }
    let mut plan = report_plan();
    plan["steps"][2]["route"] = json!({"nodeId":"non-member"});
    assert!(phone.plan(plan).is_err());
    assert_eq!(phone.command(json!({"kind":"list"})), json!([]));
    let admitted = phone.plan(report_plan()).unwrap();
    assert_eq!(admitted, phone.plan(report_plan()).unwrap());
    assert_eq!(admitted[0]["steps"][0]["worker"], "phone");
    assert_eq!(admitted[0]["steps"][1]["worker"], "desk");
    assert!(!admitted.to_string().contains("Read local notes"));
    assert!(phone.workers.claim(phone.storage.as_ref(), Lane::Background, currentTimeMillis()).unwrap().is_none());
}

#[test]
fn fan_out_lost_receipt_restart_and_join_publish_only_the_final_result() {
    let mut phone = Fixture::new();
    let desk = Fixture::new();
    let storage = phone.storage.clone();
    let routes = devices();
    phone.plan(report_plan()).unwrap();
    let work = phone.workers.operations(storage.as_ref(), &routes).unwrap();
    assert_eq!(work.len(), 2);
    let local = phone.run_operation(&work[0]);
    phone.workers.receipt(storage.as_ref(), &work[0], Ok(local)).unwrap();
    let remote = desk.run_operation(&work[1]);
    phone.workers.receipt(storage.as_ref(), &work[1], Err("receipt lost".into())).unwrap();
    phone.complete_step("local notes");
    phone.workers = Workers::default();
    let retry = phone.workers.operations(storage.as_ref(), &routes).unwrap();
    assert_eq!(retry.len(), 2);
    assert_eq!(retry[1].command, work[1].command);
    assert_eq!(desk.run_operation(&retry[1]), remote);
    assert_eq!(desk.command(json!({"kind":"list"})).as_array().unwrap().len(), 1);
    phone.workers.receipt(storage.as_ref(), &retry[0], Ok(phone.run_operation(&retry[0]))).unwrap();
    phone.workers.receipt(storage.as_ref(), &retry[1], Ok(remote)).unwrap();
    let pending = phone.workers.operations(storage.as_ref(), &routes).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].worker, "desk");
    desk.complete_step("remote headline");
    phone.workers.receipt(storage.as_ref(), &pending[0], Ok(desk.run_operation(&pending[0]))).unwrap();
    let merge = phone.workers.operations(storage.as_ref(), &routes).unwrap();
    assert_eq!(merge.len(), 1);
    let input = merge[0].command["step"]["instruction"].as_str().unwrap();
    assert!(input.contains("local notes") && input.contains("remote headline"));
    phone.run_operation(&merge[0]);
    phone.complete_step("final report");
    phone.workers.receipt(storage.as_ref(), &merge[0], Ok(phone.run_operation(&merge[0]))).unwrap();
    assert!(phone.workers.operations(storage.as_ref(), &routes).unwrap().is_empty());
    let (id, due, summary, success) = phone.workers.pendingSummary(storage.as_ref()).unwrap().unwrap();
    assert!(success && summary.displayText().contains("final report"));
    assert!(!summary.displayText().contains("remote headline"));
    phone.workers.recordRunState(storage.as_ref(), &id, due, RunState::Completed).unwrap();
    assert!(phone.workers.operations(storage.as_ref(), &routes).unwrap().is_empty());
    assert!(phone.workers.pendingSummary(storage.as_ref()).unwrap().is_none());
    let mut revision = preceding_result(&[summary]).unwrap();
    revision.as_object_mut().unwrap().remove("worker");
    revision["kind"] = json!("revise");
    revision["text"] = json!("Compare the two sources");
    let list = phone.command(revision);
    let parent = list.as_array().unwrap().iter().find(|row| row["id"] == id).unwrap();
    assert_eq!(parent["revisingPlan"], true);
    assert_eq!(parent["status"], "resuming");
    assert!(phone.workers.operations(storage.as_ref(), &routes).unwrap().is_empty());
    let session = phone.claim();
    assert_eq!(session.id, id);
    assert!(session.current().unwrap().context().contains("final report"));
    phone.workers.finish(storage.as_ref(), &id, due,
        Some(RunOutcome::Completed { summary: "Compared both sources".into() }), vec![]).unwrap();
    phone.workers.recordRunState(storage.as_ref(), &id, due, RunState::Completed).unwrap();
    phone.command(json!({"kind":"remove", "id":id}));
    let clear = phone.workers.operations(storage.as_ref(), &routes).unwrap();
    assert_eq!(clear.len(), 3);
    for step in clear {
        let executor = if step.worker == "desk" { &desk } else { &phone };
        let result = executor.run_operation(&step);
        phone.workers.receipt(storage.as_ref(), &step, Ok(result)).unwrap();
    }
    assert!(phone.workers.operations(storage.as_ref(), &routes).unwrap().is_empty());
    assert_eq!(phone.command(json!({"kind":"list"})), json!([]));
    assert!(desk.workers.manage(desk.storage.as_ref(), work[1].command.clone()).is_err());
}

#[test]
fn offline_step_waits_and_cancel_wins_even_if_the_dispatch_receipt_was_lost() {
    let phone = Fixture::new();
    let storage = phone.storage.as_ref();
    let plan = phone.plan(report_plan()).unwrap();
    let mut routes = devices();
    routes.nodes[1].reachable = false;
    let work = phone.workers.operations(storage, &routes).unwrap();
    assert_eq!(work.len(), 1);
    assert_eq!(work[0].worker, "phone");
    assert_eq!(phone.command(json!({"kind":"list"}))[0]["steps"][1]["status"], "waiting_device");
    phone.command(json!({"kind":"cancel","id":"report","dueAt":plan[0]["dueAt"]}));
    assert!(!phone.workers.can_send(storage, &work[0]).unwrap());
    let stop = phone.workers.operations(storage, &routes).unwrap();
    assert!(phone.workers.can_send(storage, &stop[0]).unwrap());
    assert_eq!(stop.len(), 1);
    let cancelled = phone.run_operation(&stop[0]);
    assert_eq!(cancelled["status"], "cancelled");
    assert_eq!(phone.run_operation(&work[0])["status"], "cancelled");
    phone.workers.receipt(storage, &stop[0], Ok(cancelled)).unwrap();
    routes.nodes[1].reachable = true;
    assert!(phone.workers.operations(storage, &routes).unwrap().is_empty());
    assert_eq!(phone.command(json!({"kind":"list"}))[0]["status"], "cancelled");
    assert!(phone.workers.claim(storage, Lane::Background, currentTimeMillis()).unwrap().is_none());
}

#[test]
fn concurrent_immediate_claims_and_recovery_are_exclusive() {
    use futures_util::FutureExt;
    let f = Fixture::new();
    f.task("one");
    f.task("two");
    let signalled = || f.workers.signal(Lane::Background).notified().now_or_never().is_some();
    assert!(signalled());
    let one = f.claim();
    assert!(signalled());
    let two = f.claim();
    assert!(!signalled());
    assert_ne!(one.id, two.id);
    let restarted = Workers::default();
    let claim = || restarted.claim(f.storage.as_ref(), Lane::Background, currentTimeMillis()).unwrap();
    let a = claim().unwrap();
    let b = claim().unwrap();
    assert_ne!(a.schedule.spec.id, b.schedule.spec.id);
    assert!(a.active.is_none() && b.active.is_none() && claim().is_none());
}

#[test]
fn one_message_cannot_rebind_after_an_unknown_delivery() {
    let f = Fixture::new();
    let storage = f.storage.as_ref();
    let mut identity = operit_providers::chat::EnhancedAIService::MossDispatchIdentity {
        call_id: "c1".into(), user_timestamp: Some(42), turn_id: Some("submission".into()), browser: None,
        task_id: "a".into(), kind: "run_now".into(),
    };
    Workers::bind_dispatch(storage, "run_now", "a", "desk", &identity).unwrap();
    identity.call_id = "retry".into();
    Workers::bind_dispatch(storage, "run_now", "a", "desk", &identity).unwrap();
    assert!(Workers::bind_dispatch(storage, "run_now", "a", "phone", &identity).is_err());
    identity.task_id = "b".into();
    assert!(Workers::bind_dispatch(storage, "run_now", "b", "desk", &identity).is_err());
    identity.kind = "plan".into();
    assert!(Workers::bind_dispatch(storage, "plan", "b", "desk", &identity).is_err());
    identity.turn_id = Some("new-message".into());
    Workers::bind_dispatch(storage, "plan", "b", "desk", &identity).unwrap();
}

#[test]
fn retry_updates_one_message_and_long_revisions_read_only_the_last_attempt() {
    let f = Fixture::new();
    let storage = f.storage.as_ref();
    f.task("report");
    let initial = f.claim();
    let due = initial.due;
    let mut timestamp = None;
    for job in 0..2 {
        if job > 0 { assert_eq!(f.claim().due, due); }
        f.workers.finish(storage, "report", due, Some(RunOutcome::Failed { error:"timeout".into() }),
            vec![MessagePart::markdown("old".into(), 0, "old text".into())]).unwrap();
        let (_, _, msg, success) = f.workers.pendingSummary(storage).unwrap().unwrap();
        assert!(!success);
        assert_eq!(*timestamp.get_or_insert(msg.timestamp), msg.timestamp);
        f.workers.recordRunState(storage,"report",due, RunState::Failed).unwrap();
        let list = f.command(json!({"kind":"list"}));
        f.command(json!({"kind":"resume","id":"report","dueAt":due,"revision":list[0]["revision"]}));
    }
    let current = f.claim();
    let answer = "一段完整的结论。".repeat(300);
    let parts = vec![MessagePart::markdown("new".into(), 0, answer.clone())];
    f.workers.finish(storage, "report", current.due,
        Some(RunOutcome::Completed {summary:finalSummary(&parts).unwrap()}), parts).unwrap();
    let (_, _, msg, success) = f.workers.pendingSummary(storage).unwrap().unwrap();
    assert!(success);
    assert_eq!(Some(msg.timestamp), timestamp);
    f.workers.recordRunState(storage,"report",due,RunState::Completed).unwrap();
    let list = f.command(json!({"kind":"list"}));
    assert_eq!(list[0]["hasFullAnswer"], true);
    assert!(!list.to_string().contains(&answer));
    let query = json!({"kind":"full_answer","id":"report","dueAt":due,"revision":list[0]["revision"]});
    assert_eq!(f.command(query.clone())["text"], answer);
    let revision = json!({"kind":"revise","id":"report","dueAt":due,
        "revision":list[0]["revision"],"text":"Use the latest data"});
    f.command(revision);
    assert!(f.workers.manage(storage, query).is_err());
}

#[test]
fn restricted_peer_cannot_control_an_external_task_by_guessing_its_id() {
    let f = Fixture::new();
    let storage = f.storage.as_ref();
    let create = json!({"kind":"run_now", "id":"external", "title":"Review", "instruction":"private body",
        "route":{"nodeId":"worker", "externalAgent":{"id":"notes", "version":"f".repeat(64)}}});
    let list = f.command(create);
    let due = list[0]["dueAt"].as_i64().unwrap();
    for command in [
        json!({"kind":"cancel","id":"external","dueAt":due, "_restrictExternal":true}),
        json!({"kind":"reply","id":"external","dueAt":due,"revision":"r","requestId":"q",
            "text":"hello", "_restrictExternal":true}),
        json!({"kind":"remove","id":"external","_restrictExternal":true}),
    ] {
        let error = f.workers.manage(storage, command).unwrap_err();
        assert!(error.contains("外部任务"));
    }
    let remote = f.command(json!({"kind":"list", "_restrictExternal":true}));
    assert_eq!(remote[0]["status"], "queued");
    assert_eq!(remote[0]["snapshot"], true);
    assert!(remote[0].get("instruction").is_none());
    assert_eq!(f.command(json!({"kind":"list"}))[0]["instruction"], "private body");
    f.task("ordinary");
    let ordinary_due = f.command(json!({"kind":"list"}))[1]["dueAt"].clone();
    let result = f.command(json!({"kind":"cancel","id":"ordinary","dueAt":ordinary_due,"_restrictExternal":true}));
    assert_eq!(result[1]["status"], "cancelled");
    assert!(result[0].get("instruction").is_none());
}

#[test]
fn closed_work_does_not_block_new_tasks_and_a_full_queue_can_still_yield_the_foreground() {
    let mut tasks = Vec::new();
    let spec = |i: usize| ScheduleSpec {
        id: format!("q-{i}"), title: "Test".into(), instruction: "read".into(),
        firstRunAt: 42, intervalMinutes: None,
    };
    for i in 0..MAX_TASKS { addTask(&mut tasks, spec(i), true, 42).unwrap(); }
    assert!(addTask(&mut tasks, spec(MAX_TASKS), true, 42).is_err());
    let handoff = Schedule::handoff(spec(MAX_TASKS + 1)).unwrap();
    assert!(!handoff.enabled && handoff.nextRunAt.is_none());
    tasks[0].cancel(42, 43).unwrap();
    addTask(&mut tasks, spec(MAX_TASKS), true, 44).unwrap();
    assert_eq!(tasks.len(), MAX_TASKS + 1);
    assert!(matches!(tasks[0].lastRun.as_ref().unwrap().state, RunState::Cancelled));
    assert!(addTask(&mut tasks, spec(0), true, 45).is_ok());
    assert_eq!(tasks.len(), MAX_TASKS + 1);
}

#[test]
fn policy_limits_and_scheduling_priority_survive_reopening() {
    let f = Fixture::new();
    let storage = f.storage.as_ref();
    let set = |limit:usize,revision:&str| f.workers.execution_policy(storage, &json!({
        "kind":"set_execution_policy","policy":{"revision":revision,"maxConcurrent":limit,
            "maxSteps":5,"allowedTools":["read_file"],"model":{"providerId":"p","modelId":"m"}}
    }), vec![json!({"providerId":"p","modelId":"m"})], vec!["read_file".into()]);
    assert!(set(11,"initial").is_err());
    let updated = set(10, "initial").unwrap();
    assert!(set(2,"initial").is_err());
    assert_eq!(updated["maxConcurrent"], 10);
    let summary = f.workers.execution_policy_summary(storage).unwrap();
    assert_eq!(summary, json!({
        "readOnly": true, "maxConcurrent": 10, "maxSteps": 5, "running": 0,
        "restricted": true, "allowedCount": 1,
        "model": {"providerId": "p", "modelId": "m"}
    }));
    for index in 0..11 {
        f.command(json!({"kind":"run_now","id":format!("task-{index}"),"title":"test","instruction":"read",
            "route":{"priority":if index == 10 { 1 } else { 0 }, "maxSteps":8}}));
    }
    let first = f.claim();
    assert_eq!(first.id,"task-10");
    assert_eq!(first.active.step_limit,5);
    assert!(first.active.policy.permits("read_file"));
    assert!(!first.active.policy.permits("write_file"));
    let mut options = SendMessageOptions::new();
    first.active.policy.configure(&TaskRoute::default(), &mut options).unwrap();
    assert_eq!(options.chatModelIdOverride.as_deref(),Some("m"));
    for _ in 1..10 { f.claim(); }
    assert_eq!(f.workers.execution_policy_summary(storage).unwrap()["running"], 10);
    assert!(f.workers.claim(storage, Lane::Background, currentTimeMillis()).unwrap().is_none());
    f.settle(&first);
    assert!(f.workers.claim(storage, Lane::Background, currentTimeMillis()).unwrap().is_some());
    assert_eq!(Policy::read(storage).unwrap().max_concurrent,10);
}

#[test]
fn twenty_parallel_steps_share_two_inspections_and_never_redispatch_a_lost_status_read() {
    let phone = Fixture::new();
    let desk = Fixture::new();
    let linux = Fixture::new();
    let storage = phone.storage.as_ref();
    let steps: Vec<_> = (0..20).map(|i| json!({
        "key":format!("work-{i}"), "title":"Read", "instruction":"Check",
        "route":{"nodeId":if i<10 {"desk"} else {"worker"}}
    })).collect();
    phone.plan(json!({"kind":"plan","id":"audit","title":"Checks","steps":steps})).unwrap();
    let work = phone.workers.operations(storage, &devices()).unwrap();
    assert_eq!(work.len(), 20);
    for (node,worker) in [("desk",&desk),("worker",&linux)] {
        let mut ids = Vec::new();
        for op in work.iter().filter(|op| op.worker == node) {
            let response = worker.run_operation(op);
            ids.push(op.id.clone());
            phone.workers.receipt(storage, op, Ok(response)).unwrap();
        }
        assert_eq!(ids.len(), 10);
        let view = worker.command(json!({"kind":"inspect_steps","ids":ids}));
        assert_eq!(view.as_object().unwrap().len(),10);
        assert!(ids.iter().all(|id| view[id.as_str()]["group"]["planId"] == "audit"));
    }
    let inspect = phone.workers.operations(storage, &devices()).unwrap();
    assert_eq!(inspect.len(), 20);
    phone.workers.receipt(storage, &inspect[0], Err("timeout".into())).unwrap();
    assert!(phone.workers.operations(storage, &devices()).unwrap().iter()
        .all(|op| op.command["kind"] == "inspect"));
}

#[test]
fn paused_plan_holds_dispatch_and_cancel_closes_a_failed_step() {
    let phone = Fixture::new();
    let storage = phone.storage.as_ref();
    let request = phone.plan(report_plan()).unwrap();
    let pause = json!({"kind":"pause","id":"report","dueAt":request[0]["dueAt"],
        "revision":request[0]["revision"]});
    let paused = phone.command(pause.clone());
    assert!(phone.workers.operations(storage, &devices()).unwrap().is_empty());
    assert!(phone.workers.manage(storage, pause).is_err());
    phone.command(json!({"kind":"resume","id":"report","dueAt":request[0]["dueAt"],
        "revision":paused[0]["revision"]}));
    let work = phone.workers.operations(storage, &devices()).unwrap();
    let job = phone.run_operation(&work[0]);
    let running = phone.claim();
    phone.settle(&running);
    let failed = phone.run_operation(&work[0]);
    assert_eq!(failed["status"], "failed");
    phone.workers.receipt(storage, &work[0], Ok(failed)).unwrap();
    let list = phone.command(json!({"kind":"list"}));
    assert_eq!(list[0]["status"], "blocked");
    phone.command(json!({"kind":"cancel","id":"report","dueAt":request[0]["dueAt"]}));
    let stop = phone.workers.operations(storage, &devices()).unwrap();
    let closed = phone.run_operation(&stop[0]);
    assert_eq!(closed["status"], "cancelled");
    phone.workers.receipt(storage, &stop[0], Ok(closed)).unwrap();
    phone.workers.receipt(storage, &work[0], Ok(job)).unwrap();
    assert!(phone.workers.manage(storage, json!({"kind":"resume","id":running.id,
        "dueAt":running.due,"revision":list[1]["revision"]})).is_err());
    assert_eq!(phone.command(json!({"kind":"list"}))[0]["steps"][0]["status"], "cancelled");
}
