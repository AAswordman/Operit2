use super::*;
use operit_tools::tools::ToolResultDataClasses::stringResultData;

type Event = (MessagePart, ToolResult, MessagePart);

fn event(name: &str, input: &str, body: &str, error: Option<&str>) -> Event {
    let parameters = match name {
        MOSS_SCHEDULE_TOOL_NAME => BTreeMap::from([("command".into(), input.to_owned())]),
        "package_wait" => BTreeMap::from([("timeout_ms".into(), input.to_owned())]),
        _ => BTreeMap::from([("input".into(), input.to_owned())]),
    };
    let call = MessagePart::toolCall("part".into(), 0, "id".into(), name.into(), parameters);
    let result = ToolResult {
        toolName: name.into(), success: error.is_none(), result: stringResultData(body),
        error: error.map(str::to_owned),
    };
    let part = ConversationMarkupManager::toolResultPart("id".into(), &result, &result, None);
    (call, result, part)
}

fn observe(progress: &mut Progress, scope: MossScope, items: Vec<Event>) -> Option<Stop> {
    let mut calls = Vec::new();
    let mut results = Vec::new();
    let mut parts = Vec::new();
    for (i, (mut call, result, mut part)) in items.into_iter().enumerate() {
        let id = format!("call-{i}");
        call.toolCallId = Some(id.clone());
        part.toolCallId = Some(id);
        calls.push(call);
        results.push(result);
        parts.push(part);
    }
    progress.observe(scope, Default::default(), &calls, &results, &mut parts)
}

#[test]
fn completed_one_shots_ignore_transport_handles_but_preserve_device_and_output() {
    fn run(i: usize, node: &str, output: &str, done: bool) -> Event {
        let name = "execute_in_terminal_session";
        let body = json!({
            "nodeId":node,"sessionId":format!("terminal://{node}/launch-{i}"),
            "state":if done {"completed"} else {"running"},
            "sessionState":if done {"closed"} else {"running"},
            "timedOut":!done,"exitCode":if done {Some(0)} else {None},
            "output":output,"truncated":false,
        });
        let (_,result,part) = event(name, "", &body.to_string(), None);
        let call = MessagePart::toolCall("p".into(),0,"c".into(),name.into(),BTreeMap::from([
            ("one_shot".into(),"true".into()), ("command".into(),"read manual".into()),
            ("timeout_ms".into(), i.to_string()), ("node_id".into(),format!("alias-{i}")),
        ]));
        (call,result,part)
    }
    let mut guard = Progress::default();
    for i in 0..3 {
        let stop = observe(&mut guard, MossScope::Foreground, vec![run(i,"desk","same",true)]);
        assert_eq!(stop.is_some_and(Stop::summarize_evidence), i == 2);
    }
    assert!(observe(&mut guard, MossScope::Foreground, vec![run(3,"lab","same",true)]).is_none());
    assert!(observe(&mut guard, MossScope::Foreground, vec![run(4,"lab","changed",true)]).is_none());
    for i in 5..10 {
        assert!(observe(&mut guard, MossScope::Foreground, vec![run(i,"desk","same",false)]).is_none());
    }
    assert_eq!(guard.stagnant, 0);
}

#[test]
fn clocks_and_wait_duration_do_not_restart_a_wait_budget() {
    for (scope, count) in [(MossScope::Foreground, 2), (MossScope::Background, 3)] {
        let mut progress = Progress::default();
        for i in 1..=count {
            let body = json!({"execution_id":"job", "status":"running", "current_time":i}).to_string();
            let item = event("package_wait", &(i * 100).to_string(), &body, None);
            let stopped = observe(&mut progress, scope, vec![item]);
            assert_eq!(stopped.is_some(), i == count);
            if let Some(stop) = stopped {
                assert_eq!(stop.outcome, Outcome::Pending);
                assert!(stop.message(false).contains("可能仍在运行"));
            }
        }
    }
}

