use super::*;
use crate::runtime_support::RuntimeCoreNodeStatus;
use crate::tools::DeviceTools::result_to_js;

fn state() -> RuntimeCoreNodeRouteState {
    RuntimeCoreNodeRouteState {
        currentNodeId: "core-local".into(),
        nodes: [("core-local","mine"), ("core-far","desk")].into_iter().map(|(id, name)| RuntimeCoreNodeStatus {
            nodeId: id.into(), displayName: name.into(), userName: String::new(),
            platform: String::new(), model: String::new(), reachable: true, canExecute: true,
            relayHops: None, relayPath: None,
        }).collect(),
    }
}

fn call(name: &str, args: Value) -> ToolCall {
    ToolCall { name: name.into(), parameters: serde_json::from_value(args).unwrap() }
}

fn model(result: &ToolResult) -> Value { result.result.modelData().toBusinessValue() }

#[test]
fn session_handles_route_once_and_keep_raw_legacy_ids_local() {
    assert_eq!(split_handle("raw-id").unwrap(), (None, "raw-id"));
    for bad in ["", " terminal://desk/1", "terminal://", "terminal:///id", "terminal://desk/"] {
        assert!(split_handle(bad).is_err(), "{bad}");
    }
    let routes = state();
    let request = call("execute_in_terminal_session", json!({
        "session_id":"terminal://core-far/session-1", "timeout_ms":350000, "command":"pwd"
    }));
    let route = Route::parse(&request, true).unwrap();
    let target = route.target(&routes).unwrap();
    assert_eq!(target, "core-far");
    let remote = route.remote_request(target).unwrap();
    let device = remote.device.unwrap();
    assert_eq!(device.node_id, target);
    assert!(device.timeout_ms > 350000);
    assert_eq!(remote.parameters["session_id"], "session-1");
    assert_eq!(remote.parameters["timeout_ms"], 350000);
    assert_eq!(remote.parameters["command"], "pwd");
    assert!(!remote.parameters.contains_key("node_id"));
    let received = Route::parse(&ToolCall { name: remote.tool_name, parameters: remote.parameters }, false).unwrap();
    assert!(received.project);
    assert!(received.selector.is_none() && received.owner.is_none());
    assert!(!received.call.parameters.contains_key("result_format"));
}

#[test]
fn forged_or_unavailable_session_targets_do_not_select_a_different_device() {
    let mut routes = state();
    let select = |node: &str| Route::parse(&call("get_terminal_session_screen", json!({
        "session_id":"terminal://core-far/id", "node_id":node
    })), true).unwrap();
    assert!(select("mine").target(&routes).unwrap_err().contains("session_node_mismatch"));
    assert_eq!(select("desk").target(&routes).unwrap(), "core-far");
    assert!(select("unknown").target(&routes).unwrap_err().contains("node_unknown"));
    assert!(select("core-").target(&routes).unwrap_err().contains("node_ambiguous"));
    routes.nodes[1].reachable = false;
    assert!(select("desk").target(&routes).unwrap_err().contains("node_unreachable"));
    routes.nodes[1].canExecute = false;
    assert!(select("desk").target(&routes).unwrap_err().contains("node_unsupported"));
}

#[test]
fn closures_are_bounded_shared_per_host_and_never_reopen_a_session() {
    let tools = StandardTerminalTools::new(None);
    let reader = tools.clone();
    let other = StandardTerminalTools::new(None);
    let screen_request = AITool { name:"get_terminal_session_screen".into(), parameters:vec![
        crate::ToolExecutionManager::ToolParameter { name:"session_id".into(), value:"id".into() },
    ]};
    tools.record_close("id", false, Some(7));
    let screen = reader.getSessionScreen(&screen_request);
    let error = screen.error.unwrap();
    assert!(error.contains("[session_closed]") && error.contains("exitCode=7"));
    assert!(reader.inputInSession(&screen_request).error.unwrap().contains("[session_closed]"));
    assert!(other.ensure_not_closed("id").is_ok());
    assert!(other.session_error("id", "Terminal session is not registered: id".into()).contains("session_not_registered"));
    for i in 0..128 { tools.record_close(&format!("id-{i}"), true, None); }
    assert!(tools.ensure_not_closed("id").is_ok());
    assert!(tools.ensure_not_closed("id-127").unwrap_err().contains("idle close"));
    tools.closed.opened("id-127");
    assert!(tools.ensure_not_closed("id-127").is_ok());
}

