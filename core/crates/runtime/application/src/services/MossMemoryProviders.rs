//! Independent sources for the MOSS prompt. The native editor and ordinary
//! chats keep their own access rules. No provider owns the assistant identity.
use super::*;
use chrono::{DateTime, Datelike, FixedOffset, Months, TimeDelta};
use operit_model::ChatMessage::ChatMessage;

#[path = "MossArchiveRecall.rs"]
mod archive;

#[derive(Clone, Copy)]
pub(super) struct Providers {
    pub(super) native_memory: bool,
    pub(super) projects: bool,
    pub(super) episodes: bool,
}

impl Providers {
    pub(super) const ALL_NOTES: Self = Self {
        native_memory: true,
        projects: true,
        episodes: false,
    };

    pub(super) fn selected(storage: &dyn RuntimeStorageHost, task: bool) -> Result<Self, String> {
        let modules = MossExtensions::modules(storage)?;
        Ok(Self {
            native_memory: modules.native_memory,
            projects: modules.projects,
            episodes: modules.episodes && !task,
        })
    }

    pub(super) fn includes(self, path: &str) -> bool {
        match path {
            "persona"
            | ASSISTANT_NAME
            | "human/name"
            | "preferences/collaboration"
            | "routes/browser" => true,
            _ => match root(path) {
                "projects" | "skills" | "experiences" => self.projects,
                _ => self.native_memory,
            },
        }
    }

    /// A model cannot recover a disabled entry through a known path, a
    /// historical revision, an edit or a growth record.
    pub(super) fn check(self, command: &Command) -> Result<(), String> {
        let path = match command {
            Command::Read { path }
            | Command::Save { path, .. }
            | Command::Forget { path, .. }
            | Command::Revision { path, .. }
            | Command::Restore { path, .. }
            | Command::Growth {
                path: Some(path), ..
            } => path,
            Command::Growth {
                category: Some(category),
                ..
            } => category,
            _ => return Ok(()),
        };
        if !self.includes(path) {
            return Err(
                "该记忆来源在当前设备的 MOSS 扩展中已关闭。可在记忆面板查看或编辑原记录。".into(),
            );
        }
        Ok(())
    }
}

pub(super) fn learns_at(storage: &dyn RuntimeStorageHost, at: i64) -> Result<bool, String> {
    let selection = MossExtensions::modules(storage)?;
    Ok(selection.learning_session().allows("preferences", at))
}

/// Calendar references use the current Host's clock and UTC offset. Ordinary
/// topical recall leaves the last hour to the live transcript.
struct Window {
    start: i64,
    through: i64,
    explicit: bool,
}

impl Window {
    fn for_query(query: &str, now: DateTime<FixedOffset>) -> Result<Self, String> {
        let today = now.date_naive();
        let (start, end) = if query.contains("前天") || query.contains("day before yesterday") {
            (today - TimeDelta::days(2), today - TimeDelta::days(1))
        } else if query.contains("昨天") || query.contains("昨日") || query.contains("yesterday")
        {
            (today - TimeDelta::days(1), today)
        } else if query.contains("上周")
            || query.contains("上个星期")
            || query.contains("last week")
        {
            let monday = today - TimeDelta::days(i64::from(today.weekday().num_days_from_monday()));
            (monday - TimeDelta::weeks(1), monday)
        } else if query.contains("上个月") || query.contains("last month") {
            let first = today.with_day(1).ok_or("MOSS 当前月份无效。")?;
            (first - Months::new(1), first)
        } else {
            return Ok(Self {
                start: 0,
                through: now.timestamp_millis() - 3_600_000,
                explicit: false,
            });
        };
        let midnight = |day: chrono::NaiveDate| {
            day.and_time(chrono::NaiveTime::MIN)
                .and_local_timezone(*now.offset())
                .single()
                .map(|date| date.timestamp_millis())
                .ok_or("MOSS 当前时区无效。")
        };
        Ok(Self {
            start: midnight(start)?,
            through: midnight(end)? - 1,
            explicit: true,
        })
    }
}

