use super::*;

fn modern_card() -> Value {
    json!({"name":"Research", "description":"Research tasks", "version":"1", "supportedInterfaces":[{"url":"https://agent.example/a2a", "protocolBinding":"JSONRPC", "protocolVersion":"1.0", "tenant":"team"}], "skills":[{"name":"Research","description":"Find references"}]})
}

#[test]
fn selects_supported_jsonrpc_interface_and_preserves_tenant() {
    let selected = interface(&modern_card()).unwrap();
    assert_eq!(selected.url, "https://agent.example/a2a");
    assert_eq!(selected.tenant, "team");
    assert!(interface(&json!({"supportedInterfaces":[{"url":"https://agent.example", "protocolBinding":"GRPC","protocolVersion":"1.0"}]})).is_err());
    assert!(interface(&json!({"supportedInterfaces":[{"url":"https://agent.example", "protocolBinding":"JSONRPC","protocolVersion":"2.0"}]})).is_err());
}

#[test]
fn legacy_and_modern_messages_use_their_actual_wire_schemas() {
    let args = json!({"message":"Continue", "task_id":"task-1", "context_id":"context-1"});
    let (method, modern) = build_operation("1.0", "send_message", &args).unwrap();
    assert_eq!(method, "SendMessage");
    assert_eq!(modern["message"]["role"], "ROLE_USER");
    assert_eq!(modern["message"]["taskId"], "task-1");
    assert_eq!(modern["configuration"]["returnImmediately"], true);
    assert!(modern["message"]["parts"][0].get("kind").is_none());
    let (method, legacy) = build_operation("0.3.0", "send_message", &args).unwrap();
    assert_eq!(method, "message/send");
    assert_eq!(legacy["message"]["kind"], "message");
    assert_eq!(legacy["message"]["parts"][0]["kind"], "text");
    assert_eq!(legacy["configuration"]["blocking"], false);
    assert!(build_operation("1.0", "cancel_task", &json!({})).is_err());
}

#[test]
fn rejects_unsupported_urls_and_header_injection() {
    for url in [
        "file:///tmp/agent",
        "https://user:password@example.com",
        "https://example.com/#fragment",
    ] {
        assert!(validate_config(&A2AConfig {
            url: url.into(),
            ..Default::default()
        })
        .is_err());
    }
    let config = A2AConfig {
        url: "https://example.com".into(),
        headers: BTreeMap::from([("Authorization".into(), "token\r\nX-Other: value".into())]),
        ..Default::default()
    };
    assert!(validate_config(&config).is_err());
    assert!(validate_id("../agent").is_err());
}

#[test]
fn agent_capabilities_are_discoverable_as_package_tools() {
    let package = tool_package(
        "research",
        &A2AConfig {
            url: "https://agent.example".into(),
            card: modern_card(),
            ..Default::default()
        },
    );
    assert_eq!(package.name, "a2a.research");
    assert_eq!(package.category, "A2A");
    assert!(package
        .description
        .resolve(false)
        .contains("Find references"));
    assert_eq!(
        package
            .tools
            .iter()
            .map(|t| t.name.as_str())
            .collect::<Vec<_>>(),
        vec!["send_message", "get_task", "cancel_task"]
    );
}

#[test]
fn rejects_invalid_card_shapes_and_unsupported_protocol_versions() {
    for version in ["0.30", "0.3x", "1.0.bad", "1.1", "2.0", ""] {
        assert!(!supported_version(version), "{version}");
    }
    let mut config = A2AConfig {
        url: "https://agent.example".into(),
        card: modern_card(),
        ..Default::default()
    };
    config.card["skills"] = json!({"name":"Not a skill array"});
    assert!(validate_config(&config).is_err());
}

#[test]
fn ordinary_script_categories_do_not_become_connection_packages() {
    let mut script = ToolPackage {
        name: "ordinary_script".into(),
        category: "A2A".into(),
        ..Default::default()
    };
    assert!(!is_a2a_package(&script));
    script.name = "a2a.ordinary_script".into();
    assert!(!is_a2a_package(&script));
    assert!(is_a2a_package(&tool_package(
        "research",
        &A2AConfig::default()
    )));
}

