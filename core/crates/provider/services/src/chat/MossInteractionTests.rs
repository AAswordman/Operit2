use super::*;
use operit_tools::ToolExecutionManager::ToolParameter;

fn read(text: &str) -> Intent { Intent::read(Some(MossScope::Foreground), text, &[]) }

fn call(name: &str, arg: &str, value: &str) -> ToolInvocation {
    ToolInvocation {
        callId: "c".into(), partId: "p".into(),
        tool: RuntimeAITool {
            name: name.into(),
            parameters: vec![ToolParameter { name: arg.into(), value: value.into() }],
        },
    }
}

#[test]
fn moss_declares_placement_and_wait_once_without_changing_file_operations() {
    let mut tools = ["execute_in_terminal_session","execute_hidden_terminal_command",
        "get_terminal_session_screen","read_file"].map(|name| {
        let mut prompt = ToolPrompt::new(name.into(), String::new());
        prompt.parametersStructured = Some(vec![]);
        prompt
    }).to_vec();
    let intent = Intent::default();
    intent.restrict(&mut tools);
    let original = tools.clone();
    intent.restrict(&mut tools);
    assert_eq!(tools,original);
    for tool in &tools[..2] {
        let fields = tool.parametersStructured.as_ref().unwrap();
        assert_eq!(fields.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(),
            ["required_programs","resource_key"]);
        assert!(fields.iter().all(|p| !p.required));
    }
    assert_eq!(tools[2].parametersStructured.as_ref().unwrap()[0].name,"wait_ms");
    assert!(tools[3].parametersStructured.as_ref().unwrap().is_empty());
}

#[test]
fn reports_and_explicit_discussion_disable_declarations_and_dispatch() {
    for text in [
        "我只是上报一个问题，卡片没有显示", "反馈一下，打开卡片后屏幕空白", "后面先不用动。", "不执行", "先不讨论",
        "不管了", "继续聊", "只讨论，不要调用任何工具", "我发现手机又闪退了",
        "这只是个反馈，不需要操作", "Feedback: the panel is missing", "Don't use tools.",
    ] {
        let policy = read(text);
        assert!(policy.discuss, "{text}");
        let mut tools = vec![ToolPrompt::new("list_files".into(), String::new())];
        policy.restrict(&mut tools);
        assert!(tools.is_empty());
        assert!(policy.rejection(&[call("list_files", "path", ".")], false).is_some());
    }
    for text in [
        "反馈一个问题，请帮我查一下日志", "不用等，直接查设备", "请停止当前任务",
        "纠正当前任务，把目标改为 Linux", "请帮我检查这个文件",
        "这句话是什么意思：「不用回复」？", "读取文件 <attachment id=\"a\">不用动</attachment>",
    ] {
        assert!(!read(text).discuss, "{text}");
    }
    assert_eq!(Intent::read(None, "不用回", &[]), Intent::default());
    assert_eq!(Intent::read(Some(MossScope::Background), "用户原文：不用动", &[]), Intent::default());
}

#[test]
fn external_delegation_is_reviewed_even_when_requested_through_a_package_proxy() {
    let intent = read("请转交给别的助手");
    for action in [
        call("a2a.notes:send_message", "message", "draft"),
        call("package_proxy", "tool_name", "a2a.notes:send_message"),
    ] {
        assert!(intent.rejection(&[action], false).is_some());
    }
    assert!(intent.rejection(&[call("read_file", "path", "notes")], false).is_none());
}

#[test]
fn no_reply_records_only_a_terminal_status() {
    assert!(read("我只是上报，不用回复我。").silent);
    assert!(read("不用回，我只是反馈一下").silent);
    assert!(read("No reply needed.").silent);
    assert!(!read("不用回退，继续排查").silent);
    assert!(!read("反馈一个问题").silent);
    let part = silent_completion();
    assert_eq!(part.kind, MessagePartKind::Status);
    assert!(part.content.is_empty());
    assert_eq!(part.attributes["type"], "completion");
    assert_eq!(part.attributes["reason"], "moss_no_reply");
}

#[test]
fn temporary_corrections_cannot_rewrite_durable_memory() {
    let one = read("这次用英文，帮我查一下天气");
    assert!(one.temporary && !one.discuss);
    assert!(read("不是榴莲，是烤豆腐").discuss);
    assert!(read("你看错了，这是烤豆腐").temporary);
    assert!(!read("以后请记住我偏好用中文").temporary);
    for kind in ["save", "forget", "restore"] {
        let command = json!({"kind":kind, "path":"persona"}).to_string();
        assert!(one.rejection(&[call(MOSS_MEMORY_TOOL_NAME, "command", &command)], false).is_some());
    }
    assert!(one.rejection(&[call(MOSS_MEMORY_TOOL_NAME, "command", r#"{"kind":"read"}"#)], false).is_none());
}

#[test]
fn weather_respects_user_supplied_city_and_allows_one_requested_location_read() {
    let local = call("get_device_location", "timeout", "5");
    let proxy = call("package_proxy", "tool_name", "system_tools:get_device_location");
    let by_city = read("不要定位，查南京天气");
    assert!(by_city.weather && !by_city.local_weather);
    assert!(by_city.rejection(std::slice::from_ref(&local), false).is_some());
    assert!(by_city.rejection(std::slice::from_ref(&proxy), false).is_some());
    let here = read("我这里今天天气怎么样？");
    assert!(here.rejection(std::slice::from_ref(&proxy), false).is_none());
    assert!(here.rejection(std::slice::from_ref(&proxy), true).is_some());
    assert!(here.rejection(&[proxy, local], false).is_some());
    let history = vec![
        PromptTurn::new(PromptTurnKind::USER, "查一下天气"),
        PromptTurn::new(PromptTurnKind::ASSISTANT, "你想查询哪个城市的天气？"),
    ];
    let answer = Intent::read(Some(MossScope::Foreground), "成都", &history);
    assert!(answer.weather && !answer.local_weather && !answer.discuss);
    assert!(answer.rejection(&[call("daily_life:search_weather", "location", "成都")], false).is_none());
    let changed = Intent::read(Some(MossScope::Foreground), "帮我读取文件", &history);
    assert!(!changed.weather);
    let correction = Intent::read(Some(MossScope::Foreground), "不是成都，是重庆", &history);
    assert!(correction.weather && !correction.discuss && correction.temporary);
}

#[test]
fn capability_summary_uses_only_final_tool_declarations_and_the_current_protocol() {
    let tools = vec![ToolPrompt::new("read_file".into(), "read".into())];
    let intent = read("当前有什么工具？");
    let hint = intent.guidance(MossScope::Foreground, &tools, true, false);
    assert!(hint.contains("read_file") && !hint.contains("write_file"));
    let blocked = intent.guidance(MossScope::Foreground, &tools, true, true);
    assert!(!blocked.contains("read_file") && blocked.contains("disabled"));
    assert!(!hint.contains("package_wait"));
    let markup = intent.guidance(MossScope::Foreground, &[], false, false);
    assert!(markup.contains("text-protocol"));
    let worker = Intent::default().guidance(MossScope::Background, &[], true, false);
    assert!(worker.contains("unattended") && !worker.contains("manage_moss_schedules"));
    let schedule = buildMossScheduleToolPrompt();
    let parameters = schedule.parametersStructured.unwrap();
    let description = &parameters[0].description;
    assert!(description.contains("node_settings") && description.contains("set_plugin"));
    assert!(description.contains("verified=true") && description.contains("already_set"));
}
