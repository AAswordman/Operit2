use super::probe::{check_command, parse_observation, probe_result};
use super::*;

fn directory() -> Directory {
    let nodes = [("phone", None), ("relay", Some(2)), ("desk", None), ("lab", None)]
        .into_iter()
        .map(|(id, hops)| RuntimeCoreNodeStatus {
            nodeId: id.into(),
            displayName: id.into(),
            userName: String::new(),
            platform: String::new(),
            model: String::new(),
            reachable: true,
            canExecute: true,
            relayHops: hops,
            relayPath: None,
        })
        .collect();
    Directory {
        routes: RuntimeCoreNodeRouteState { currentNodeId: "phone".into(), nodes },
        features: json!({
            "phone":{"terminal":true}, "desk":{"terminal":true}, "relay":{"terminal":true},
            "lab":{"terminal":false}
        }),
        cache: Default::default(),
    }
}

fn once(command: &str) -> ToolCall {
    ToolCall {
        name: "execute_in_terminal_session".into(),
        parameters: BTreeMap::from([("command".into(), json!(command)), ("one_shot".into(), json!("true"))]),
    }
}

fn receipt(node: &str, key: &str, command: &ToolCall, running: bool) -> MessagePart {
    let state = if running { "running" } else { "completed" };
    let id = format!("terminal://{node}/abc");
    let mut result = MessagePart::toolResult(
        "response".into(),
        1,
        Some("call".into()),
        command.name.clone(),
        "success".into(),
        json!({
            "nodeId":node, "state":state, "sessionId":id,
            "sessionState":if running { "running" } else { "closed" },
            "exitCode":(!running).then_some(0), "timedOut":running, "output":"private"
        })
        .to_string(),
    );
    result.attributes.insert(
        ROUTE.into(),
        json!({
            "node":node, "resource":key, "reason":"programs_available"
        })
        .to_string(),
    );
    result
}

#[test]
fn eligibility_precedes_cost_and_device_ownership() {
    let mut d = directory();
    let hosts = |d: &Directory, bound: Option<&str>, movable| {
        candidates(d, bound, movable, false).into_iter().map(|node| node.nodeId.clone()).collect::<Vec<_>>()
    };
    assert_eq!(hosts(&d, None, true), ["phone", "desk", "relay"]);
    assert_eq!(hosts(&d, Some("relay"), true), ["relay", "phone", "desk"]);
    assert_eq!(hosts(&d, Some("desk"), false), ["desk"]);
    d.routes.nodes[0].canExecute = false;
    d.routes.nodes[2].reachable = false;
    assert_eq!(hosts(&d, None, true), ["relay"]);
    assert!(hosts(&d, Some("desk"), false).is_empty());
    assert!(hosts(&d, Some("not-selected"), false).is_empty());
}

#[tokio::test]
async fn choosing_the_host_depends_on_observed_programs_not_the_os() {
    let mut directory = directory();
    for node in &mut directory.routes.nodes {
        node.platform = "identical".into();
    }
    let available = |node: &str| {
        std::future::ready(match node {
            "phone" => Available::No,
            "desk" => Available::Yes(9),
            _ => Available::Unknown,
        })
    };
    let selected = |pinned: Option<&'static str>| choose(&directory, pinned, pinned.is_none(), true, available);
    assert_eq!(selected(None).await.unwrap(), ("desk".into(), Some(9), 2));
    assert_eq!(selected(Some("phone")).await.unwrap_err(), MISSING);
    assert_eq!(selected(Some("relay")).await.unwrap_err(), UNVERIFIED);
    assert_eq!(selected(Some("desk")).await.unwrap(), ("desk".into(), Some(9), 1));
}

#[tokio::test]
async fn a_new_peer_needs_a_live_probe_and_explicitly_unsupported_devices_are_skipped() {
    let mut d = directory();
    d.features["desk"] = Value::Null;
    assert_eq!(
        choose(&d, Some("desk"), false, false, |_| std::future::ready(Available::Yes(5))).await.unwrap_err(),
        UNVERIFIED
    );
    let found = choose(&d, Some("desk"), false, true, |_| std::future::ready(Available::Yes(5))).await.unwrap();
    assert_eq!(found, ("desk".into(), Some(5), 1));
    assert_eq!(
        choose(&d, Some("desk"), false, true, |_| std::future::ready(Available::No)).await.unwrap_err(),
        MISSING
    );
    assert_eq!(
        choose(&d, Some("lab"), false, true, |_| std::future::ready(Available::Yes(5))).await.unwrap_err(),
        MISSING
    );
    d.routes.nodes[2].reachable = false;
    assert!(choose(&d, Some("desk"), false, true, |_| std::future::ready(Available::Yes(5))).await.is_err());
}