mod moss_receipts {
    use super::{build_operation, modern_card, A2AConfig};
    use crate::tools::a2a::moss::{
        checked_config, destination, prepare, scoped, version, Error, Reply, Request, State, Task,
        TextArtifact,
    };
    use crate::tools::ToolResultDataClasses::stringResultData;
    use crate::ConversationMarkupManager::{ConversationMarkupManager, ToolResult};
    use crate::ToolExecutionManager::{ToolExecutionBatch, ToolInvocation};
    use serde_json::{json, Value};

    fn config(legacy: bool) -> A2AConfig {
        A2AConfig {
            url: "https://agent.example".into(),
            card: if legacy {
                json!({"name":"Research", "protocolVersion":"0.3.0", "url":"https://agent.example/a2a"})
            } else {
                modern_card()
            },
            ..Default::default()
        }
    }

    // Mirror the executor's JSON string and the tool manager's call-id projection in memory.
    fn batch(call: &ToolInvocation, value: Value) -> ToolExecutionBatch {
        let result = ToolResult {
            toolName: call.tool.name.clone(),
            success: true,
            result: stringResultData(value.to_string()),
            error: None,
        };
        let part = ConversationMarkupManager::toolResultPart(call.callId.clone(), &result, &result, None);
        ToolExecutionBatch { results: vec![result], parts: vec![part], routeChangeIntent: None }
    }

    fn confirm(cfg: &A2AConfig, request: Request<'_>, result: Value) -> Result<Reply, Error> {
        let (call, pending) = prepare("research", cfg, request).unwrap();
        pending.confirm(Some(&batch(&call, result)))
    }

    fn task(legacy: bool, state: &str) -> Value {
        let mut body = json!({"id":"task-A","contextId":"context-A","status":{"state":state}});
        if legacy {
            body["kind"] = json!("task");
        }
        body
    }

    fn sent(legacy: bool, body: Value) -> Value {
        if legacy { body } else { json!({"task":body}) }
    }

    fn working(legacy: bool) -> Task {
        let body = task(legacy, if legacy { "working" } else { "TASK_STATE_WORKING" });
        let reply = confirm(&config(legacy), Request::SendMessage("research"), sent(legacy, body));
        let Reply::Task { task, .. } = reply.unwrap() else { panic!() };
        assert_eq!(task.state, State::Working);
        task
    }

    #[test]
    fn one_shot_messages_are_never_task_handles() {
        let modern = json!({"message":{
            "messageId":"answer","role":"ROLE_AGENT","contextId":"context-A",
            "parts":[{"text":"答"},{"text":"复","mediaType":"text/plain"}],
            "metadata":{"private":"discard"}
        }});
        let legacy = json!({"kind":"message","role":"agent","messageId":"answer",
            "contextId":"context-A","parts":[{"kind":"text","text":"答复"}]});
        for (old, body) in [(false, modern), (true, legacy)] {
            let send = || Request::SendMessage("question");
            assert_eq!(confirm(&config(old), send(), body.clone()), Ok(Reply::Message {
                message_id: "answer".into(), context_id: Some("context-A".into()), text: "答复".into(),
            }));
            assert_eq!(confirm(&config(!old), send(), body.clone()), Err(Error::AcceptanceUnknown));
            for (key, bad) in [("taskId", json!("other")), ("role", json!("user")),
                ("messageId", json!(" ")), ("parts", json!([])), ("contextId", json!(false))]
            {
                let mut malformed = body.clone();
                let message = if old { &mut malformed } else { &mut malformed["message"] };
                message[key] = bad;
                assert_eq!(confirm(&config(old), send(), malformed), Err(Error::AcceptanceUnknown));
            }
        }
    }

