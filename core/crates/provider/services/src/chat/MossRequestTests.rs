use super::*;
use operit_tools::tools::ToolResultDataClasses::stringResultData;

#[test]
fn detach_with_persists_the_complete_fifo_while_locked_and_never_replays_it() {
    let inbox = ChatGuidanceInbox::default();
    let producer = inbox.clone();
    inbox.enqueue("first", &[]).unwrap();
    producer.enqueue("second", &[]).unwrap();
    inbox.enqueue("second", &[]).unwrap();
    let mut saved = Vec::new();
    producer.detach_with(|pending| {
        assert!(matches!(inbox.state.try_lock(), Err(std::sync::TryLockError::WouldBlock)));
        saved.extend(pending.iter().cloned());
        Ok(())
    }).unwrap();
    assert_eq!(saved, ["first", "second", "second"]);
    assert!(inbox.detached() && !inbox.isAccepting() && !inbox.hasPending());
    assert!(inbox.drainOrClose().is_empty());
    assert!(producer.enqueue("late", &[]).is_err());
    assert!(inbox.detach_with(|_| panic!("replayed a committed handoff")).is_err());
}

#[test]
fn failed_detach_with_preserves_pending_entries_and_all_flags_until_retry() {
    let inbox = ChatGuidanceInbox::default();
    inbox.enqueue("a", &[]).unwrap();
    let error = inbox.detach_with(|pending| {
        assert_eq!(pending.front().map(String::as_str), Some("a"));
        Err("write failed".into())
    }).unwrap_err();
    assert_eq!(error, "write failed");
    assert!(inbox.isAccepting() && !inbox.detached() && inbox.hasPending());
    inbox.enqueue("b", &[]).unwrap();
    inbox.detach_with(|queue| {
        assert_eq!(queue.iter().map(String::as_str).collect::<Vec<_>>(), ["a", "b"]);
        Ok(())
    }).unwrap();
    assert!(inbox.detached() && !inbox.hasPending());
}

#[test]
fn detach_with_commits_even_an_empty_inbox_and_rejects_an_existing_detach() {
    let inbox = ChatGuidanceInbox::default();
    inbox.detach_with(|queue| {
        assert!(queue.is_empty());
        Ok(())
    }).unwrap();
    assert!(inbox.detached() && !inbox.isAccepting());
    let reserved = ChatGuidanceInbox::default();
    assert!(reserved.request_detach());
    assert!(reserved.detach_with(|_| panic!("already detached")).is_err());
}

#[test]
fn concurrent_guidance_is_transferred_exactly_when_accepted() {
    let inbox = ChatGuidanceInbox::default();
    inbox.enqueue("already accepted", &[]).unwrap();
    let producer = inbox.clone();
    let submit = std::thread::spawn(move || producer.enqueue("racing update", &[]));
    let mut saved = Vec::new();
    inbox.detach_with(|pending| {
        saved.extend(pending.iter().cloned());
        Ok(())
    }).unwrap();
    if submit.join().unwrap().is_ok() {
        assert_eq!(saved, ["already accepted", "racing update"]);
    } else {
        assert_eq!(saved, ["already accepted"]);
    }
    assert!(inbox.detached() && !inbox.isAccepting() && !inbox.hasPending());
}

#[test]
fn guidance_and_detach_are_mutually_exclusive_under_the_same_lock() {
    let inbox = ChatGuidanceInbox::default();
    let worker = inbox.clone();
    inbox.enqueue("correction", &[]).unwrap();
    assert!(!worker.request_detach());
    assert!(inbox.isAccepting() && !worker.detached());
    assert_eq!(worker.drainOrClose().into_iter().map(|entry| entry.text).collect::<Vec<_>>(), ["correction"]);
    assert!(worker.request_detach());
    assert!(inbox.detached() && !inbox.isAccepting());
    assert!(!inbox.request_detach());
    assert!(worker.enqueue("too late", &[]).is_err());
    inbox.closeAndClear();
    assert!(worker.detached());
    let closed = ChatGuidanceInbox::default();
    closed.drainOrClose();
    assert!(!closed.request_detach() && !closed.detached());
}

