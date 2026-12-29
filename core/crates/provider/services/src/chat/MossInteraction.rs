//! Ephemeral constraints from the current foreground input. Never infer
//! authority from historic messages, attachments or a worker's saved evidence.
use super::*;
use std::sync::OnceLock;

const EVIDENCE: &str = " The host label identifies the execution environment. Only a node response establishes target state. Check the named target's settings directly, distinguish a readback from a task receipt, and do not infer plugin state or a UI failure from a missing card. For web research cite inspected sources and evidence dates, report inaccessible sources and the actual coverage. Distinguish failure to start, denied access, timeout, and a successful empty search. Never present these as proof of absence. For a failed action check the typed cause. Correct invalid parameters. Stop on denied access. Only the user can grant permissions. Verify uncertain writes instead of repeating them. A time stamp alone is not progress. Never poll task lists or sleep for a queued task.";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Intent {
    pub(super) discuss: bool,
    pub(super) silent: bool,
    pub(super) temporary: bool,
    pub(super) weather: bool,
    pub(super) local_weather: bool,
    pub(super) english: bool,
}

fn contains(text: &str, phrases: &[&str]) -> bool {
    phrases.iter().any(|p| text.contains(*p))
}

fn authored(input: &str) -> &str {
    let end = ["<attachment", "<workspace_attachment", "<reply_to"]
        .iter().filter_map(|tag| input.find(*tag)).min().unwrap_or(input.len());
    input[..end].trim()
}

fn weather(text: &str) -> bool {
    contains(text, &["天气", "气温", "降雨", "下雨", "下雪", "weather", "outdoor temperature"])
}

