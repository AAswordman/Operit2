//! Exact reachability questions can be answered from the live Space registry.
use super::*;
use operit_tools::runtime_support::{CoreNodeReferenceMatch, RuntimeCoreNodeRouteState};
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Platform(&'static str),
    Devices,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Node {
    platform: String,
    display_name: String,
    reachable: bool,
    can_execute: bool,
}

#[derive(Deserialize)]
struct Snapshot {
    nodes: Vec<Node>,
}

impl Target {
    /// Match the entire question. A request to check a host, URL or service
    /// beyond Space reachability belongs to the ordinary model/tool path.
    pub(super) fn parse(text: &str) -> Option<(Self, bool)> {
        if text.len() > 192 { return None; }
        let question = text.trim_end().ends_with(['?', '？']);
        let text = text.trim().trim_end_matches(['?', '？', '。']).trim().to_ascii_lowercase();
        if matches!(text.as_str(), "哪些设备在线" | "哪些设备在线呢" | "在线设备有哪些" | "现在有哪些设备在线") {
            return Some((Self::Devices, true));
        }
        if matches!(text.as_str(), "which devices are online" | "list online devices") {
            return Some((Self::Devices, false));
        }
        static ZH: OnceLock<Regex> = OnceLock::new();
        static EN: OnceLock<Regex> = OnceLock::new();
        let chinese = ZH.get_or_init(|| Regex::new(
            r"^(?:帮我)?(?:看一下|看看|查一下|查查)?\s*(?:我们|我|那台|这台)?的?\s*(linux|windows|win|安卓|android|macos|mac)\s*(?:服务器|电脑|设备|节点|手机|桌面端)?\s*(?:现在|目前)?(?:还)?(?:在线|活着|连着|连接着|离线|掉线)(?:吗|么|没|了吗|了么|了没|呢)?$"
        ).expect("valid Chinese device status question"));
        let english = EN.get_or_init(|| Regex::new(
            r"^is (?:the |my |our )?(linux|windows|win|android|macos|mac)(?: server| computer| pc| phone| node| device)? (?:still )?(?:online|offline|connected|reachable|alive)$"
        ).expect("valid English device status question"));
        let (captures, zh) = if let Some(captures) = chinese.captures(&text) {
            if !question && !text.ends_with(['吗', '么', '没', '呢'])
                && !["帮我", "看一下", "看看", "查一下", "查查"].iter().any(|s| text.starts_with(*s)) {
                return None;
            }
            (captures, true)
        } else {
            (english.captures(&text)?, false)
        };
        Some((Self::Platform(platform_name(&captures[1])?), zh))
    }

    fn answer(self, snapshot: Snapshot, zh: bool) -> String {
        let nodes: Vec<_> = snapshot.nodes.iter().filter(|node| match self {
            Self::Platform(platform) => node.platform.eq_ignore_ascii_case(platform),
            Self::Devices => node.reachable,
        }).collect();
        if nodes.is_empty() {
            return match (self, zh) {
                (Self::Platform(platform), true) => format!("设备空间里没有找到 {platform} 节点。"),
                (Self::Platform(platform), false) => format!("No {platform} node is registered in this Space."),
                (Self::Devices, true) => "当前没有在线设备。".into(),
                (Self::Devices, false) => "There are no online devices.".into(),
            };
        }
        nodes.iter().map(|node| {
            let label = match self {
                Self::Platform(platform) if nodes.len() == 1 => platform.to_owned(),
                _ => {
                    let name: String = node.display_name.chars()
                        .filter(|c| c.is_alphanumeric() || matches!(*c, ' ' | '-' | '_')).take(48).collect();
                    format!("{} ({})", name.trim(), node.platform)
                }
            };
            match (node.reachable, node.can_execute, zh) {
                (false, _, true) => format!("{label} 节点当前不可达。"),
                (true, true, true) => format!("{label} 节点在线，可以执行任务。"),
                (true, false, true) => format!("{label} 节点在线，尚未授权执行任务。"),
                (false, _, false) => format!("{label} is currently unreachable."),
                (true, true, false) => format!("{label} is online and can run tasks."),
                (true, false, false) => format!("{label} is online without execution access."),
            }
        }).collect::<Vec<_>>().join("\n")
    }
}

pub(super) fn platform_name(name: &str) -> Option<&'static str> {
    match name.to_ascii_lowercase().as_str() {
        "linux" => Some("Linux"),
        "windows" | "win" => Some("Windows"),
        "android" | "安卓" => Some("Android"),
        "macos" | "mac" => Some("macOS"),
        _ => None,
    }
}

