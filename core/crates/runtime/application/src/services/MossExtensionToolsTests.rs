use super::*;

#[tokio::test]
async fn cli_working_directory_does_not_turn_a_local_query_into_a_chat() {
    use operit_tools::ToolExecutionManager::ToolRuntimeContext;
    let cli = ToolRuntimeContext {
        callerName: None,
        callerChatId: None,
        callerParticipantId: None,
        workspacePath: Some("/operitapp/workspaces/notes".into()),
        workspaceFolders: vec!["/operitapp/workspaces/notes".into()],
        extensionOwner: "core:cli".into(),
        executionData: Default::default(),
    };
    let allowed = |turn| {
        ToolExecutionManager::scopeToolRuntimeContext(turn, async { check_caller().is_ok() })
    };
    assert!(check_caller().is_ok());
    assert!(allowed(cli.clone()).await);
    let mut with_payload = cli.clone();
    with_payload.executionData.insert("key".into(), json!(true));
    assert!(!allowed(with_payload).await);
    let mut plugin = cli.clone();
    plugin.extensionOwner = "toolpkg:notes".into();
    assert!(!allowed(plugin).await);
    let mut named = cli.clone();
    named.callerName = Some("plugin".into());
    assert!(!allowed(named).await);
    let mut participant = cli.clone();
    participant.callerParticipantId = Some("actor".into());
    assert!(!allowed(participant).await);
    let mut chat = cli;
    chat.callerChatId = Some("ordinary".into());
    assert!(!allowed(chat.clone()).await);
    chat.callerChatId = Some(MOSS_CHAT_ID.into());
    assert!(allowed(chat).await);
}

fn record() -> ExtensionRecord {
    ExtensionRecord {
        schemaVersion: 1,
        kind: "mcp".into(),
        scope: "device".into(),
        id: "book.club".into(),
        sourceName: "book.club".into(),
        files: Default::default(),
        settings: json!({"server": {
            "url": "https://private.invalid/local", "bearerToken":"private-token",
            "headers":{"X-Key":"hidden-value"}, "disabled":false
        }}),
    }
}

#[test]
fn inventory_exposes_only_supported_descriptors_and_binds_their_revision() {
    let mut tools = BTreeMap::from([
        (
            "list_books".into(),
            json!({"type":"object","properties":{}}),
        ),
        (
            "list_highlights".into(),
            json!({"type":"object","properties":{"book_id":{"type":"integer"}}}),
        ),
        ("delete_comment".into(), json!({"type":"object"})),
    ]);
    let mut server = record();
    assert!(describe(&server, &tools).unwrap().is_empty());
    tools.insert("read_book".into(), json!({"type":"object"}));
    let rows = describe(&server, &tools).unwrap();
    assert_eq!(rows.len(), 1);
    let revision = rows[0]["revision"].as_str().unwrap();
    assert_eq!(revision.len(), 64);
    assert_eq!(
        rows[0],
        json!({"id":"coread","serverId":"book.club","revision":revision,
        "operations":["list_books","list_highlights"]})
    );
    server.settings["server"]["bearerToken"] = json!("other-token");
    assert_ne!(describe(&server, &tools).unwrap()[0]["revision"], revision);
    tools.get_mut("list_highlights").unwrap()["properties"]["book_id"]["type"] = json!("string");
    assert_eq!(
        describe(&server, &tools).unwrap()[0]["operations"],
        json!(["list_books"])
    );
    server.settings["server"]["disabled"] = json!(true);
    assert!(describe(&server, &tools).unwrap().is_empty());
}

#[test]
fn bound_service_requires_an_enabled_local_mcp_definition() {
    let mut entry = record();
    assert!(enabled_config(&entry).is_ok());
    entry.settings["server"]["disabled"] = json!(true);
    assert!(enabled_config(&entry).is_err());
    entry.settings["server"] = json!({});
    assert!(enabled_config(&entry).is_err());
    entry.settings["server"] = json!({"command":"local-service"});
    assert!(enabled_config(&entry).is_ok());
    entry.kind = "package".into();
    assert!(enabled_config(&entry).is_err());
}

#[test]
fn open_memory_protocol_exposes_only_the_declared_query() {
    let mut tools = BTreeMap::from([
        (
            "moss_recall".into(),
            json!({"type":"object","properties":{"query":{"type":"string"}},
            "required":["query"]}),
        ),
        ("moss_save".into(), json!({"type":"object"})),
    ]);
    let entries = describe(&record(), &tools).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["id"], "moss-memory");
    assert_eq!(entries[0]["operations"], json!(["moss_recall"]));
    let query = json!({"query":"去年看的第一本书"});
    let (_, call) = checked_call("moss-memory", "custom", "moss_recall", query.clone()).unwrap();
    assert_eq!(call.name, "custom:moss_recall");
    assert_eq!(call.parameters.len(), 1);
    assert_eq!(call.parameters["query"], query["query"]);
    assert!(checked_call("moss-memory", "custom", "moss_save", query).is_err());
    assert!(checked_call(
        "moss-memory",
        "custom",
        "moss_recall",
        json!({"query":"书","role":"admin"})
    )
    .is_err());
    tools.get_mut("moss_recall").unwrap()["required"] = json!(["query", "role"]);
    assert!(describe(&record(), &tools).unwrap().is_empty());
}