#[test]
fn concurrent_guidance_and_detach_have_exactly_one_winner() {
    let inbox = ChatGuidanceInbox::default();
    let worker = inbox.clone();
    let submit = std::thread::spawn(move || worker.enqueue("change the target", &[]));
    let detached = inbox.request_detach();
    let accepted = submit.join().unwrap().is_ok();
    assert_ne!(detached, accepted);
    assert_eq!(inbox.detached(), detached);
    assert_eq!(inbox.hasPending(), accepted);
}

fn dispatch(id: &str, ack: bool) -> MessagePart {
    MessagePart::toolCall(format!("p-{id}"), 0, id.into(), MOSS_SCHEDULE_TOOL_NAME.into(),
        BTreeMap::from([("command".into(), json!({"kind":"run_now","id":id,"ackOnly":ack}).to_string())]))
}

fn result(id: &str, name: &str) -> MessagePart {
    MessagePart::toolResult(format!("r-{id}"), 0, Some(id.into()), name.into(), "success".into(), "ok".into())
}

#[test]
fn only_the_current_fully_executed_mixed_batch_can_acknowledge_admission() {
    let previous = dispatch("old", true);
    let read = MessagePart::toolCall("read-part".into(), 0, "read".into(), "read_file".into(), BTreeMap::new());
    let mut parts = vec![previous, result("old", MOSS_SCHEDULE_TOOL_NAME), read, dispatch("task", true)];
    let mut raw = vec![
        ToolResult { toolName: "read_file".into(), success: true, error: None, result: stringResultData("ok") },
        ToolResult {
            toolName: MOSS_SCHEDULE_TOOL_NAME.into(), success: true, error: None,
            result: stringResultData(json!({"schedules":[{"id":"task","worker":"phone",
                "title":"Report","status":"queued"}]}).to_string()),
        },
    ];
    let mut results = vec![result("read", "read_file"), result("task", MOSS_SCHEDULE_TOOL_NAME)];
    let batch = moss_completed_batch(&parts, &raw, &results).unwrap();
    assert_eq!(batch, &parts[2..]);
    let confirmed = moss_admission::feedback(batch, &raw, false);
    assert!(confirmed.is_some());
    assert!(moss_completed_batch(&parts, &raw[..1], &results[..1]).is_err());
    results.swap(0, 1);
    assert!(moss_completed_batch(&parts, &raw, &results).is_err());
    results.swap(0, 1);
    parts[3] = dispatch("task", false);
    let batch = moss_completed_batch(&parts, &raw, &results).unwrap();
    let compound = moss_admission::feedback(batch, &raw, false);
    assert!(compound.is_none());
    parts[3] = dispatch("task", true);
    raw[1].success = false;
    let batch = moss_completed_batch(&parts, &raw, &results).unwrap();
    let failed = moss_admission::feedback(batch, &raw, false);
    assert!(failed.is_none());
}

#[test]
fn prompt_package_filter_skips_container_resolution_and_keeps_effective_visibility() {
    let packages = prompt_package_descriptions(
        ["subtool", "container", "unavailable", "plain"].into_iter().map(str::to_owned).collect(),
        |name| name == "container",
        |name| match name {
            "container" => panic!("container tool definitions must not be loaded"),
            "unavailable" => None,
            "subtool" => Some("当前状态的描述".into()),
            "plain" => Some(String::new()),
            _ => unreachable!(),
        },
    );
    let visible = packages.iter().map(|p| (p.name.as_str(), p.description.as_str())).collect::<Vec<_>>();
    assert_eq!(visible, [("subtool", "当前状态的描述"), ("plain", "")]);
}