#[tokio::test]
async fn proven_owners_and_local_success_avoid_peer_requests_and_denial_stops() {
    let d = directory();
    for incumbent in [None, Some("relay")] {
        let (node, rev, checked) =
            choose(&d, incumbent, true, true, |_| std::future::ready(Available::Yes(3))).await.unwrap();
        assert_eq!(node, incumbent.unwrap_or("phone"));
        assert_eq!((rev, checked), (Some(3), 1));
    }
    let denied = choose(&d, None, true, true, |node| {
        assert_eq!(node, "phone");
        std::future::ready(Available::Denied)
    })
    .await
    .unwrap_err();
    assert_eq!(denied, DENIED);
    let result = choose(&d, None, true, true, |_| std::future::ready(Available::No)).await;
    assert_eq!(result.unwrap_err(), MISSING);
}

#[tokio::test]
async fn a_slow_peer_does_not_hold_a_verified_peer_in_the_same_tier() {
    let mut d = directory();
    d.features["lab"]["terminal"] = json!(true);
    let result = choose(&d, None, true, true, |node| async move {
        match node {
            "phone" => Available::No,
            "desk" => std::future::pending::<Available>().await,
            "lab" => Available::Yes(1),
            _ => panic!("unexpected relay call"),
        }
    });
    let selected = tokio::time::timeout(std::time::Duration::from_secs(1), result).await.unwrap().unwrap();
    assert_eq!(selected, ("lab".into(), Some(1), 3));
}

#[test]
fn dependencies_have_no_program_or_platform_special_cases() {
    for name in ["renderer", "archive-v2", "transport.client", "tool++"] {
        let mut command = once(&format!("{name} --version"));
        assert_eq!(requirements(&mut command, &Scope::default(), false).unwrap().1, [name]);
        let mut command = once(&format!("{name} user@node.invalid"));
        assert!(requirements(&mut command, &Scope::default(), false).unwrap().1.is_empty());
        let scope = Scope { terminal_task: true, ..Default::default() };
        assert_eq!(requirements(&mut command, &scope, false).unwrap().1, [name]);
        let mut command = once(&format!("{name} --port 3000 node.invalid"));
        assert_eq!(requirements(&mut command, &scope, false).unwrap().1, [name]);
        let mut command = once(&format!("{name} list --json"));
        command.parameters.insert("node_id".into(), json!("auto"));
        assert_eq!(requirements(&mut command, &Scope::default(), true).unwrap().1, [name]);
        command.parameters.insert("profile_id".into(), json!("my-profile"));
        assert!(local_context(&command));
    }
    for script in [
        "echo --version",
        "cd ..",
        "X=x tool",
        "./tool --help",
        "tool | other",
        "tool --help; second",
        "tool /local/data",
        "tool /private@node.invalid",
        "tool user@node.invalid local",
    ] {
        assert!(portable_executable(script).is_none(), "{script}");
    }
    let mut compound = once("a && b");
    assert!(requirements(&mut compound, &Scope::default(), true).is_err());
    compound.parameters.insert("required_programs".into(), json!("b,a,a"));
    assert_eq!(requirements(&mut compound, &Scope::default(), true).unwrap().1, ["a", "b"]);
    assert!(!compound.parameters.contains_key("required_programs"));
}

#[test]
fn only_background_one_shot_launches_receive_a_short_default_wait() {
    let scope = Scope { task: Some("job".into()), permit_observation: true, ..Default::default() };
    let mut call = once("portable");
    set_initial_wait(&mut call, &Scope::default());
    set_initial_wait(&mut call, &Scope { permit_observation: false, ..scope.clone() });
    assert!(!call.parameters.contains_key("timeout_ms"));
    set_initial_wait(&mut call, &scope);
    assert_eq!(call.parameters["timeout_ms"], "3000");
    call.parameters.insert("timeout_ms".into(), json!("90000"));
    set_initial_wait(&mut call, &scope);
    assert_eq!(call.parameters["timeout_ms"], "90000");
    let mut existing = once("run");
    existing.parameters.remove("one_shot");
    existing.parameters.insert("session_id".into(), json!("terminal://desk/abc"));
    set_initial_wait(&mut existing, &scope);
    assert!(!existing.parameters.contains_key("timeout_ms"));
    let mut hidden = once("run");
    hidden.name = "execute_hidden_terminal_command".into();
    set_initial_wait(&mut hidden, &scope);
    assert!(!hidden.parameters.contains_key("timeout_ms"));
}