fn keywords(query: &str) -> BTreeSet<String> {
    let mut topic = query.to_owned();
    for filler in [
        "前天",
        "昨天",
        "昨日",
        "上周",
        "上个星期",
        "上个月",
        "我们",
        "之前",
        "以前",
        "为什么",
        "半年前",
        "上次",
        "当时",
        "关于",
        "一下",
        "帮我",
        "继续",
        "那个",
        "这个",
        "什么",
        "怎么",
        "记不记得",
        "记得",
        "提过",
        "说过",
        "聊过",
        "聊了",
        "说了",
        "提了",
        "发生了",
        "回忆",
        "能否",
        "可以",
        "哪些",
        "内容",
        "last week",
        "last month",
        "day before yesterday",
        "yesterday",
    ] {
        topic = topic.replace(filler, " ");
    }
    terms(&topic)
        .into_iter()
        .filter(|term| {
            term.chars().count() >= 2
                && !term.chars().all(|ch| ch.is_ascii_digit())
                && !matches!(
                    term.as_str(),
                    "the"
                        | "that"
                        | "of"
                        | "we"
                        | "you"
                        | "and"
                        | "was"
                        | "our"
                        | "is"
                        | "it"
                        | "in"
                        | "my"
                        | "for"
                        | "this"
                        | "to"
                        | "what"
                        | "did"
                        | "about"
                        | "remember"
                        | "discuss"
                        | "talk"
                        | "say"
                        | "happened"
                )
        })
        .take(32)
        .collect()
}

/// Keep a short, contiguous piece of the original message around the best
/// match. The timestamp resolves through the existing foreground history tool.
fn excerpt_at(text: &str, hit: usize) -> String {
    const CAP: usize = 104;
    let start = text[..hit]
        .char_indices()
        .rev()
        .take(32)
        .last()
        .map_or(hit, |(i, _)| i);
    let snippet = shorten(&text[start..], CAP);
    let tail = start + snippet.len() < text.len();
    format!(
        "{}{}{}",
        if start > 0 { "…" } else { "" },
        snippet,
        if tail { "…" } else { "" }
    )
}

fn select(
    messages: &[ChatMessage],
    forgotten: &BTreeSet<String>,
    query: &str,
    topics: &BTreeSet<String>,
    window: &Window,
) -> Vec<Value> {
    let mut candidates = Vec::new();
    let mut seen = BTreeSet::new();
    for message in messages.iter().rev() {
        let at = message.timestamp;
        if !(window.start..=window.through).contains(&at) {
            continue;
        }
        let Some(text) = learning::episode_text(message) else {
            continue;
        };
        let normalized = text.to_ascii_lowercase();
        if query.trim() == normalized
            || forgotten.contains(&fingerprint(&text))
            || !seen.insert(normalized.clone())
        {
            continue;
        }
        let hits = topics
            .iter()
            .filter_map(|word| normalized.find(word.as_str()))
            .collect::<Vec<_>>();
        if hits.is_empty() && (!window.explicit || !topics.is_empty()) {
            continue;
        }
        let age = (window.through - at) / DAY;
        let score = hits.len() as i64 * 32 + (14 - age).max(0);
        let hit = hits.into_iter().min().unwrap_or(0);
        candidates.push((score, at, excerpt_at(&text, hit)));
    }
    candidates.sort_by_key(|(score, at, _)| std::cmp::Reverse((*score, *at)));
    let mut result = Vec::new();
    let mut remaining = 320usize;
    for (_, at, text) in candidates.into_iter().take(3) {
        let item = json!({"timestamp":at, "speaker":"user", "text":text});
        let size = crate::core::chat::MossContext::cost(&item.to_string()) + 1;
        if size <= remaining {
            result.push(item);
            remaining -= size;
        }
    }
    result
}

pub(super) fn episodes(
    history: &ChatHistoryManager,
    data: &Preferences,
    query: &str,
    now: i64,
) -> Result<Vec<Value>, String> {
    search(history, data, query, now, false)
}