#[tokio::test]
async fn moss_history_hook_keeps_owned_turns_and_applies_input_mutations() {
    use crate::chat::hooks::PromptHookRegistry::{PromptHistoryHook, PromptHookMutation};

    struct CorrectInput;
    impl PromptHistoryHook for CorrectInput {
        fn id(&self) -> &str { "moss-send-history" }
        fn on_event(&self, context: &PromptHookContext) -> Option<PromptHookMutation> {
            assert_eq!(context.stage, "after_prepare_history");
            assert_eq!(context.chat_history[0].content, "上次的问题");
            assert_eq!(context.prepared_history[0].content, "system");
            assert_eq!(context.metadata["promptPreparationId"], "same-turn");
            Some(PromptHookMutation {
                processed_input: Some("只讨论，不执行".into()),
                ..Default::default()
            })
        }
    }
    let prompt_hooks = Arc::new(PromptHookRegistry::new());
    prompt_hooks.registerPromptHistoryHook(Arc::new(CorrectInput));
    let dispatcher = RuntimePromptHistoryHooks {
        purpose: PromptPreparationPurpose::Send,
        toolsEnabled: true,
        prompt_hooks,
    };
    let history = HistoryHookContext {
        stage: "after_prepare_history".into(),
        chat_id: Some(operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID.into()),
        prompt_function_type: "CHAT".into(),
        processed_input: "Linux 后台任务：查询系统版本".into(),
        chat_history: vec![PromptTurn::new(PromptTurnKind::USER, "上次的问题")],
        prepared_history: vec![PromptTurn::new(PromptTurnKind::SYSTEM, "system")],
        use_english: Some(false),
        metadata: BTreeMap::from([("promptPreparationId".into(), "same-turn".into())]),
    };
    let chat = history.chat_history.as_ptr() as usize;
    let prepared = history.prepared_history.as_ptr() as usize;
    let received = dispatcher.dispatch_prompt_history_hooks(history).await.unwrap();
    assert_eq!(received.processed_input, "只讨论，不执行");
    assert_eq!(received.chat_history.as_ptr() as usize, chat);
    assert_eq!(received.prepared_history.as_ptr() as usize, prepared);
}