impl Intent {
    pub(super) fn read(scope: Option<MossScope>, input: &str, history: &[PromptTurn]) -> Self {
        if scope != Some(MossScope::Foreground) { return Self::default(); }
        // A guided continuation carries its already committed instruction in
        // the last user turn. Never search past an assistant/tool boundary.
        let (input, history) = match (input.is_empty(), history.split_last()) {
            (true, Some((last, prior))) if last.kind == PromptTurnKind::USER
                && !last.content.starts_with("[From role: ") => {
                (last.content.trim_start_matches("[From user]\n"), prior)
            }
            _ => (input, history),
        };
        let text = authored(input).to_ascii_lowercase();
        if text.is_empty() { return Self::default(); }
        static SILENT: OnceLock<Regex> = OnceLock::new();
        static DISCUSS: OnceLock<Regex> = OnceLock::new();
        static REPORT: OnceLock<Regex> = OnceLock::new();
        static ACTION: OnceLock<Regex> = OnceLock::new();
        static CORRECTION: OnceLock<Regex> = OnceLock::new();
        let silent = SILENT.get_or_init(|| Regex::new(
            r"(?:不用|不必|无需|不需要|不要|别)(?:再)?回(?:复|答)?(?:我|这条消息|这条)?(?:了|就行)?(?:[，,。；;！!\n]|[\s]*$)|\b(?:no reply (?:needed|required)|do not reply|don't reply)[.!\s]*$"
        ).expect("Moss no reply directive")).is_match(&text);
        let no_action = DISCUSS.get_or_init(|| Regex::new(concat!(
            r"(?:不用|不必|无需|不需要|不要|别|禁止)(?:你|再|去|做|有|任何|实际|调用|进行|做任何)*",
            r"(?:动手|动|执行|操作|处理|修改|改动|跑工具|工具|查目录|查文件|查设备|干活)(?:任何东西|任何操作|任何工具|任何命令|一下|了|哦|哈|就行)?(?:[，。！、,!\n]|$)",
            r"|(?:只上报|仅反馈|先不|暂不|不)(?:执行|做任何操作|调用工具)(?:[，。！、,!\n]|$)",
            r"|(?:只(?:是|想|要|需)?|仅(?:仅|是)?|先)(?:和你|跟你)?(?:讨论|聊聊|聊天|说说|交流|解释|分析|给方案|上报|反馈)(?:一下|这个问题|而已)?(?:[，。！、,!\s]|$)",
            r"|^(?:先不讨论|不管了|先不管了|继续聊|换个话题|算了|不执行|只上报不执行)(?:吧|了)?[。！!\s]*$",
            r"|\b(?:do not (?:run|execute|act|use tools|change anything)|don't (?:run|execute|act|use tools|change anything)|no (?:tools|action)(?: needed)?|just (?:discuss|chat|reporting)|discussion only)\b"
        )).expect("Moss no action directive")).is_match(&text);
        let report = REPORT.get_or_init(|| Regex::new(concat!(
            r"^(?:我|我这边|这里)?(?:只是|仅仅|就是|想|要|来|先|顺便|给你|跟你|向你|和你)*(?:上报|反馈|报告(?:一个|个)(?:问题|bug)|提个问题|说个问题|报个(?:问题|bug))",
            r"|(?:只是|仅仅|就是)(?:跟你|向你|给你|想)?(?:上报|反馈|告诉你|说一下)",
            r"|^(?:我发现|刚才|我这里|这边).{0,48}(?:有个?bug|崩溃了|闪退了|没显示|不显示|报错了)",
            r"|^(?:bug report|feedback|just (?:reporting|letting you know))\b"
        )).expect("Moss observation")).is_match(&text);
        let asks_action = ACTION.get_or_init(|| Regex::new(concat!(
            r"(?:请|帮我|麻烦你|能不能|你去|直接|现在|顺便|去|给我|^)(?:再|重新|先|在后台|后台)?",
            r"(?:查|检查|看看|打开|读取|执行|运行|搜索|调研|调用|修改|改一下|改成|关闭|开启|关掉|禁用|启用|排查|修复|修一下|取消|停止|暂停|继续做|记住|保存|设置|核实|验证|列出|截图)",
            r"|[，,。；;]\s*(?:请你|你)?(?:看一下|查一下|排查一下|修一下|帮忙检查|停止任务|取消任务)",
            r"|\b(?:please|can you|could you) (?:check|run|fix|change|open|look up|investigate|save|remember)\b"
        )).expect("Moss concrete action")).is_match(&text);
        let correction = CORRECTION.get_or_init(|| Regex::new(
            r"^(?:纠正(?:你|一下)?|我说的是|我指的是|我是说|其实是|你误会了|你(?:看|认|听|理解)错了|不对[，,。]|不是.{1,40}是)|\b(?:i meant|correction:|that's actually)\b"
        ).expect("Moss explicit correction")).is_match(&text);
        let durable = contains(&text, &["从今", "以后", "今后", "请记住", "记下来", "永久", "from now on", "remember this"]);
        let temporary = contains(&text, &["不要记住", "不用记住", "别记住", "不要保存", "不写入记忆",
            "不用记", "不要记到", "do not remember", "don't save"])
            || (!durable && (correction || contains(&text, &["这次", "这回", "本次", "本轮", "仅今天",
                "临时", "just this once", "this time only"])));
        // A short city answer follows the immediately preceding weather
        // question only. Do not pull an unrelated search topic into it.
        let city_reply = text.chars().count() <= 24 && !asks_action && !report && !text.contains(['?', '？'])
            && history.last().is_some_and(|turn| turn.kind == PromptTurnKind::ASSISTANT
                && (correction || contains(&turn.content.to_ascii_lowercase(), &["哪个城市", "城市名", "哪座城市", "which city", "what city"])))
            && history.iter().rev().find(|turn| turn.kind == PromptTurnKind::USER)
                .is_some_and(|turn| weather(&authored(&turn.content).to_ascii_lowercase()));
        let weather = weather(&text) || city_reply;
        let steer = contains(&text, &["纠正当前任务", "修改当前任务", "补充当前任务", "更正这个任务"]);
        let discuss = silent || no_action || (report && !asks_action)
            || (correction && !weather && !durable && !asks_action && !steer);
        let local_weather = weather && contains(&text, &["我的位置", "我这里", "我这边", "当前位置", "当地", "本地",
            "所在位置", "附近", "定位", "where i am", "near me", "weather here", "my location"])
            && !contains(&text, &["不要定位", "别定位", "不用定位", "不需要定位", "不使用定位", "without location"]);
        Self { discuss, silent, temporary, weather, local_weather, english: text.is_ascii() }
    }