#[test]
fn task_requirements_cannot_leak_into_an_unrelated_resource_or_session() {
    let scope = Scope {
        needs: Some(TerminalNeeds { programs: vec!["convert".into()], resource_key: Some("asset".into()) }),
        ..Default::default()
    };
    let mut command = once("do work");
    assert_eq!(
        requirements(&mut command, &scope, false).unwrap(),
        (digest("asset"), vec![String::from("convert")])
    );
    let mut other = once("do work");
    other.parameters.insert("resource_key".into(), json!("other"));
    assert_eq!(requirements(&mut other, &scope, false).unwrap(), (digest("other"), Vec::new()));
    other.parameters.insert("resource_key".into(), json!("ref-invalid"));
    assert!(requirements(&mut other, &scope, false).is_err());
    let mut pinned = once("do work");
    pinned.parameters.insert("node_id".into(), json!("phone"));
    assert!(requirements(&mut pinned, &scope, false).unwrap().1.is_empty());
    let mut existing = once("run");
    existing.parameters.insert("session_id".into(), json!("terminal://desk/one"));
    assert!(!fresh(&existing));
}

#[test]
fn observations_are_typed_and_never_run_input() {
    for bad in [
        "",
        "one;",
        "a&&b",
        "-help",
        "a b",
        "$HOME",
        "../bin",
        "x'y",
        "a,,b",
        "a,b,c,d,e,f,g,h,i",
        "β",
        "a\nb",
        "a.b/foo",
        "a@host",
    ] {
        assert!(programs(bad).is_err(), "{bad}");
        assert!(check_command("bash", &[bad.to_owned()]).is_err());
        assert!(check_command("powershell", &[bad.to_owned()]).is_err());
    }
    let names = programs("exec-a,exec-b").unwrap();
    for shell in ["shell", "bash", "zsh", "powershell"] {
        let probe = check_command(shell, &names).unwrap();
        assert!(probe.contains("'exec-a'") && probe.contains("'exec-b'"));
        assert!(probe.contains("OPERIT_PRESENT") && probe.contains("OPERIT_MISSING"));
    }
    assert!(check_command("unknown", &names).is_err());
    assert_eq!(parse_observation("banner\nOPERIT_PRESENT\r\n").unwrap(), true);
    assert_eq!(parse_observation(" OPERIT_MISSING \n").unwrap(), false);
    for invalid in ["", "prefix OPERIT_PRESENT", "OPERIT_MISSING\nOPERIT_PRESENT"] {
        assert!(parse_observation(invalid).is_err());
    }
    let mut value = json!({"nodeId":"desk","profileRevision":4,"defaultProfileId":"a",
        "checkedPrograms":names,"programsAvailable":true});
    assert_eq!(probe_result(&value, "desk", &names), Available::Yes(4));
    assert_eq!(
        probe_result(
            &json!({"nodeId":"desk","terminalType":"bash",
        "defaultProfileId":"default","profileRevision":4}),
            "desk",
            &names
        ),
        Available::Unknown
    );
    assert_eq!(probe_result(&value, "other", &names), Available::Unknown);
    assert_eq!(probe_result(&value, "desk", &[]), Available::Unknown);
    value["defaultProfileId"] = json!("  ");
    assert_eq!(probe_result(&value, "desk", &names), Available::Unknown);
    value["defaultProfileId"] = json!("a");
    value["programsAvailable"] = json!(false);
    assert_eq!(probe_result(&value, "desk", &names), Available::No);
    value["profileRevision"] = Value::Null;
    assert_eq!(probe_result(&value, "desk", &names), Available::Unknown);
}

#[test]
fn cache_ttl_is_bounded_by_clock_identity_revision_and_exact_program_set() {
    let directory = directory();
    let cache = &directory.cache;
    let names = programs("a,b").unwrap();
    for (present, ttl) in [(false, 8000u64), (true, 60000)] {
        cache.store(Observation {
            local: "phone".into(),
            node: "desk".into(),
            revision: 5,
            programs: names.clone(),
            present,
            at: 10,
        });
        assert_eq!(cache.lookup("phone", "desk", 5, &names, ttl + 9), Some(present));
        assert!(cache.lookup("phone", "desk", 5, &names, ttl + 10).is_none());
        assert!(cache.lookup("phone", "desk", 5, &names, 9).is_none());
        assert!(cache.lookup("phone", "desk", 6, &names, 10).is_none());
        assert!(cache.lookup("other", "desk", 5, &names, 10).is_none());
        assert!(cache.lookup("phone", "desk", 5, &names[..1], 10).is_none());
        cache.forget("desk");
        assert!(cache.lookup("phone", "desk", 5, &names, 10).is_none());
    }
}