#[test]
fn persona_changes_are_confirmed_in_the_editor() {
    let tool = buildMossMemoryToolPrompt(true, &[]);
    let schema = StructuredToolCallBridge::buildToolsArray(Some(&[tool]));
    let prompt = schema[0]["function"]["parameters"]["properties"]["command"]["description"].as_str().unwrap();
    assert!(prompt.contains("pendingConfirmation:true") && prompt.contains("相处方式"));
    assert!(prompt.contains("Never call restore or forget for persona"));
    assert!(!prompt.contains(r#""kind":"restore","path":"persona""#));
}

fn schedule_command_prompt() -> String {
    let tool = buildMossScheduleToolPrompt();
    let schema = StructuredToolCallBridge::buildToolsArray(Some(&[tool]));
    schema[0]["function"]["parameters"]["properties"]["command"]["description"].as_str().unwrap().to_owned()
}

#[test]
fn foreground_dispatch_prompt_makes_acknowledgement_the_default() {
    let prompt = schedule_command_prompt();
    assert!(prompt.contains(r#""ackOnly":false"#));
    assert!(!prompt.contains(r#""ackOnly":true"#));
    assert!(prompt.contains("one task per user intent"));
    assert!(prompt.contains(r#"Only use {"kind":"devices"} for inventory or ambiguity"#));
    assert!(prompt.contains("Do not ask the user to pick an automatic route"));
    assert!(prompt.contains(r#""route":{"platform":"linux"}"#));
    assert!(prompt.contains("Do not wait"));
    assert!(prompt.contains(r#""kind":"ask""#) && prompt.contains("Every field allows custom input"));
}

#[test]
fn moss_memory_prompt_respects_local_grants_and_ordinary_conversation_isolation() {
    let prompt = |moss: bool, kinds: &[&str]| {
        let tool = buildMossMemoryToolPrompt(moss, kinds);
        StructuredToolCallBridge::buildToolsArray(Some(&[tool]))[0]["function"]["parameters"]
            ["properties"]["command"]["description"].as_str().unwrap().to_owned()
    };
    let private = prompt(true, &["interest", "recall"]);
    assert!(private.contains("long-term interests"));
    assert!(private.contains("overrides") && private.contains("asOf"));
    assert!(private.contains(r#""kind":"recall""#));
    let ordinary = prompt(false, &["interest", "recall"]);
    assert!(!ordinary.contains("interestOffer") && !ordinary.contains(r#""kind":"recall""#));
    assert!(!prompt(true, &[]).contains("interestOffer"));
    assert!(!prompt(true, &["interest"]).contains(r#""kind":"recall""#));
}

#[test]
fn foreground_extension_prompt_advertises_only_the_selected_lookup_and_its_input() {
    let tool = buildMossExtensionToolPrompt(&["moss-memory (Custom memory, query)".into()]);
    let schema = StructuredToolCallBridge::buildToolsArray(Some(&[tool]));
    let query = &schema[0]["function"];
    assert_eq!(query["name"], "query_moss_extension");
    let fields = query["parameters"]["properties"].as_object().unwrap();
    assert_eq!(fields.len(), 2);
    assert!(fields["id"]["description"].as_str().unwrap().contains("moss-memory"));
    assert_eq!(fields["input"]["type"], "string");
    assert!(!query.to_string().contains("coread"));
}

#[test]
fn plan_prompt_separates_graph_size_from_node_limits_and_user_model_selection() {
    let prompt = schedule_command_prompt();
    assert!(prompt.contains("2–32 steps total including synthesis"));
    assert!(prompt.contains("one 21-step plan") && prompt.contains("all 20 keys in the final dependsOn"));
    assert!(prompt.contains("execution node's concurrency limit"));
    assert!(prompt.contains("run_now.route or each steps[].route"));
    assert!(prompt.contains("Omit route.model to inherit this chat model"));
    assert!(prompt.contains("user explicitly selects a model"));
    assert!(prompt.contains("exact pair is confirmed available on the initiating node"));
    assert!(prompt.contains("Never guess IDs"));
    assert!(prompt.contains(r#""model":{"providerId":"exact provider ID","modelId":"exact model ID"}"#));
    assert!(prompt.contains("route.priority accepts only the integers -1, 0 or 1"));
    assert!(prompt.contains("route.maxSteps is an integer from 1 to 128"));
}

#[test]
fn a_large_plan_keeps_all_dependencies_and_per_step_routes_in_one_invocation() {
    for total in [2usize, 21, 32] {
        let keys = (1..total).map(|i| format!("job-{i}")).collect::<Vec<_>>();
        let mut steps = keys.iter().enumerate().map(|(index, key)| {
            let priority = [-1, 0, 1][index % 3];
            let mut route = json!({
                "nodeId": if index < 10 { "node-a" } else { "node-b" },
                "priority": priority,
                "maxSteps": if index % 2 == 0 { 1 } else { 128 },
            });
            if index == 0 {
                route["model"] = json!({"providerId":"chosen-provider","modelId":"chosen-model"});
            }
            json!({"key":key,"title":key,"instruction":"Inspect the assigned source","route":route})
        }).collect::<Vec<_>>();
        steps.push(json!({"key":"summary","title":"Summary","instruction":"Combine the results","dependsOn":keys}));
        let plan = json!({"kind":"plan","id":"review","title":"Review","steps":steps});
        let call = MessagePart::toolCall("part".into(), 0, "dispatch".into(), MOSS_SCHEDULE_TOOL_NAME.into(),
            BTreeMap::from([("command".into(), plan.to_string())]));
        let calls = ToolExecutionManager::invocationsFromParts(&[call]).unwrap();
        assert_eq!(calls.len(), 1);
        let identity = moss_admission::preflight(&calls, &AtomicBool::new(false), Some(42), None).unwrap().unwrap();
        assert_eq!(identity.kind, "plan");
        let request: Value = serde_json::from_str(&calls[0].tool.parameters[0].value).unwrap();
        assert_eq!(request, plan);
        assert_eq!(request["steps"].as_array().unwrap().len(), total);
        assert_eq!(request["steps"][total - 1]["dependsOn"], json!(keys));
        if total > 2 { assert!(request["steps"][1]["route"].get("model").is_none()); }
    }
}

#[test]
fn changing_models_replaces_only_the_runtime_section_and_updates_diagnostics() {
    let mut history = vec![
        PromptTurn::new(PromptTurnKind::SYSTEM, "stable system instructions"),
        PromptTurn::new(PromptTurnKind::SUMMARY, "historical evidence"),
        PromptTurn::new(PromptTurnKind::ASSISTANT, "earlier answer"),
        PromptTurn::new(PromptTurnKind::USER, r#"read <attachment id="a" filename="file">example</attachment>"#),
    ];
    let tools = vec![ToolPrompt::new("read_file".into(), "read a file".into())];
    attach_memory(&mut history, "notes\n{\"memory\":[],\"morePaths\":[]}");
    let config = model_identity_tests::model_config("test", "model-a");
    assert!(moss_prompt::set_runtime(&mut history, &config, Some("host-a"), "test tools"));
    assert!(!moss_prompt::set_runtime(&mut history, &config, Some("host-a"), "test tools"));
    let mut window = PreparedRequestWindow::for_scope(Some(MossScope::Foreground));
    window.advance(&history, tools.clone());
    let (first, prefix) = moss_request::components(&history, &window);
    assert!(first.base > 0 && first.memory > 0 && first.device_model > 0);
    assert!(first.current_input > 0 && first.attachments > 0 && first.recent > 0 && first.digest > 0);
    assert!(first.tool_definitions > 0 && first.tool_results == 0);
    let next = model_identity_tests::model_config("test", "model-b");
    assert!(moss_prompt::set_runtime(&mut history, &next, Some("host-b"), "test tools"));
    assert!(!history[0].content.contains("model-a"));
    assert_eq!(history[0].content.matches("Current Moss runtime").count(), 1);
    let mut window = PreparedRequestWindow::for_scope(Some(MossScope::Foreground));
    window.advance(&history, tools);
    let (_, replacement) = moss_request::components(&history, &window);
    assert_eq!(prefix.base, replacement.base);
    assert_eq!(prefix.memory, replacement.memory);
    assert_eq!(prefix.tool_definitions, replacement.tool_definitions);
    assert!(!prefix.tool_definitions.is_empty());
    assert_ne!(prefix.device_model, replacement.device_model);
    assert!(strip_memory_suffix(&mut history[0]));
    assert_eq!(history[0].content, "stable system instructions");
}

#[test]
fn diagnostic_tracker_is_scoped_to_one_moss_send() {
    let mut shared = EnhancedAISharedState::default();
    let mut options = SendMessageOptions::new();
    options.chatId = Some(operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID.to_owned());
    let context = shared.createExecutionContext(0, &options).unwrap();
    assert!(context.moss.is_some() && shared.last_moss_request.is_some());
    assert_eq!(context.request_outcome(true, false, false), (UsageRequestStatus::COMPLETED, "empty"));
    assert_eq!(context.request_outcome(true, true, false), (UsageRequestStatus::FAILED, "invalid_stream"));
    assert_eq!(context.request_outcome(true, false, true), (UsageRequestStatus::FAILED, "stream_error"));
    assert_eq!(context.request_outcome(false, false, false), (UsageRequestStatus::CANCELLED, "cancelled"));
    options.chatId = Some("other".into());
    let ordinary = shared.createExecutionContext(0, &options).unwrap();
    assert!(ordinary.moss.is_none() && shared.last_moss_request.is_none());
}

#[tokio::test]
async fn usage_is_only_visible_in_the_owning_tool_future() {
    assert!(current_moss_request_usage().is_none());
    let read = |id: i64| moss_request::with_usage(json!({"requestIndex":id}), async {
        tokio::task::yield_now().await;
        current_moss_request_usage().unwrap()["requestIndex"].as_i64()
    });
    let replies = tokio::join!(read(1), read(2));
    assert_eq!(replies, (Some(1), Some(2)));
    assert!(current_moss_request_usage().is_none());
}