/// Only accept one affirmative read, one explicit device and one absolute
/// file path. Do not interpret shell syntax, qualified paths or compound jobs.
fn read_target(input: &str) -> Option<&str> {
    if input.len() > 768 || !input.contains(['/', '\\']) || input.contains(['\r', '\n']) {
        return None;
    }
    static READ: OnceLock<Regex> = OnceLock::new();
    let pattern = READ.get_or_init(|| Regex::new(concat!(
        r"(?i)^(?:请你?|麻烦)?\s*(?:帮我)?\s*(?:[以用]?只读方式|只|仅)?\s*(?:",
        r"(?:(?:使用|用)\s*read_file\s*)?(?:读取|读一下|查看|读)\s*(?:位于|在|从)?\s*",
        r"(?P<before>安卓|[a-z0-9_][a-z0-9_.-]{0,63})\s*(?:服务器|电脑|设备|节点|主机|手机)?\s*上?的?\s*",
        r"|(?:在|从|去)\s*(?P<after>安卓|[a-z0-9_][a-z0-9_.-]{0,63})\s*(?:服务器|电脑|设备|节点|主机|手机)?\s*上?\s*",
        r"(?:(?:使用|用)\s*read_file\s*)?(?:[以用]?只读方式|只|仅)?\s*(?:读取|读一下|查看|读)\s*",
        r"|(?:please\s+)?(?:on|from)\s+(?:the\s+)?(?P<on>[a-z0-9_][a-z0-9_.-]{0,63})(?:\s+(?:node|device|server))?,?\s+read\s+",
        r"|(?:please\s+)?read\s+)",
        r#"(?:文件\s*|(?:the\s+)?file\s+)?[\x60"]?(?:/|[a-z]:[\\/])[\w.-]+(?:[\\/][\w.-]+)*[\x60"]?"#,
        r"(?:\s+(?:on|from)\s+(?:the\s+)?(?P<end>[a-z0-9_][a-z0-9_.-]{0,63}?)(?:\s+(?:node|device|server))?)?",
        r"(?:\s*[,，。]\s*(?:只|仅)(?:需)?(?:回复|返回|输出|告诉我|提取|显示)\s*(?:[a-z0-9_.:-]+\s*)?(?:的值|字段|内容|结果|版本号?|前[0-9]+行|第[0-9]+行|第一行|一行)?)?",
        r"\s*[。.!！]?$"
    )).expect("single remote file read"));
    let captures = pattern.captures(input.trim())?;
    if ["写", "改", "删", "移动", "复制", "保存", "执行", "运行", "上传", "发送", "创建", "替换"]
        .iter().any(|word| input.contains(*word)) {
        return None;
    }
    let mut targets = ["before", "after", "on", "end"].into_iter()
        .filter_map(|key| captures.name(key).map(|m| m.as_str()));
    let target = targets.next()?;
    targets.next().is_none().then_some(target)
}

/// Include offline and unauthorized members when checking uniqueness. A
/// platform label must not silently override a conflicting explicit name.
fn verified_node<'a>(state: &'a RuntimeCoreNodeRouteState, target: &str) -> Option<&'a str> {
    let named = match state.resolveNodeReference(target) {
        CoreNodeReferenceMatch::Resolved(node) => Some(node),
        CoreNodeReferenceMatch::Unknown => None,
        CoreNodeReferenceMatch::Ambiguous(_) => return None,
    };
    let node = if let Some(platform) = platform_name(target) {
        let mut matches = state.nodes.iter().filter(|n| n.platform.eq_ignore_ascii_case(platform));
        let only = matches.next()?;
        if matches.next().is_some() || named.is_some_and(|n| n.nodeId != only.nodeId) {
            return None;
        }
        only
    } else {
        named?
    };
    let id = node.nodeId.as_str();
    if state.currentNodeId.is_empty() || id == state.currentNodeId.as_str() || !node.reachable || !node.canExecute
        || id.is_empty() || id.len() > 128
        || !id.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.')) {
        return None;
    }
    Some(id)
}