#[test]
fn concurrent_checks_share_only_the_same_execution_profile_and_program_set() {
    let cache = ProgramCache::default();
    let keys = programs("convert").unwrap();
    let a = cache.inspection("local", "node", Some(1), &keys).unwrap();
    let b = cache.inspection("local", "node", Some(1), &keys).unwrap();
    assert!(Arc::ptr_eq(&a, &b));
    for other in [
        cache.inspection("local", "node", Some(2), &keys).unwrap(),
        cache.inspection("local", "peer", Some(1), &keys).unwrap(),
        cache.inspection("local", "node", Some(1), &programs("renderer").unwrap()).unwrap(),
    ] {
        assert!(!Arc::ptr_eq(&a, &other));
    }
}

#[test]
fn one_owner_lease_per_resource_and_exact_operation() {
    let d = directory();
    let lease = d.cache.reserve("phone", "desk", "document", "command").unwrap();
    assert!(d.cache.reserve("phone", "relay", "document", "second").is_err());
    assert!(d.cache.reserve("phone", "desk", "", "command").is_err());
    assert!(d.cache.reserve("phone", "relay", "", "command").is_ok());
    assert!(d.cache.reserve("phone", "desk", "other", "other-operation").is_ok());
    drop(lease);
    assert!(d.cache.reserve("phone", "desk", "document", "command").is_ok());
}

#[test]
fn only_native_settled_receipts_affect_placement() {
    let call = once("convert --version");
    let mut state = State::default();
    let mut part = receipt("desk", "", &call, false);
    let route = part.attributes.remove(ROUTE).unwrap();
    state.record(&call, &part);
    assert!(state.empty());
    part.attributes.insert(ROUTE.into(), route);
    part.incomplete = true;
    state.record(&call, &part);
    assert!(state.empty());
    part.incomplete = false;
    let mut forged = part.clone();
    forged.content = forged.content.replace("desk", "relay");
    state.record(&call, &forged);
    assert!(state.empty());
    state.inherit(&call, &part);
    let mut newer = once("other");
    state.record(&newer, &receipt("relay", &digest("target"), &newer, false));
    assert_eq!(state.context()["terminalNode"], "desk");
    assert_eq!(state.terminal_node(), Some("relay"));
    newer.parameters.insert("resource_key".into(), state.context()["targets"][0]["resource_key"].clone());
    assert_eq!(state.key(&newer).unwrap(), digest("target"));
    let id = operation(&call).unwrap();
    assert!(state.already_completed("desk", &id, true));
    assert!(!state.already_completed("relay", &id, true));
    let encoded = serde_json::to_string(&state).unwrap();
    assert!(!encoded.contains("convert") && !encoded.contains("private"));
    assert_eq!(serde_json::from_str::<State>(&encoded).unwrap(), state);
    assert!(serde_json::from_str::<State>("{}").unwrap().empty());
}

#[test]
fn a_wait_is_not_a_second_launch_and_requires_exact_closed_receipt() {
    let call = once("long-job start");
    let mut state = State::default();
    let key = digest("target");
    let operation = operation(&call).unwrap();
    state.inherit(&call, &receipt("desk", &key, &call, true));
    assert!(state.guard(&operation, &key).is_err());
    let wait = state.observation().unwrap();
    assert!(state.verify_observation(&wait).is_ok());
    let mut other = wait.clone();
    other.parameters.insert("session_id".into(), json!("terminal://relay/abc"));
    assert!(state.verify_observation(&other).is_err());
    let mut result = MessagePart::toolResult(
        "wait".into(),
        2,
        Some("w".into()),
        wait.name.clone(),
        "success".into(),
        json!({"nodeId":"relay","sessionId":"terminal://desk/abc","sessionState":"closed",
            "state":"completed","commandRunning":false,"exitCode":0})
        .to_string(),
    );
    state.record(&wait, &result);
    assert!(state.has_pending());
    result.content = result.content.replace("relay", "desk").replace("completed", "open");
    state.record(&wait, &result);
    assert!(state.has_pending());
    result.content = result.content.replace("open", "completed");
    state.record(&wait, &result);
    assert!(!state.has_pending());
    assert_eq!(state.terminal_node(), Some("desk"));
    assert!(state.already_completed("desk", &operation, true));
}