    #[test]
    fn prepared_calls_use_the_ordinary_package_and_resume_only_by_remote_id() {
        for legacy in [true, false] {
            let cfg = config(legacy);
            let (call, pending) = prepare("research", &cfg, Request::SendMessage("approved")).unwrap();
            assert_eq!(call.tool.name, "a2a.research:send_message");
            assert_eq!(call.tool.parameters.len(), 1);
            assert_eq!(call.tool.parameters[0].name, "message");
            assert_eq!(call.tool.parameters[0].value, "approved");
            let body = task(legacy, if legacy { "submitted" } else { "TASK_STATE_SUBMITTED" });
            let result = pending.confirm(Some(&batch(&call, sent(legacy, body)))).unwrap();
            let Reply::Task { task: initial, .. } = result else { panic!() };
            assert_eq!(initial.state, State::Submitted);
            let saved = serde_json::to_string(&initial).unwrap();
            assert!(!saved.contains("agent.example"));
            let restored: Task = serde_json::from_str(&saved).unwrap();
            let (query, pending) = prepare("research", &cfg, Request::GetTask(&restored)).unwrap();
            assert_eq!(query.tool.name, "a2a.research:get_task");
            assert_eq!(query.tool.parameters.len(), 1);
            let param = &query.tool.parameters[0];
            assert_eq!((&param.name[..], &param.value[..]), ("task_id", "task-A"));
            let version = if legacy { "0.3.0" } else { "1.0" };
            let (method, params) = build_operation(version, "get_task", &json!({"task_id":param.value})).unwrap();
            assert_eq!(method, if legacy { "tasks/get" } else { "GetTask" });
            assert_eq!(params, json!({"id":"task-A"}));
            let mut done = task(legacy, if legacy { "completed" } else { "TASK_STATE_COMPLETED" });
            let part = if legacy { json!({"kind":"text","text":"result"}) } else { json!({"text":"result"}) };
            done["artifacts"] = json!([{"artifactId":"out","parts":[part]}]);
            done["history"] = json!([{"parts":[{"text":"private history"}]}]);
            let result = pending.confirm(Some(&batch(&query, done))).unwrap();
            let Reply::Task { task: completed, status_text, artifacts } = result else { panic!() };
            assert_eq!(completed.state, State::Completed);
            assert_eq!(status_text, None);
            assert_eq!(artifacts, vec![TextArtifact { artifact_id:"out".into(), text:"result".into() }]);
            assert!(prepare("research", &cfg, Request::GetTask(&completed)).is_err());
            assert!(prepare("research", &cfg, Request::CancelTask(&completed)).is_err());
        }
    }

    #[test]
    fn get_and_cancel_require_both_original_ids_and_confirm_only_real_cancellation() {
        for legacy in [false, true] {
            let cfg = config(legacy);
            let target = working(legacy);
            let canceled = task(legacy, if legacy { "canceled" } else { "TASK_STATE_CANCELED" });
            for (key, value) in [("id", json!("task-B")), ("contextId", json!("context-B")),
                ("id", json!("task-A ")), ("contextId", Value::Null)]
            {
                let mut wrong = canceled.clone();
                wrong[key] = value;
                assert_eq!(confirm(&cfg, Request::GetTask(&target), wrong.clone()), Err(Error::QueryUnconfirmed));
                assert_eq!(confirm(&cfg, Request::CancelTask(&target), wrong),
                    Err(Error::CancelUnconfirmed { observed: None }));
            }
            for (old, new, state) in [
                ("working", "TASK_STATE_WORKING", State::Working),
                ("completed", "TASK_STATE_COMPLETED", State::Completed),
                ("failed", "TASK_STATE_FAILED", State::Failed),
                ("rejected", "TASK_STATE_REJECTED", State::Rejected),
            ] {
                let body = task(legacy, if legacy { old } else { new });
                assert_eq!(confirm(&cfg, Request::CancelTask(&target), body),
                    Err(Error::CancelUnconfirmed { observed: Some(state) }));
            }
            let (call, pending) = prepare("research", &cfg, Request::CancelTask(&target)).unwrap();
            assert_eq!(call.tool.name, "a2a.research:cancel_task");
            let result = pending.confirm(Some(&batch(&call, canceled))).unwrap();
            let Reply::Task { task: stopped, .. } = result else { panic!() };
            assert_eq!(stopped.state, State::Canceled);
            assert!(stopped.state.is_terminal());
        }
    }