pub(super) fn search(
    history: &ChatHistoryManager, data: &Preferences, query: &str, now: i64, manual: bool,
) -> Result<Vec<Value>, String> {
    // Only user-authored search terms. Attached or quoted content is not a
    // search request. The projection never hydrates tool payloads or reasoning.
    let query =
        shorten(query.split('<').next().unwrap_or_default().trim(), 512).to_ascii_lowercase();
    if query.is_empty() || sensitive(&query) || private_details(&query) || prompt_directive(&query)
    {
        return Ok(Vec::new());
    }
    let host_time =
        DateTime::parse_from_rfc3339(&operit_host_api::TimeUtils::currentLocalDateTime())
            .map_err(|err| err.to_string())?;
    let clock = DateTime::from_timestamp_millis(now)
        .ok_or("MOSS 当前时间无效。")?
        .with_timezone(host_time.offset());
    let mut window = Window::for_query(&query, clock)?;
    if manual && !window.explicit { window.through = now; }
    let topics = keywords(&query);
    if topics.is_empty() && !window.explicit {
        return Ok(Vec::new());
    }
    if manual || window.explicit || archive::requested(&query) {
        return archive::recall(history, &state(data)?.forgotten, &query, &topics, &window);
    }
    let messages = history
        .loadMossPromptMessages(
            window.through,
            operit_store::repository::ChatHistoryManager::MOSS_PROMPT_ROWS,
        )
        .map_err(|err| err.to_string())?;
    Ok(select(
        &messages,
        &state(data)?.forgotten,
        &query,
        &topics,
        &window,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn original(text: &str, at: i64) -> ChatMessage {
        let mut message = ChatMessage::new_with_markdown_timestamp("user".into(), text.into(), at);
        message.pluginExtensions.insert(
            "host.moss.turn".into(),
            json!({
                "id":"input", "status":"accepted", "worker":"desktop",
                "userTimestamp":at,"inputDigest":input_digest(at, text),
            }),
        );
        message
    }

    #[test]
    fn episodes_respect_host_calendar_boundaries_and_current_revision() {
        let now = DateTime::parse_from_rfc3339("2026-01-01T00:12:00+08:00").unwrap();
        let window = Window::for_query("昨天", now).unwrap();
        assert!(keywords("昨天我们聊了什么？").is_empty());
        assert!(keywords("what did we discuss yesterday?").is_empty());
        assert_eq!(window.through + 1, now.timestamp_millis() - 12 * 60_000);
        assert_eq!(window.start, window.through + 1 - DAY);
        let month = Window::for_query("上个月", now).unwrap();
        assert_eq!(month.start, month.through + 1 - 31 * DAY);
        let mut edited = original("跨年灯会", window.start + 1);
        edited.selectedVariantIndex = 1;
        let mut hidden = original("跨年灯会", window.start + 2);
        hidden.displayMode =
            operit_model::ChatMessageDisplayMode::ChatMessageDisplayMode::HIDDEN_PLACEHOLDER;
        let mut assistant = original("跨年灯会", window.start + 3);
        assistant.sender = "ai".into();
        let rows = vec![
            original("灯会即将开门", window.start - 1),
            edited,
            hidden,
            assistant,
            original("灯会验证码", window.start + 4),
            original("以后我喜欢灯会", window.start + 5),
            original("跨年灯会门票", window.start + 6),
            original("灯会 <attachment/>", window.start + 7),
            original("灯会地址不要记", window.start + 8),
            original("今天去了灯会", window.through),
            original("灯会结束", window.through + 1),
        ];
        let result = select(
            &rows,
            &BTreeSet::from([fingerprint("跨年灯会门票")]),
            "昨天灯会",
            &keywords("昨天灯会"),
            &window,
        );
        assert_eq!(
            result,
            vec![json!({"timestamp":window.through,"speaker":"user","text":"今天去了灯会"})]
        );
    }

    #[test]
    fn episodes_bound_cost_deduplicate_and_keep_the_matching_part() {
        let window = Window {
            start: 0,
            through: 30 * DAY,
            explicit: false,
        };
        let topic = "植物园";
        let body = format!("{}植物园{}", "走了".repeat(130), "逛了".repeat(130));
        let rows = vec![
            original(&body, DAY),
            original("无关的内容", 2 * DAY),
            original("植物园附近", 3 * DAY),
            original("植物园附近", 4 * DAY),
            original(&body, 5 * DAY),
        ];
        let result = select(&rows, &BTreeSet::new(), topic, &keywords(topic), &window);
        assert_eq!(result.len(), 2);
        assert_eq!(result[0]["timestamp"], 5 * DAY);
        let text = result[0]["text"].as_str().unwrap();
        assert!(text.contains(topic) && text.chars().count() <= 106);
        assert_eq!(result[1]["timestamp"], 4 * DAY);
        assert!(select(
            &rows,
            &BTreeSet::new(),
            "没有交集",
            &keywords("没有交集"),
            &window
        )
        .is_empty());
    }
}