#[test]
fn restart_after_admission_preserves_the_effect_guard_without_the_command() {
    let mut state = State::default();
    let mut request = once("private command");
    request.parameters.insert("node_id".into(), json!("desk"));
    let key = digest("project");
    let id = operation(&request).unwrap();
    let route = Receipt {
        node: "desk".into(),
        resource: key.clone(),
        reason: "programs_available".into(),
        profile_revision: Some(2),
        checked: 1,
        route_ms: 1,
    };
    ACTIVE_ROUTE.sync_scope(Some(route.clone()), || state.mark_started(&request)).unwrap();
    assert!(state.dispatched());
    let saved = serde_json::to_string(&state).unwrap();
    assert!(!saved.contains("private command"));
    let mut restored: State = serde_json::from_str(&saved).unwrap();
    restored.interrupted();
    assert!(state.conflicts_with(&restored));
    assert!(restored.needs_review());
    restored.reviewed();
    assert!(!state.conflicts_with(&restored));
    assert!(restored.guard(&id, &key).is_err());
    state.record(&request, &receipt("desk", &key, &request, false));
    assert!(!state.dispatched() && !state.has_pending());
    ACTIVE_ROUTE.sync_scope(Some(route), || {
        request.parameters.insert("node_id".into(), json!("other"));
        assert!(state.mark_started(&request).is_err());
    });
}

#[test]
fn a_decline_survives_restart_and_retargeting_but_is_local_to_the_occurrence() {
    let mut state = State::default();
    let mut call = once("perform private task");
    call.parameters.insert("node_id".into(), json!("desk"));
    call.parameters.insert("moss_profile_revision".into(), json!("1"));
    state.decline(&call);
    assert!(!state.empty());
    let saved = serde_json::to_string(&state).unwrap();
    assert!(!saved.contains("private"));
    let restored: State = serde_json::from_str(&saved).unwrap();
    call.parameters.insert("node_id".into(), json!("lab"));
    call.parameters.insert("moss_profile_revision".into(), json!("2"));
    call.parameters.insert("timeout_ms".into(), json!("1234"));
    call.parameters.insert("resource_key".into(), json!("alternate"));
    let id = operation(&call).unwrap();
    assert!(restored.guard(&id, &digest("alternate")).unwrap_err().starts_with("[permission_denied]"));
    assert!(restored.guard(&operation(&once("other")).unwrap(), "").is_ok());
    assert!(State::default().guard(&id, "").is_ok());
}

#[test]
fn uncertain_outcomes_require_review_and_review_is_not_approval_to_replay() {
    let call = once("long-job start");
    let mut state = State::default();
    let mut part = receipt("desk", "", &call, false);
    part.attributes.insert("status".into(), "error".into());
    part.content = "[device_timeout] outcome unknown".into();
    state.record(&call, &part);
    let id = operation(&call).unwrap();
    assert!(state.needs_review());
    assert!(state.observation().is_none());
    let mut renamed = call.clone();
    renamed.parameters.insert("resource_key".into(), json!("renamed"));
    assert!(state.guard(&operation(&renamed).unwrap(), &digest("renamed")).is_err());
    state.reviewed();
    assert!(!state.has_pending());
    assert!(state.guard(&id, "").is_err());
    assert!(state.guard(&operation(&once("separate verification")).unwrap(), "").is_ok());
}

#[test]
fn synchronized_terminal_history_contains_facts_without_commands_or_output() {
    let call = once("private command");
    let mut result = receipt("desk", "", &call, false);
    result.attributes.insert("result_data".into(), "private raw".into());
    result.providerData.providerCallId = Some("private provider data".into());
    let mut parts = vec![
        MessagePart::toolCall(
            "p".into(),
            0,
            "call".into(),
            call.name,
            BTreeMap::from([("command".into(), "private command".into())]),
        ),
        result,
        MessagePart::markdown("answer".into(), 2, "visible answer".into()),
    ];
    project_history(&mut parts);
    assert!(!serde_json::to_string(&parts).unwrap().contains("private"));
    assert!(parts[0].toolParameters().unwrap().is_empty());
    assert!(parts[1].content.contains("completed"));
    assert_eq!(parts[2].content, "visible answer");
    let copy = parts.clone();
    project_history(&mut parts);
    assert_eq!(parts, copy);
}