    #[test]
    fn confirmation_uses_actual_validated_origin_and_never_echoes_configuration() {
        let mut cfg = config(false);
        cfg.url = "https://catalog.example/card.json?secret=private".into();
        cfg.card["supportedInterfaces"][0]["url"] = json!("https://agent.example:9443/a2a?key=private");
        assert_eq!(destination("research", &cfg).unwrap(), "https://agent.example:9443");
        assert_eq!(destination("research", &config(true)).unwrap(), "https://agent.example");
        assert_eq!(destination("../research", &cfg), Err(Error::InvalidRequest));

        cfg.headers.insert("Authorization".into(), "Bearer private".into());
        assert_eq!(destination("research", &cfg), Err(Error::InvalidRequest));
        assert!(prepare("research", &cfg, Request::SendMessage("test")).is_err());
        cfg.url = "https://agent.example:9443/card.json?secret=private".into();
        assert_eq!(destination("research", &cfg).unwrap(), "https://agent.example:9443");
        cfg.headers.clear();
        for invalid in ["https://user:password@agent.example/a2a", "file:///tmp/test", "https://agent.example/#secret"] {
            cfg.card["supportedInterfaces"][0]["url"] = json!(invalid);
            assert_eq!(destination("research", &cfg), Err(Error::InvalidRequest));
        }
        for broken in [
            A2AConfig { disabled: true, ..config(false) },
            A2AConfig { card: Value::Null, ..config(false) },
            A2AConfig { url: "https://user:password@agent.example".into(), ..config(false) },
            A2AConfig { headers: [("X-Test".into(), "bad\nvalue".into())].into(), ..config(false) },
        ] {
            assert_eq!(destination("research", &broken), Err(Error::InvalidRequest));
        }
    }