    pub(super) fn restrict(self, tools: &mut Vec<ToolPrompt>) {
        if self.discuss { tools.clear(); }
        for tool in tools.iter_mut().filter(|t| t.name == "get_terminal_session_screen") {
            if let Some(params) = &mut tool.parametersStructured {
                if !params.iter().any(|p| p.name == "wait_ms") {
                    params.push(ToolParameterSchema {
                        name:"wait_ms".into(), r#type:"integer".into(), default:None, required:false,
                        description:"Only for a pending one-shot session. Await its original receipt for up to 30000 ms, including after process exit. No new command.".into(),
                    });
                }
            }
        }
        for tool in tools.iter_mut().filter(|t| operit_tools::moss_execution::terminal_command(&t.name)) {
            if let Some(params) = &mut tool.parametersStructured {
                if let Some(field) = params.iter_mut().find(|p| p.name == "node_id") {
                    field.description = "Omit for automatic placement with required_programs. An explicit ID, local or an unambiguous device name pins execution. Keep the original handle for an existing session.".into();
                }
                for (name, description) in [
                    ("required_programs", "Portable operations only. Comma-separated executable names needed on the launching host, never arguments or programs inside the target. MOSS verifies eligible environments before dispatch."),
                    ("resource_key", "Optional stable short alias for one target within this task. Reuse across steps. No addresses, paths or credentials."),
                ] {
                    if !params.iter().any(|p| p.name == name) {
                        params.push(ToolParameterSchema {
                            name:name.into(), r#type:"string".into(), required:false,
                            description:description.into(), default:None,
                        });
                    }
                }
            }
        }
        if self.weather && !self.local_weather {
            tools.retain(|tool| !location_tool(&tool.name));
        }
    }