#[test]
fn package_output_pages_and_completion_are_progress_even_with_one_execution_id() {
    let mut progress = Progress::default();
    for i in 0..24 {
        let body = json!({"execution_id":"job","status":"running",
            "output":[{"offset":i * 100,"value":"chunk"}],"has_more_output":true}).to_string();
        assert!(observe(&mut progress, MossScope::Foreground,
            vec![event("package_wait", "50", &body, None)]).is_none());
    }
    let response = event("package_wait", "50", r#"{"execution_id":"job","status":"completed","result":"ok"}"#, None);
    assert!(observe(&mut progress, MossScope::Foreground, vec![response]).is_none());
    assert_eq!(progress.stagnant, 0);
}

#[test]
fn observing_a_failed_search_is_not_a_successful_empty_search() {
    let mut progress = Progress::default();
    let body = r#"{"execution_id":"x","tool_name":"engine:search","status":"failed","error":"failed to start"}"#;
    let (call, result, mut part) = event("package_wait", "5", body, None);
    assert!(result.success);
    let original = part.content.clone();
    assert!(progress.observe(MossScope::Foreground, Default::default(), &[call], &[result],
        std::slice::from_mut(&mut part)).is_none());
    assert_eq!(part.content, original);
    let model: Value = serde_json::from_str(&part.attributes["model_content"]).unwrap();
    assert_eq!(model["status"], "failed");
    assert!(model["mossDiagnostic"].as_str().unwrap().contains("start_failed"));
    let stop = observe(&mut progress, MossScope::Foreground, vec![event("package_wait", "100", body, None)]).unwrap();
    assert!(stop.search && stop.message(false).contains("未成功启动"));
    let empty = event("engine:search", "news", r#"{"results":[]}"#, None);
    assert_eq!(outcome(&empty.1, &json!({"results":[]})), Outcome::EmptySearch);
    assert_eq!(outcome(&empty.1, &json!({"statusCode":403,"results":[]})), Outcome::Failed(Failure::WebAccess));
    assert_eq!(outcome(&empty.1, &json!({"statusCode":429})), Outcome::Failed(Failure::Transient));
    assert_eq!(outcome(&empty.1, &json!({"statusCode":504})), Outcome::Failed(Failure::Timeout));
    let file = event("read_file", "/config", body, None);
    assert_eq!(outcome(&file.1, &serde_json::from_str(body).unwrap()), Outcome::Evidence);
}

#[test]
fn repeated_lists_and_alternating_polling_stop_but_meaningful_changes_do_not() {
    let mut progress = Progress::default();
    let listing = |i| event(MOSS_SCHEDULE_TOOL_NAME,
        if i % 2 == 0 { r#"{"kind":"list","id":"job"}"# } else { r#"{"id":"job", "kind": "list"}"# },
        &json!({"observedAt":i,"nowUnixMs":1000+i,"schedules":[{"id":"job","elapsedMs":i,"status":"running"}]}).to_string(), None);
    for i in 0..3 {
        let stop = observe(&mut progress, MossScope::Foreground, vec![listing(i)]);
        assert_eq!(stop.is_some(), i == 2);
    }
    let mut progress = Progress::default();
    for i in 0..4 {
        let item = if i % 2 == 0 { listing(i) } else { event("list_core_nodes", "", "online", None) };
        assert_eq!(observe(&mut progress, MossScope::Foreground, vec![item]).is_some(), i == 3);
    }
    let mut progress = Progress::default();
    for i in 0..24 {
        let state = json!({"schedules":[{"id":"job","completedSteps":i}]}).to_string();
        let item = event(MOSS_SCHEDULE_TOOL_NAME, r#"{"kind":"list"}"#, &state, None);
        assert!(observe(&mut progress, MossScope::Foreground, vec![item]).is_none());
    }
}

#[test]
fn parameter_repairs_and_multiple_tools_are_measured_per_batch() {
    let mut progress = Progress::default();
    let invalid = |n| event("editor:run", &format!("arg-{n}"), "", Some("Invalid tool invocation: unknown field"));
    for i in 0..24 {
        let page = event("read_file", &format!("offset={}", i * 50), "same lines", None);
        assert!(observe(&mut progress, MossScope::Background, vec![invalid(1), page]).is_none());
    }
    let mut progress = Progress::default();
    for i in 0..3 {
        let result = observe(&mut progress, MossScope::Foreground, vec![invalid(i)]);
        assert_eq!(result.is_some(), i == 2);
    }
    let mut progress = Progress::default();
    assert!(observe(&mut progress, MossScope::Foreground, vec![invalid(1),invalid(1),invalid(1)]).is_none());
    let stopped = observe(&mut progress, MossScope::Foreground, vec![invalid(1)]).unwrap();
    assert_eq!(stopped.outcome, Outcome::Failed(Failure::Invalid));
    let mut repaired = Progress::default();
    assert!(observe(&mut repaired, MossScope::Foreground, vec![invalid(1)]).is_none());
    let ok = event("editor:run", "correct", "done", None);
    assert!(observe(&mut repaired, MossScope::Foreground, vec![ok]).is_none());
    assert_eq!(repaired.stagnant, 0);
}

#[test]
fn explicit_local_weather_asks_for_a_city_on_permission_failure_without_polling() {
    let mut progress = Progress::default();
    let intent = moss_interaction::Intent::read(Some(MossScope::Foreground), "查我这里的天气", &[]);
    let (call, result, part) = event("system_tools:get_device_location", "", "", Some("位置权限不足"));
    let stop = progress.observe(MossScope::Foreground, intent, &[call], &[result], &mut [part]).unwrap();
    assert!(progress.located && stop.message(false).contains("哪个城市"));
    assert_eq!(stop.outcome, Outcome::Failed(Failure::Permission));
}

#[test]
fn an_empty_warning_round_preserves_the_failed_search_cause() {
    let mut progress = Progress::default();
    let failed = event("engine:search", "query", "", Some("failed to start"));
    assert!(observe(&mut progress, MossScope::Foreground, vec![failed]).is_none());
    let reason = progress.no_answer(MossScope::Foreground).unwrap();
    assert!(reason.search && reason.message(false).contains("未成功启动"));
    let mut fresh = Progress::default();
    assert!(fresh.no_answer(MossScope::Foreground).is_none());
}

#[test]
fn typed_causes_do_not_equate_ambiguous_execution_with_a_successful_write() {
    for (message, class) in [
        ("Invalid tool invocation: timeout_ms must be an integer", Failure::Invalid),
        ("[session_not_registered]", Failure::Session), ("[cwd_invalid]", Failure::Invalid),
        ("[device_timeout]", Failure::Timeout), ("[permission_denied] permission denied", Failure::Permission),
        ("[nonzero_exit] exitCode=2", Failure::Command), ("connection reset", Failure::Transient),
        ("VFS root is a virtual directory", Failure::VirtualRoot),
        ("device offline", Failure::Offline),
    ] {
        assert_eq!(Failure::classify("", message), class, "{message}");
    }
    let settings = event(MOSS_SCHEDULE_TOOL_NAME, "{}", "", None);
    let mut reply = json!({"kind":"node_settings","action":"set_plugin","after":false,"verified":false});
    assert_eq!(outcome(&settings.1, &reply), Outcome::Failed(Failure::Unverified));
    reply["verified"] = json!(true);
    assert_eq!(outcome(&settings.1, &reply), Outcome::Evidence);
}

#[test]
fn unrelated_pending_executions_and_progressing_output_do_not_share_a_wait_budget() {
    let mut progress = Progress::default();
    for i in 1..12 {
        let body = json!({"execution_id":format!("job-{i}"),"status":"running"}).to_string();
        let item = event("package_wait", "0", &body, None);
        assert!(observe(&mut progress, MossScope::Foreground, vec![item]).is_none());
    }
    let idle = || event("package_wait", "0", r#"{"status":"idle"}"#, None);
    assert!(observe(&mut progress, MossScope::Foreground, vec![idle()]).is_none());
    assert_eq!(observe(&mut progress, MossScope::Foreground, vec![idle()]).unwrap().outcome, Outcome::Idle);
}

#[test]
fn transport_handles_are_not_new_search_evidence() {
    let mut progress = Progress::default();
    for i in 0..3 {
        let page = format!("GitHub search: total_count=1\nQuery: same\nrepo\nFull visit (VFS text with page header, use read_file or grep_code): /operitapp/data/temp/{i}.txt");
        let stop = observe(&mut progress, MossScope::Foreground, vec![event("visit_web", "url", &page, None)]);
        assert_eq!(stop.is_some(), i == 2);
    }
    let mut progress = Progress::default();
    for i in 0..3 {
        let page = format!("Visit key: handle-{i}\n\nSame source, same page");
        let stop = observe(&mut progress, MossScope::Foreground, vec![event("visit_web", "url", &page, None)]);
        assert_eq!(stop.is_some(), i == 2);
    }
    let mut progress = Progress::default();
    for i in 0..3 {
        let body = json!({"execution_id":format!("job-{i}"),"status":"running"}).to_string();
        let stop = observe(&mut progress, MossScope::Foreground, vec![event("engine:search", "query", &body, None)]);
        assert_eq!(stop.is_some(), i == 2);
    }
}

#[test]
fn virtual_visit_files_are_not_native_shell_paths() {
    use operit_tools::ToolExecutionManager::ToolParameter;
    let tool = |name: &str, command: &str| RuntimeAITool {
        name: name.into(),
        parameters: vec![ToolParameter { name: "command".into(), value: command.into() }],
    };
    let guard = Progress::default();
    for name in ["execute_in_terminal_session", "execute_hidden_terminal_command"] {
        for path in ["/operitapp/data/temp/visit_web/a.txt", r"C:\operitapp\data\temp\visit_web\a.txt"] {
            assert!(guard.skip(&tool(name, &format!("cat {path}"))).unwrap().contains("read_file"));
        }
        assert!(guard.skip(&tool(name, "cat ./visit_web/a.txt")).is_none());
    }
    assert!(guard.skip(&tool("read_file", "/operitapp/data/temp/visit_web/a.txt")).is_none());
}

#[test]
fn limited_api_cannot_repeat_in_the_same_batch_or_block_other_origins() {
    use operit_tools::ToolExecutionManager::ToolParameter;
    let visit = |url: &str| RuntimeAITool {
        name: "visit_web".into(),
        parameters: vec![ToolParameter { name: "url".into(), value: url.into() }],
    };
    let mut guard = Progress::default();
    let api = visit("https://api.example.org/search?q=one");
    let (_, failure, _) = event("visit_web", "", "", Some("WEB_RATE_LIMITED: HTTP 403"));
    guard.record_background(&api, &failure);
    assert_eq!(outcome(&failure, &Value::Null), Outcome::Failed(Failure::RateLimit));
    assert!(guard.skip(&visit("https://api.example.org/another")).is_some());
    assert!(guard.skip(&visit("https://example.org/another")).is_none());
    assert!(guard.skip(&visit("https://api.example.org:8443/another")).is_none());
    assert!(Progress::default().skip(&api).is_none());
}

#[test]
fn research_deduplicates_successful_reads_without_losing_other_pages() {
    use operit_tools::ToolExecutionManager::ToolParameter;
    let call = |name: &str, values: &[(&str, &str)]| RuntimeAITool {
        name: name.into(),
        parameters: values.iter().map(|(name, value)| ToolParameter {
            name: (*name).into(), value: (*value).into(),
        }).collect(),
    };
    let mut guard = Progress { research: true, ..Default::default() };
    let first = call("visit_web", &[("url","https://example.org/search?q=agent&page=1")]);
    let (_, success, _) = event("visit_web", "", "search results", None);
    guard.record_background(&first, &success);
    assert!(guard.skip(&first).unwrap().contains("RESEARCH_READ_ALREADY_COMPLETED"));
    assert!(guard.skip(&call("visit_web", &[("url","https://example.org/search?q=agent&page=2")])).is_none());
    let path = "/operitapp/data/temp/visit_web/report.txt";
    let first = call("read_file_part", &[("path",path),("start_line","1"),("end_line","20")]);
    let (_, success, _) = event("read_file_part", "", "first page", None);
    guard.record_background(&first, &success);
    assert!(guard.skip(&first).is_some());
    assert!(guard.skip(&call("read_file_part", &[("path",path),("start_line","21"),("end_line","40")])).is_none());
}

#[test]
fn unrelated_reads_do_not_reset_repeated_hidden_terminal_timeouts() {
    let mut guard = Progress::default();
    let command = RuntimeAITool { name:"execute_hidden_terminal_command".into(), parameters:vec![] };
    let page = RuntimeAITool { name:"visit_web".into(), parameters:vec![] };
    let (_, timeout, _) = event(&command.name, "", "", Some("[timeout] Hidden command exceeded its execution deadline"));
    for index in 0..3 {
        assert!(guard.skip(&command).is_none());
        guard.record_background(&command, &timeout);
        guard.record_background(&page, &event(&page.name, "", "OK", None).1);
        if index < 2 {
            guard.record_background(&command, &event(&command.name, "", "OK", None).1);
        }
    }
    assert!(guard.skip(&command).is_some());
    assert!(guard.skip(&page).is_none());
    assert_eq!(Failure::classify("", "拒绝访问。 (os error 5)"), Failure::Permission);
}