    #[test]
    fn approval_version_covers_the_entire_connection_and_exposes_only_a_digest() {
        let mut cfg = config(false);
        cfg.headers.insert("Authorization".into(), "Bearer private".into());
        let expected = version("research", &cfg).unwrap();
        assert_eq!(expected.len(), 64);
        assert!(expected.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_eq!(version("research", &cfg.clone()).unwrap(), expected);
        assert_ne!(version("other", &cfg).unwrap(), expected);
        for field in ["url", "tenant", "protocolVersion", "header", "base", "skill"] {
            let mut changed = cfg.clone();
            match field {
                "url" => changed.card["supportedInterfaces"][0]["url"] = json!("https://agent.example/a2a?new"),
                "tenant" => changed.card["supportedInterfaces"][0]["tenant"] = json!("other"),
                "protocolVersion" => changed.card["supportedInterfaces"][0]["protocolVersion"] = json!("0.3.0"),
                "header" => changed.headers.get_mut("Authorization").unwrap().push('!'),
                "base" => changed.url.push_str("/card.json"),
                "skill" => changed.card["skills"][0]["description"] = json!("different"),
                _ => unreachable!(),
            }
            assert_ne!(version("research", &changed).unwrap(), expected, "{field}");
        }
        cfg.card = Value::Null;
        assert_eq!(version("research", &cfg), Err(Error::InvalidRequest));
    }

    #[tokio::test]
    async fn dispatch_scope_is_local_and_cannot_be_widened_by_nested_work() {
        let cfg = config(true);
        let digest = version("research", &cfg).unwrap();
        let query = || checked_config("research", "get_task", Ok(cfg.clone()));
        let cancel = || checked_config("research", "cancel_task", Ok(cfg.clone()));
        let get_work = scoped("research", &digest, "get_task", async {
            tokio::task::yield_now().await;
            assert!(query().is_ok());
            assert!(cancel().is_err());
            assert!(checked_config("other", "get_task", Ok(cfg.clone())).is_err());
            let failure = checked_config("research", "get_task", Err("private storage data".into()));
            assert!(!failure.unwrap_err().contains("private"));
            scoped("research", &digest, "cancel_task", async {
                assert!(cancel().is_err());
            }).await;
            assert!(query().is_ok());
            42
        });
        let cancel_work = scoped("research", &digest, "cancel_task", async {
            tokio::task::yield_now().await;
            assert!(cancel().is_ok());
            assert!(query().is_err());
        });
        let (value, ()) = tokio::join!(get_work, cancel_work);
        assert_eq!(value, 42);
        assert!(query().is_ok() && cancel().is_ok());
        let ordinary = checked_config("research", "get_task", Err("original error".into()));
        assert_eq!(ordinary.unwrap_err(), "original error");
    }

    // Exercise the actual configuration read and guard. The fixture has no HTTP capability.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    #[tokio::test]
    async fn invoke_rechecks_saved_settings_before_discovery_or_business_http() {
        use crate::tools::a2a::A2ARepository::A2ARepository;
        use operit_host_api::HostManager::HostManager;
        use operit_host_native_storage::NativeRuntimeStorageHost;
        use std::sync::Arc;

        let root = std::env::temp_dir().join(format!("operit-moss-a2a-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&root).unwrap();
        let storage = NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces"));
        let repo = A2ARepository::new(HostManager {
            runtimeStorageHost: Some(Arc::new(storage)),
            httpHost: None,
            ..HostManager::default()
        }).unwrap();
        let cfg = config(false);
        repo.save("research", cfg.clone()).unwrap();
        let approved = version("research", &repo.config("research").unwrap()).unwrap();
        let discovery = scoped("research", &approved, "send_message", repo.discover(cfg.clone()));
        assert!(discovery.await.unwrap_err().contains("does not permit Agent Card discovery"));
        let send = || repo.invoke("research", "send_message", json!({"message":"approved"}));
        let denied = scoped("research", &approved, "get_task", send()).await.unwrap_err();
        assert!(denied.contains("MOSS A2A"));
        assert!(!denied.contains(approved.as_str()));
        let matched = scoped("research", &approved, "send_message", send()).await.unwrap_err();
        assert_eq!(matched, "HttpHost is missing");

        let mut changed = cfg.clone();
        changed.headers.insert("Authorization".into(), "Bearer private".into());
        repo.save("research", changed).unwrap();
        assert_eq!(scoped("research", &approved, "send_message", send()).await.unwrap_err(), denied);
        assert_eq!(send().await.unwrap_err(), "HttpHost is missing");

        repo.save("research", A2AConfig { card: Value::Null, ..cfg }).unwrap();
        assert_eq!(scoped("research", &approved, "send_message", send()).await.unwrap_err(), denied);
        assert!(repo.config("research").unwrap().card.is_null());
        assert_eq!(send().await.unwrap_err(), "HttpHost is missing");
        drop(repo);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn follow_up_requires_input_and_the_same_task_in_the_send_response() {
        for legacy in [false, true] {
            let cfg = config(legacy);
            let running = working(legacy);
            let input = task(legacy, if legacy { "input-required" } else { "TASK_STATE_INPUT_REQUIRED" });
            let reply = confirm(&cfg, Request::GetTask(&running), input).unwrap();
            let Reply::Task { task: waiting, .. } = reply else { panic!() };
            assert_eq!(waiting.state, State::InputRequired);
            let follow = || Request::FollowUp(&waiting, "approved answer");
            let (call, pending) = prepare("research", &cfg, follow()).unwrap();
            assert_eq!(call.tool.name, "a2a.research:send_message");
            assert_eq!(call.tool.parameters.len(), 3);
            let mut args = json!({});
            for param in &call.tool.parameters {
                args[param.name.as_str()] = json!(param.value);
            }
            let version = if legacy { "0.3.0" } else { "1.0" };
            let (_, params) = build_operation(version, "send_message", &args).unwrap();
            assert_eq!(params["message"]["taskId"], "task-A");
            assert_eq!(params["message"]["contextId"], "context-A");
            assert_eq!(params["message"]["parts"][0]["text"], "approved answer");
            let resumed = task(legacy, if legacy { "working" } else { "TASK_STATE_WORKING" });
            let result = pending.confirm(Some(&batch(&call, sent(legacy, resumed.clone())))).unwrap();
            assert!(matches!(result, Reply::Task { task, .. } if task == running));
            for field in ["id", "contextId"] {
                let mut wrong = resumed.clone();
                wrong[field] = json!("other");
                assert_eq!(confirm(&cfg, follow(), sent(legacy, wrong)), Err(Error::AcceptanceUnknown));
            }
            let standalone = if legacy {
                json!({"kind":"message","messageId":"m","role":"agent","parts":[{"kind":"text","text":"ok"}]})
            } else {
                json!({"message":{"messageId":"m","role":"ROLE_AGENT","parts":[{"text":"ok"}]}})
            };
            assert_eq!(confirm(&cfg, follow(), standalone), Err(Error::AcceptanceUnknown));
            assert_eq!(prepare("research", &cfg, follow()).unwrap().1.confirm(None), Err(Error::AcceptanceUnknown));
            assert!(prepare("research", &cfg, Request::FollowUp(&waiting, " ")).is_err());
            assert!(prepare("other", &cfg, follow()).is_err());
            let mut edited = waiting.clone();
            edited.context_id = "context-B".into();
            assert!(prepare("research", &cfg, Request::FollowUp(&edited, "answer")).is_err());
            let mut invented = running.clone();
            invented.state = State::InputRequired;
            assert!(prepare("research", &cfg, Request::FollowUp(&invented, "answer")).is_err());
            for state in [State::Submitted, State::Working, State::AuthRequired, State::Completed,
                State::Failed, State::Canceled, State::Rejected]
            {
                let mut not_waiting = waiting.clone();
                not_waiting.state = state;
                assert!(prepare("research", &cfg, Request::FollowUp(&not_waiting, "answer")).is_err());
            }
        }
    }

    #[test]
    fn lost_failed_ambiguous_and_crossed_calls_cannot_confirm_a_send() {
        let cfg = config(false);
        let send = || prepare("research", &cfg, Request::SendMessage("one dispatch")).unwrap();
        let valid = sent(false, task(false, "TASK_STATE_WORKING"));
        let (first, pending) = send();
        let (second, lost) = send();
        assert_eq!(lost.confirm(None), Err(Error::AcceptanceUnknown));
        assert_ne!(first.callId, second.callId);
        assert_eq!(pending.confirm(Some(&batch(&second, valid.clone()))), Err(Error::AcceptanceUnknown));
        for case in 0..6 {
            let (call, pending) = send();
            let mut reply = batch(&call, valid.clone());
            match case {
                0 => reply.results[0].success = false,
                1 => reply.results[0].error = Some("untrusted details".into()),
                2 => reply.results[0].toolName = "a2a.other:send_message".into(),
                3 => reply.parts[0].incomplete = true,
                4 => reply.results[0].result = stringResultData("invalid JSON"),
                _ => reply.results.extend(batch(&call, valid.clone()).results),
            }
            assert_eq!(pending.confirm(Some(&reply)), Err(Error::AcceptanceUnknown));
        }
        for bad in [
            json!({"task":valid["task"],"message":{}}),
            json!({"jsonrpc":"2.0","result":valid}),
            json!({"error":{"code":-32001,"message":"untrusted"}}),
            json!({"task":{"id":"A","status":{"state":"TASK_STATE_WORKING"}}}),
            sent(false, task(false, "TASK_STATE_UNSPECIFIED")),
            sent(false, task(false, "working")),
            sent(false, task(true, "TASK_STATE_CANCELED")),
        ] {
            assert_eq!(confirm(&cfg, Request::SendMessage("check"), bad), Err(Error::AcceptanceUnknown));
        }
        for bad_id in [json!(" "), json!(7), json!("a\nb"), json!("../other"), json!("x".repeat(257))] {
            let mut body = valid.clone();
            body["task"]["id"] = bad_id;
            assert_eq!(confirm(&cfg, Request::SendMessage("check"), body), Err(Error::AcceptanceUnknown));
        }
    }

    #[test]
    fn task_source_and_nested_status_are_checked_before_exposing_text() {
        let cfg = config(false);
        let active = working(false);
        let query = || Request::GetTask(&active);
        assert!(prepare("another", &cfg, query()).is_err());
        assert!(prepare("research", &config(true), query()).is_err());
        for (field, value) in [("tenant", "another"), ("url", "https://agent.example/changed")] {
            let mut changed = cfg.clone();
            changed.card["supportedInterfaces"][0][field] = json!(value);
            assert!(prepare("research", &changed, query()).is_err());
        }
        let mut auth = task(false, "TASK_STATE_AUTH_REQUIRED");
        auth["status"]["message"] = json!({
            "messageId":"authorize","role":"ROLE_AGENT","contextId":"context-A","taskId":"task-A",
            "parts":[{"text":"Sign in"}],"metadata":{"access_token":"private"}
        });
        let reply = confirm(&cfg, query(), auth.clone()).unwrap();
        let Reply::Task { task, status_text, .. } = reply else { panic!() };
        assert_eq!(task.state, State::AuthRequired);
        assert_eq!(status_text.as_deref(), Some("Sign in"));
        for key in ["contextId", "taskId", "role"] {
            let mut wrong = auth.clone();
            wrong["status"]["message"][key] = json!("other");
            assert_eq!(confirm(&cfg, query(), wrong), Err(Error::QueryUnconfirmed));
        }
        let (_, pending) = prepare("research", &cfg, Request::CancelTask(&active)).unwrap();
        assert_eq!(pending.confirm(None), Err(Error::CancelUnconfirmed { observed: None }));
    }

    #[test]
    fn rejects_unsafe_or_oversized_outputs_without_importing_partial_results() {
        let cfg = config(false);
        let active = working(false);
        let query = || Request::GetTask(&active);
        let mut done = task(false, "TASK_STATE_COMPLETED");
        let safe = json!({"artifactId":"one","parts":[{"text":"ok"}]});
        let extra = |parts: Value| json!({"artifactId":"two","parts":parts});
        for bad in [
            safe.clone(),
            json!({"artifactId":"../escape","parts":[{"text":"result"}]}),
            json!({"artifactId":"two","name":"..\\outside","parts":[{"text":"result"}]}),
            json!({"artifactId":"two","append":true,"parts":[{"text":"chunk"}]}),
            extra(json!([{"url":"https://example.invalid/file"}])),
            extra(json!([{"text":"result","url":"file:///private"}])),
            extra(json!([{"text":"result","filename":"../../escaped"}])),
            extra(json!([{"raw":"YWJj"}])),
            extra(json!([{"data":{"path":"/operitapp/outputs/forged"}}])),
            extra(json!(vec![json!({"text":"ok"}); 17])),
            extra(json!([{"text":"文".repeat(2731)}])),
        ] {
            done["artifacts"] = json!([safe, bad]);
            assert_eq!(confirm(&cfg, query(), done.clone()), Err(Error::QueryUnconfirmed));
        }
        done["artifacts"] = Value::Array((0..9)
            .map(|i| json!({"artifactId":i.to_string(),"parts":[{"text":"x"}]})).collect());
        assert_eq!(confirm(&cfg, query(), done.clone()), Err(Error::QueryUnconfirmed));
        done["artifacts"] = json!([safe, extra(json!([{"text":"x".repeat(8190)}]))]);
        assert!(confirm(&cfg, query(), done.clone()).is_ok());
        done["status"]["message"] = json!({"role":"ROLE_AGENT","messageId":"m","parts":[{"text":"x"}]});
        assert_eq!(confirm(&cfg, query(), done), Err(Error::QueryUnconfirmed));

        let mut legacy = task(true, "completed");
        legacy["artifacts"] = json!([{"artifactId":"file","parts":[
            {"kind":"file","file":{"uri":"https://example.invalid/link"}}]}]);
        assert_eq!(confirm(&config(true), Request::GetTask(&working(true)), legacy), Err(Error::QueryUnconfirmed));
    }
}