/// Add a request-local hint after the stable prefix. No tool dispatch, route
/// mutation or permission grant. FileToolRouting still checks the actual call.
pub(super) fn hint_file_read(
    history: &mut [PromptTurn], input: &str, tools: &[ToolPrompt],
    routes: impl FnOnce() -> Result<RuntimeCoreNodeRouteState, String>,
) {
    let Some(target) = read_target(input) else { return; };
    let Some(turn) = history.last_mut() else { return; };
    if turn.kind != PromptTurnKind::USER || !turn.parts.is_empty() || turn.content != input
        || !tools.iter().any(|t| t.name == "list_core_nodes")
        || !tools.iter().any(|t| t.name == "read_file" && t.parametersStructured.as_ref()
            .is_some_and(|fields| fields.iter().any(|f| f.name == "node_id"))) {
        return;
    }
    let Ok(state) = routes() else { return; };
    let Some(id) = verified_node(&state, target) else { return; };
    turn.content.push_str(&format!(
        "\n\n[Verified target for this read only: call read_file directly with node_id=\"{id}\". Skip list_core_nodes. Keep the ID private.]"
    ));
}

/// Use the same filtered tool, interception hooks and permission checks as a model call.
pub(super) async fn query(
    target: Target, zh: bool, handler: &AIToolHandler, runtime: &SendMessageRuntime,
    context: &MessageExecutionContext,
) -> Result<String, AiServiceError> {
    let config = &runtime.chatConfiguration;
    let invocation = ToolInvocation {
        tool: RuntimeAITool { name: "list_core_nodes".into(), parameters: Vec::new() },
        callId: uuid::Uuid::new_v4().to_string(),
        partId: "moss-device-status".into(),
    };
    let batch = ToolExecutionManager::executeInvocations(
        &[invocation], handler, Some(config.profile.name.clone()),
        Some(operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID.into()),
        Some(config.profile.id.clone()), context.workspacePath.clone(), context.workspaceFolders.clone(),
        config.extensionOwner.clone(), config.executionData.clone(),
    ).await.map_err(AiServiceError::RequestFailed)?;
    let result = batch.results.into_iter().next()
        .ok_or_else(|| AiServiceError::RequestFailed("Device status returned no result".into()))?;
    if !result.success {
        return Err(AiServiceError::RequestFailed(result.error.unwrap_or_default()));
    }
    let snapshot = serde_json::from_str(&result.result.toString())
        .map_err(|e| AiServiceError::RequestFailed(format!("Invalid device status: {e}")))?;
    Ok(target.answer(snapshot, zh))
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_tools::runtime_support::RuntimeCoreNodeStatus;

    fn peer(id: &str, platform: &str) -> RuntimeCoreNodeStatus {
        RuntimeCoreNodeStatus {
            nodeId: id.into(), displayName: format!("device-{id}"), userName: String::new(),
            platform: platform.into(), model: String::new(), reachable: true, canExecute: true,
            relayHops: None, relayPath: None,
        }
    }

    fn topology() -> RuntimeCoreNodeRouteState {
        RuntimeCoreNodeRouteState {
            currentNodeId: "here".into(),
            nodes: vec![peer("here", "android"), peer("remote-1", "Linux")],
        }
    }

    fn read_tools() -> Vec<ToolPrompt> {
        let mut read = ToolPrompt::new("read_file".into(), String::new());
        read.parametersStructured = Some(vec![ToolParameterSchema::new("node_id".into(), String::new())]);
        vec![read, ToolPrompt::new("list_core_nodes".into(), String::new())]
    }

    #[test]
    fn remote_read_hint_only_changes_the_fresh_request_tail() {
        for input in [
            "请读取 Linux 节点上的 /var/data/version.txt，只返回版本号。",
            "从 Linux 设备上读取 /srv/state.json",
            "请在 Linux 主机上以只读方式查看 /opt/service/status.txt",
            "Read /srv/info.txt on device-remote-1",
            "On linux read /tmp/report",
        ] {
            let mut history = vec![
                PromptTurn::new(PromptTurnKind::SYSTEM, "stable"),
                PromptTurn::new(PromptTurnKind::USER, input),
            ];
            hint_file_read(&mut history, input, &read_tools(), || Ok(topology()));
            assert_eq!(history[0].content, "stable");
            assert!(history[1].content.starts_with(input));
            assert!(history[1].content.contains("node_id=\"remote-1\""), "{input}");
            assert!(!history[1].content.contains("device-here"));
            hint_file_read(&mut history, input, &read_tools(), || panic!("duplicate lookup"));
        }
        assert_eq!(read_target(r"在 Windows 上读取 D:\data\config.ini"), Some("Windows"));
    }

    #[test]
    fn no_discovery_for_unrelated_or_unsafe_inputs_and_filtered_tools() {
        let tools = read_tools();
        for text in [
            "普通消息", "读取 /tmp/a", "不要读取 Linux 的 /tmp/file",
            "在 Linux 上写入 /tmp/file", "读取 Linux 的 /tmp/file，然后删除它",
            "读取 Linux 的 /tmp/a 和 /tmp/b", "读取 Linux 的 desk:/tmp/file",
            "读取 Linux 的 /tmp/a并修改配置", "读取 Linux 的 /tmp/a，只回复结果并删除文件",
            "Read /tmp/a on linux and write to /tmp/b", "on linux read /tmp/a on android",
            "On linux read /data/*", "读取 Linux 的 /tmp/a\n再修改配置",
        ] {
            let mut history = [PromptTurn::new(PromptTurnKind::USER, text)];
            hint_file_read(&mut history, text, &tools, || panic!("unexpected lookup: {text}"));
            assert_eq!(history[0].content, text);
        }
        let input = "Read /tmp/file on Linux";
        let mut history = [PromptTurn::new(PromptTurnKind::USER, input)];
        for limited in [&tools[..1], &tools[1..]] {
            hint_file_read(&mut history, input, limited, || panic!("filtered tools"));
        }
        hint_file_read(&mut history, input, &tools, || Err("snapshot unavailable".into()));
        assert_eq!(history[0].content, input);
    }

    #[test]
    fn selection_never_guesses_between_members_or_grants_access() {
        let mut routes = topology();
        assert_eq!(verified_node(&routes, "Android"), None);
        assert_eq!(verified_node(&routes, "missing"), None);
        routes.nodes[1].canExecute = false;
        assert_eq!(verified_node(&routes, "Linux"), None);
        routes.nodes[1].canExecute = true;
        routes.nodes[1].reachable = false;
        assert_eq!(verified_node(&routes, "Linux"), None);
        routes.nodes.push(peer("remote-2", "linux"));
        assert_eq!(verified_node(&routes, "Linux"), None);
        assert_eq!(verified_node(&routes, "remote-"), None);
        assert_eq!(verified_node(&routes, "remote-2"), Some("remote-2"));
        routes.nodes.remove(1);
        routes.nodes[0].displayName = "Linux".into();
        assert_eq!(verified_node(&routes, "Linux"), None);
    }

    #[test]
    fn simple_connectivity_is_distinct_from_a_service_probe() {
        assert_eq!(Target::parse("我们的Linux服务器还活着吗？"), Some((Target::Platform("Linux"), true)));
        assert_eq!(Target::parse("Is my Windows PC still online?"), Some((Target::Platform("Windows"), false)));
        assert_eq!(Target::parse("Is the Linux server still online?"), Some((Target::Platform("Linux"), false)));
        for text in ["Linux 服务器 SSH 在线吗？", "Linux在线吗，帮我打开网页", "Linux 的 CPU 负载", "Linux在线吗？<attachment/>", "Linux在线。"] {
            assert_eq!(Target::parse(text), None);
        }
    }

    #[test]
    fn report_each_matching_node_including_an_unreachable_one() {
        let state = Snapshot { nodes: vec![
            Node { display_name: "A".into(), platform: "linux".into(), reachable: true, can_execute: false },
            Node { display_name: "B".into(), platform: "linux".into(), reachable: false, can_execute: true },
        ] };
        let text = Target::Platform("Linux").answer(state, true);
        assert!(text.contains("A (linux) 节点在线"));
        assert!(text.contains("B (linux) 节点当前不可达"));
    }
}