#[test]
fn hidden_command_exit_timeout_and_interactive_wait_have_distinct_receipts() {
    for (code, timed, state) in [(0, false, "completed"), (23, false, "nonzero_exit"), (-1, true, "timeout")] {
        let output = "雪".repeat(4000);
        let mut result = ToolResult {
            toolName:"execute_hidden_terminal_command".into(), success:true, error:None,
            result:ToolResultData::HiddenTerminalCommandResultData(HiddenTerminalCommandResultData {
                command:"do not echo command".into(), executorKey:"default".into(), platform:"fixture".into(),
                terminal:TerminalImplementation::Native, terminalType:TerminalType::Bash,
                output, exitCode:code, timedOut:timed,
            }),
        };
        project(&mut result, "core-far", None, false);
        let value = model(&result);
        assert_eq!(value["state"], state);
        assert_eq!(value["truncated"], true);
        assert_eq!(value["totalBytes"], 12000);
        assert!(value["returnedBytes"].as_u64().unwrap() <= OUTPUT_BYTES as u64);
        assert!(value.get("command").is_none() && value.get("sessionId").is_none());
        assert_eq!(value["exitCode"].is_null(), timed);
        assert_eq!(result.success, !timed && code == 0);
        assert!(BuiltinToolName::ExecuteHiddenTerminalCommand.accepts_runtime_result(&result.result));
        let peer = peer_result("execute_hidden_terminal_command", "core-far", true, result_to_js(result)).unwrap();
        assert_eq!(model(&peer), value);
    }
    assert_eq!(command_state(-1, true, true), "running");
    let mut tail = format!("{}ok", "雪".repeat(2000));
    assert_eq!(clip(&mut tail, SCREEN_BYTES, true), 6002);
    assert!(tail.ends_with("ok") && tail.len() <= SCREEN_BYTES);
}

#[test]
fn program_checks_have_a_short_deadline_and_revision_survives_a_remote_launch() {
    let query = call("get_terminal_info", json!({"node_id":"desk","check_programs":"convert"}));
    let request = Route::parse(&query, true).unwrap().remote_request("core-far").unwrap();
    assert_eq!(request.device.unwrap().timeout_ms, 4500);
    assert!(!request.parameters.contains_key("command"));
    let launch = call("execute_in_terminal_session", json!({"command":"convert --version",
        "one_shot":true,"node_id":"desk","moss_profile_revision":"7"}));
    let route = Route::parse(&launch, true).unwrap();
    assert_eq!(route.profile_revision, Some(7));
    assert!(!route.call.parameters.contains_key("moss_profile_revision"));
    let sent = route.remote_request("core-far").unwrap();
    let received = Route::parse(&ToolCall {
        name:sent.tool_name, parameters:sent.parameters,
    }, false).unwrap();
    assert_eq!(received.profile_revision, Some(7));
    assert!(received.selector.is_none());
    assert!(!received.call.parameters.contains_key("moss_profile_revision"));
}

#[test]
fn observation_reports_actual_exit_and_never_echoes_a_command() {
    for (timed, code, state) in [(true, -1, "running"), (false, 0, "completed"), (false, 9, "nonzero_exit")] {
        let mut result = ToolResult {
            toolName:"get_terminal_session_screen".into(), success:true, error:None,
            result:observation(TerminalCommandResultData {
                sessionId:"one".into(), command:"private".into(), platform:"fixture".into(),
                terminal:TerminalImplementation::Native, terminalType:TerminalType::Bash,
                output:format!("{}tail", "a".repeat(6000)), exitCode:code, timedOut:timed,
            }),
        };
        project(&mut result, "core-far", Some("one"), false);
        let value = model(&result);
        assert_eq!(value["sessionId"], "terminal://core-far/one");
        assert_eq!(value["state"], state);
        assert_eq!(value["exitCode"], json!((!timed).then_some(code)));
        assert!(value["content"].as_str().unwrap().ends_with("tail"));
        assert_eq!(value["truncated"], true);
        assert!(!value.to_string().contains("private"));
        let peer = peer_result("get_terminal_session_screen", "core-far", true, result_to_js(result)).unwrap();
        assert_eq!(model(&peer), value);
    }
}

#[test]
fn explicit_one_shot_routes_without_a_reusable_handle() {
    let request = call("execute_in_terminal_session", json!({
        "command":"printf test", "one_shot":true, "timeout_ms":60000, "node_id":"desk"
    }));
    let route = Route::parse(&request, true).unwrap();
    let routes = state();
    let target = route.target(&routes).unwrap();
    let remote = route.remote_request(target).unwrap();
    assert_eq!(remote.device.unwrap().node_id, "core-far");
    assert_eq!(remote.parameters["one_shot"], true);
    assert!(!remote.parameters.contains_key("session_id"));
    let received = Route::parse(&ToolCall {
        name: remote.tool_name, parameters: remote.parameters,
    }, false).unwrap();
    assert!(received.one_shot && received.project);
    assert!(received.selector.is_none() && received.owner.is_none());

    for name in ["execute_hidden_terminal_command", "create_terminal_session", "execute_in_terminal_session_streaming"] {
        assert!(Route::parse(&call(name, json!({"one_shot":true})), true).is_err());
    }
    assert!(Route::parse(&call("execute_in_terminal_session", json!({
        "command":"x", "one_shot":true, "session_id":"terminal://core-far/user"
    })), true).is_err());
}