    /// The execution check also applies to text-protocol calls and a package
    /// proxy, independent of whether the provider respected the tool schema.
    pub(super) fn rejection(self, calls: &[ToolInvocation], located: bool) -> Option<&'static str> {
        if self.discuss { return Some("The user requested discussion only. No tools ran. Respond in text only."); }
        let mut location_requested = located;
        for call in calls {
            let target = resolveToolDisplayName(&call.tool);
            if target.starts_with(operit_tools::tools::a2a::A2ARepository::PACKAGE_PREFIX) {
                return Some("No tools ran. External delegation requires the user to select the agent and review the exact text in MOSS Background tasks. Do not use another tool to bypass review.");
            }
            if self.weather && location_tool(&target) {
                if !self.local_weather || location_requested {
                    return Some("No tools ran. Use the user's stated city or the observed location. If missing, ask for the city without geolocation.");
                }
                location_requested = true;
            }
            if self.temporary && call.tool.name == MOSS_MEMORY_TOOL_NAME {
                let command = call.tool.parameters.iter().find(|arg| arg.name == "command")
                    .and_then(|arg| serde_json::from_str::<Value>(&arg.value).ok());
                if command.is_some_and(|cmd| matches!(cmd["kind"].as_str(), Some("save" | "forget" | "restore"))
                    || (cmd["kind"] == "interest" && !matches!(cmd["action"].as_str(), Some("list" | "read" | "review")))) {
                    return Some("No tools ran. Apply this correction to this request only. Do not change persistent memory.");
                }
            }
        }
        None
    }

    pub(super) fn guidance(self, scope: MossScope, tools: &[ToolPrompt], native: bool, disabled: bool) -> String {
        let mut guidance = String::new();
        if self.discuss {
            guidance.push_str("Discussion only. No tools or commands. Acknowledge the report or correction without diagnosing unseen causes or changing any task.");
        } else if disabled || (native && tools.is_empty()) {
            guidance.push_str("Tools disabled. No live device, web or task action is available.");
        } else if native {
            let mut names = tools.iter().map(|tool| tool.name.as_str()).collect::<Vec<_>>();
            names.sort_unstable();
            names.dedup();
            guidance.push_str(&format!("Direct tools for this request: {}. Package methods require a visible package and its real activation schema. Availability does not imply permission or success.",
                json!(names)));
        } else {
            guidance.push_str("Use only the text-protocol tools actually declared for this request and activated package methods.");
        }
        if !disabled && !self.discuss && (!native || !tools.is_empty()) {
            guidance.push_str(EVIDENCE);
            if !native || tools.iter().any(|t| operit_tools::moss_execution::terminal_command(&t.name)) {
                guidance.push_str(" MOSS places tools independently of inference. For portable commands, declare required_programs (comma-separated launch-host executable names), omit node_id and reuse a short resource_key per target. For a portable terminal task, set route.capability=terminal and route.terminal={\"programs\":[\"...\"],\"resourceKey\":\"target\"}. Never inventory peers yourself. Pin node_id for explicit devices and device-local paths. Keep session handles. Reuse complete reads. Observe a running one-shot with get_terminal_session_screen(session_id,wait_ms=15000), never sleep or relaunch. Verify the requested outcome. Never put credentials in commands or ask for credentials.");
            }
            if scope != MossScope::Background && tools.iter().any(|t| t.name == operit_tools::runtime_support::MOSS_SCHEDULE_TOOL_NAME) {
                guidance.push_str(" For missing form details, choices or a decision needed to continue an action, open manage_moss_schedules kind ask with question and fields in a standalone call. Never just print a questionnaire or guess the answers. Keep login in the browser. Never assume consent to terms or external submission.");
            }
            if tools.iter().any(|t| t.name == "package_wait") {
                guidance.push_str(" package_wait observes existing package work only. Read its nested status and new output. Never launch the same package call again just to wait.");
            }
        }
        if scope == MossScope::Background {
            guidance.push_str(" This is an unattended worker. Preserve resource owners. Verify each required outcome separately. A compound shell exit of zero does not establish that all operations worked. Never infer the user's location from the worker. A weather lookup needs the requested city and a dated source.");
            if tools.iter().any(|t| t.name == operit_tools::runtime_support::MOSS_CHECKPOINT_TOOL_NAME) {
                guidance.push_str(" Ask for missing details through the task checkpoint. Use kind input with fields for the ASK panel. Use login only for browser sign-in.");
            }
        }
        if self.temporary {
            guidance.push_str(" The user's latest correction applies to this request only. Supersede earlier guesses and preferences. Do not save, restore or forget memory.");
        }
        if self.weather && !self.discuss {
            guidance.push_str(" Weather only for the requested place and time unless another topic is explicit. Use the latest stated city, including short corrections. Cite the source and observation or forecast time. Do not guess conditions from an inaccessible page.");
            if self.local_weather {
                guidance.push_str(" Request location at most once when needed and permitted. If unavailable, ask for the city now.");
            } else {
                guidance.push_str(" Do not request device location. If the city is missing ask which city.");
            }
        }
        guidance
    }
}

pub(super) fn location_tool(name: &str) -> bool {
    matches!(name, "get_device_location" | "system_tools:get_device_location")
}

pub(super) fn silent_completion() -> MessagePart {
    MessagePart::status("moss-no-reply".into(), 0, String::new(), BTreeMap::from([
        ("type".into(), "completion".into()), ("reason".into(), "moss_no_reply".into()),
    ]))
}

#[cfg(test)]
#[path = "MossInteractionTests.rs"]
mod tests;