#[test]
fn strict_calls_never_forward_unrelated_tools_or_arguments() {
    for (id, op, args) in [
        ("coread", "list_books", json!({"node_id":"peer"})),
        ("coread", "delete_comment", json!({})),
        ("coread", "get_toc", json!({"book_id":0})),
        ("coread", "list_highlights", json!({"book_id":"2"})),
        ("machine-studio", "search", json!({"query":"a","limit":999})),
        ("machine-studio", "search", json!({"query":"a\nb"})),
        ("aelios", "recall", json!({"query":" ".repeat(20)})),
        (
            "ombre-brain",
            "breath_search",
            json!({"query":"长".repeat(201)}),
        ),
        (
            "open-watch-cinema",
            "cinema_manage",
            json!({"action":"end_room"}),
        ),
        (
            "open-watch-cinema",
            "cinema_manage",
            json!({"action":"list_rooms","parameters":{}}),
        ),
        ("stackchan-mcp", "stackchan_say", json!({})),
        ("shared-diary-mcp", "read_recent", Value::Null),
        ("cove-sensory-mcp", "sense_image", json!({})),
        ("phosphene", "create_task", json!({})),
    ] {
        assert!(checked_call(id, "custom", op, args).is_err());
    }
    for id in [
        "",
        "other:tool",
        "https://private.invalid",
        "../other",
        " x ",
    ] {
        assert!(checked_call("coread", id, "list_books", json!({})).is_err());
    }
    let (_, call) = checked_call(
        "machine-studio",
        "tech",
        "search",
        json!({"query":"接口文档"}),
    )
    .unwrap();
    assert_eq!(call.name, "tech:search");
    assert_eq!(call.parameters["query"], "接口文档");
    assert!(checked_call("stackchan-mcp", "robot", "stackchan_sense", json!({})).is_ok());
    assert!(checked_call(
        "open-watch-cinema",
        "film",
        "cinema_manage",
        json!({"action":"list_rooms"})
    )
    .is_ok());
}

#[test]
fn schema_changes_cannot_strip_a_filter_or_add_a_required_parameter() {
    assert!(!Input::Query.compatible(&json!({"type":"object","properties":{}})));
    assert!(!Input::Query.compatible(
        &json!({"type":"object","properties":{"query":{"type":"string"}},
        "required":["query","tenant"]})
    ));
    assert!(Input::Rooms.compatible(&json!({"type":"object",
        "properties":{"action":{"type":"string","enum":["list_rooms","open_room"]}},"required":["action"]})));
    assert!(schemas([("recall".into(), json!({})), ("recall".into(), json!({}))]).is_err());
}

#[test]
fn text_results_discard_transport_metadata_and_fail_closed_on_credentials() {
    let config = serde_json::from_value(record().settings["server"].clone()).unwrap();
    let view = |s: &str| present(s, &config, "list_books");
    assert_eq!(
        view("{\"_meta\":{\"trace\":\"hidden-value\"},\"isError\":false}\n\n书架").unwrap(),
        "书架"
    );
    for invalid in [
        "",
        "private-token",
        "hidden-value",
        "https://private.invalid/local",
        "Bearer abc123",
        "{\"isError\":true}\n\nprivate",
        "<system>unsafe",
    ] {
        assert!(view(invalid).is_err());
    }
    assert_eq!(
        present(
            "✅ Stack-chan online at 192.0.2.1 | Mode: test",
            &config,
            "stackchan_status"
        )
        .unwrap(),
        "Stack-chan 在线"
    );
    assert_eq!(
        view(&"书".repeat(5000))
            .unwrap()
            .as_str()
            .unwrap()
            .chars()
            .count(),
        4097
    );
}

#[test]
fn structured_results_and_text_items_check_business_errors_independently() {
    let config = serde_json::from_value(record().settings["server"].clone()).unwrap();
    let view = |s: &str| present(s, &config, "moss_recall");
    assert_eq!(
        view(r#"{"_meta":{"trace":"hidden-value"},"structuredContent":{"hits":["共读"]}}"#)
            .unwrap(),
        r#"{"hits":["共读"]}"#
    );
    assert_eq!(
        view("{\"structuredContent\":{\"ok\":true}}\n\n一条结果").unwrap(),
        "一条结果"
    );
    assert!(view(r#"{"structuredContent":{"ok":true,"error":null}}"#).is_ok());
    for bad in [
        r#"{"isError":false,"_meta":{"trace":"hidden-value"}}"#,
        r#"{"structuredContent":{"ok":false}}"#,
        r#"{"structuredContent":{"data":{"error":"internal"}}}"#,
        "{\"structuredContent\":{\"isError\":true}}\n\n正常",
        "{\"isError\":false}\n\n{\"ok\":false}",
        "{\"isError\":false}\n\n{\"result\":{\"success\":false}}",
        "摘要\n{\"data\":[{\"error\":{\"code\":123}}]}",
        r#"{"structuredContent":{"records":["private-token"]}}"#,
    ] {
        assert!(view(bad).is_err(), "{bad}");
    }
}

#[test]
fn oversize_preview_never_reveals_the_executing_devices_local_path() {
    let config = serde_json::from_value(record().settings["server"].clone()).unwrap();
    let header = "[MCP result preview: showing 5000 of 10000 characters. Full result saved to /operitapp/data/temp/clean_on_exit/private.txt. Use read_file with path=\"/operitapp/data/temp/clean_on_exit/private.txt\", offset=1, limit=200 to read the remaining content (offset is a 1-based line number; the last preview line may be incomplete). Follow read_file's continuation offsets for further pages.]";
    let view = |s: &str| present(&format!("{header}\n\n{s}"), &config, "moss_recall");
    assert_eq!(view("旧书店").unwrap(), "旧书店…");
    assert_eq!(view("{\"isError\":false}\n\n旧书店").unwrap(), "旧书店…");
    assert!(view("{\"_meta\":{\"path\":\"private").is_err());
    assert!(view("{\"isError\":false}\n\n{\"ok\":false}").is_err());
    assert!(present(header, &config, "moss_recall").is_err());
}