#[test]
fn one_shot_requires_a_matching_new_process_before_cleanup() {
    let mut session = TerminalSessionInfo {
        sessionId: "private-id".into(), sessionName: "private-name".into(), platform: "linux".into(),
        terminal: "native".into(), terminalType: "bash".into(), isNewSession: true,
    };
    assert!(verify_private_session("private-name", &session).is_ok());
    assert!(verify_private_session("other", &session).is_err());
    session.isNewSession = false;
    assert!(verify_private_session("private-name", &session).is_err());
    session.isNewSession = true;
    session.sessionId.clear();
    assert!(verify_private_session("private-name", &session).is_err());
}

#[test]
fn one_shot_closure_is_confirmed_on_the_executor_not_inferred_from_exit() {
    for (code, pending, state) in [(0, false, "closed"), (4, false, "closed"), (-1, true, "running")] {
        let make = || ToolResult {
            toolName: "execute_in_terminal_session".into(), success: true, error: None,
            result: ToolResultData::TerminalCommandResultData(TerminalCommandResultData {
                command: "test".into(), sessionId: "private-id".into(), output: String::new(),
                platform: "linux".into(), terminal: TerminalImplementation::Native,
                terminalType: TerminalType::Bash, exitCode: code, timedOut: pending,
            }),
        };
        let mut retained = make();
        project(&mut retained, "core-far", None, false);
        assert!(model(&retained).get("sessionState").is_none());
        assert!(verify_one_shot_reply(&retained, "core-far").is_err());
        let mut result = make();
        project(&mut result, "core-far", None, true);
        let peer = peer_result("execute_in_terminal_session", "core-far", true, result_to_js(result)).unwrap();
        verify_one_shot_reply(&peer, "core-far").unwrap();
        assert!(verify_one_shot_reply(&peer, "wrong-node").is_err());
        assert_eq!(model(&peer)["sessionState"], state);
        assert_eq!(model(&peer)["exitCode"].is_null(), pending);
        assert_eq!(peer.success, pending || code == 0);
    }
}

#[test]
fn a_remote_program_check_returns_only_the_requested_facts() {
    let info = TerminalInfoResultData {
        defaultProfileId:"default".into(), profiles:Vec::new(), platform:"fixture".into(),
        terminal:TerminalImplementation::Native, terminalType:TerminalType::Bash, types:Vec::new(),
    };
    let mut result = ToolResult {
        toolName:"get_terminal_info".into(), success:true, error:None,
        result:program_receipt(info, 1, 7, vec!["renderer".into(), "transport".into()], false),
    };
    project(&mut result, "core-far", None, false);
    let peer = peer_result("get_terminal_info", "core-far", true, result_to_js(result)).unwrap();
    let view = model(&peer);
    assert_eq!(view["nodeId"], "core-far");
    assert_eq!(view["profileRevision"], 7);
    assert_eq!(view["checkedPrograms"], json!(["renderer", "transport"]));
    assert_eq!(view["programsAvailable"], false);
    for name in ["profiles", "types", "output", "command", "sessionId"] {
        assert!(view.get(name).is_none());
    }
}

#[test]
fn capabilities_report_only_real_registry_versions_and_preserve_the_display_type() {
    let data = TerminalInfoResultData {
        defaultProfileId:"saved".into(), profiles:Vec::new(), platform:"fixture".into(),
        terminal:TerminalImplementation::Native, terminalType:TerminalType::Bash, types:Vec::new(),
    };
    let mut result = ToolResult {
        toolName:"get_terminal_info".into(), success:true, error:None,
        result:capabilities(data, 1, 42),
    };
    project(&mut result, "core-far", None, false);
    assert_eq!(model(&result)["oneShotCommand"]["one_shot"], true);
    assert!(BuiltinToolName::GetTerminalInfo.accepts_runtime_result(&result.result));
    assert_eq!(model(&result)["profileRevision"], 42);
    assert_eq!(model(&result)["nodeId"], "core-far");
    assert_eq!(model(&result)["defaultProfileId"], "saved");
    assert!(peer_result("get_terminal_info", "different", true, result_to_js(result)).is_err());
}
