//! Request-only view of the continuous Moss conversation. The journal is canonical.
use super::AIMessageManager::AIMessageManager;
use operit_model::{
    ChatMessage::ChatMessage, ChatMessageDisplayMode::ChatMessageDisplayMode,
    MessagePart::MessagePartKind,
    PromptTurn::{PromptTurn, PromptTurnKind},
};
use operit_providers::chat::llmprovider::AIService::AiServiceError;
use operit_providers::chat::llmprovider::MediaLinkParser::MediaLinkParser;
use operit_providers::runtime_support::ChatConfigurationResult;
use operit_store::repository::ChatHistoryManager::{ChatHistoryManager, MOSS_CHAT_ID};
use operit_util::ChatUtils::ChatUtils;
use operit_util::ChatMarkupRegex::ChatMarkupRegex;
use operit_util::AppLogger::AppLogger;

#[path = "MossHistoryRetrieval.rs"]
mod retrieval;
pub(crate) use retrieval::{ordered_page, visit_terms};

const HISTORY_ROWS: usize = operit_store::repository::ChatHistoryManager::MOSS_PROMPT_ROWS as usize;
const RECENT_MESSAGES: usize = 24;
const RECENT_TOKENS: usize = 4_800;
const DIGEST_TOKENS: usize = 1_500;
const TURN_COST: usize = 8;

/// Read just the selected final text on the common path. A continuation keeps
/// its live protocol segment and the user's original attachment descriptors.
pub(crate) fn load(history: &ChatHistoryManager) -> Result<Vec<ChatMessage>, String> {
    history.loadMossPromptMessages(i64::MAX, HISTORY_ROWS as i32).map_err(|err| err.to_string())
}

pub(crate) fn cost(text: &str) -> usize {
    // The byte bound always dominates the quarter-token estimate for ASCII.
    let bytes = text.len().div_ceil(3);
    if text.is_ascii() { bytes } else { bytes.max(ChatUtils::estimate_token_count(text) as usize) }
}

// A long result can exceed the byte bound by megabytes. Only count characters
// if it could still fit, and carry the exact cost into the caller's budget.
fn fitted_cost(text: &str, budget: usize) -> Option<usize> {
    (text.len().div_ceil(3) <= budget).then(|| cost(text)).filter(|&size| size <= budget)
}

pub(crate) fn excerpt(text: &str, budget: usize) -> String {
    if fitted_cost(text, budget).is_some() { text.to_owned() } else { clip(text, budget) }
}

fn clip(text: &str, budget: usize) -> String {
    // Conservative quarter-token weights, three parts head to one part tail.
    let weight = |ch: char| if ch.is_ascii() { 2usize } else { 6 };
    let mut right = budget.saturating_sub(3);
    let mut left = right * 3;
    let mut head = 0;
    for ch in text.chars() {
        if left < weight(ch) { break; }
        head += ch.len_utf8();
        left -= weight(ch);
    }
    let mut tail = text.len();
    for ch in text.chars().rev() {
        if right < weight(ch) { break; }
        tail -= ch.len_utf8();
        right -= weight(ch);
    }
    [&text[..head], "…", &text[tail..]].concat()
}

/// Preserve the locator, including the original node, without replaying a past
/// attachment body. The active submission is appended after this projection.
fn history_text<'a>(text: impl Into<std::borrow::Cow<'a, str>>) -> std::borrow::Cow<'a, str> {
    let mut text = text.into();
    if text.contains("<attachment") {
        for (start, end) in ChatMarkupRegex::attachment_ranges(&text).into_iter().rev() {
            if text[start..end].ends_with("/>") { continue; }
            if let Some(open) = text[start..end].find('>') {
                let body = start + open + 1;
                text.to_mut().replace_range(body..end, "</attachment>");
            }
        }
    }
    if text.contains("<link") {
        let images = MediaLinkParser::replace_image_links(&text, |_| "[image]".into());
        text = MediaLinkParser::replace_media_links(&images, |kind, _| format!("[{kind}]")).into();
    }
    text
}

fn final_text(message: &ChatMessage) -> String {
    let boundary = message.parts.iter()
        .filter(|p| matches!(p.kind, MessagePartKind::ToolCall | MessagePartKind::ToolResult))
        .map(|p| p.sequence).max();
    operit_model::MessagePartCodec::MessagePartCodec::orderedParts(&message.parts).into_iter()
        .filter(|p| p.kind == MessagePartKind::Markdown && !p.incomplete
            && boundary.is_none_or(|seq| p.sequence > seq))
        .map(|p| p.content.as_str()).collect()
}

/// Keep all turns in a live tool exchange, even across a user's steering
/// message. A new standalone submission can retire the previous exchange.
fn live_start(messages: &[ChatMessage], continuing: bool) -> usize {
    if !continuing { return messages.len(); }
    let Some(mut start) = messages.iter().rposition(|m| m.sender == "user") else {
        return messages.len();
    };
    while start > 0 {
        let previous = &messages[start - 1];
        if previous.sender == "user" {
            start -= 1;
            continue;
        }
        if previous.sender != "ai" || !previous.parts.iter().any(|p| p.kind == MessagePartKind::ToolResult)
            || !final_text(previous).trim().is_empty() {
            break;
        }
        let Some(earlier) = messages[..start].iter().rposition(|m| m.sender == "user") else { break; };
        start = earlier;
    }
    start
}

/// A rolling extractive summary is built from the current revisions. No saved
/// duplicate of the dialogue can outlive a deletion, branch edit or Space merge.
pub(crate) fn project(
    messages: Vec<ChatMessage>, configuration: &ChatConfigurationResult,
    continuing: bool, max_tokens: i32,
) -> Result<Vec<PromptTurn>, AiServiceError> {
    project_for_input(messages, configuration, continuing, max_tokens, "")
}

/// Resolve relevance before plugin hooks, from the same selected and
/// participant-scoped transcript as the ordinary rolling digest.
pub(crate) fn project_for_input(
    mut messages: Vec<ChatMessage>, configuration: &ChatConfigurationResult,
    continuing: bool, max_tokens: i32, input: &str,
) -> Result<Vec<PromptTurn>, AiServiceError> {
    if let Some(index) = messages.iter().rposition(|message| message.sender == "summary") {
        messages.drain(..index);
    }
    messages.retain(|message| message.displayMode != ChatMessageDisplayMode::HIDDEN_PLACEHOLDER
        && matches!(message.sender.as_str(), "ai" | "user" | "summary"));
    let boundary = live_start(&messages, continuing);
    let live = messages.split_off(boundary);
    let count = messages.len();
    let allowance = if max_tokens > 0 { max_tokens as usize / 4 } else { RECENT_TOKENS + DIGEST_TOKENS };
    let recent_limit = RECENT_TOKENS.min(allowance * 3 / 4);
    let digest_limit = DIGEST_TOKENS.min(allowance / 4);
    let mut remaining = recent_limit;
    let mut recent = Vec::new();
    let mut older = Vec::new();
    let mut previous = String::new();
    // Leave space for the question that prompted even a very long reply.
    let cap = (recent_limit / 2).saturating_sub(TURN_COST);
    for (index, mut message) in messages.into_iter().rev().enumerate() {
        if message.sender == "summary" {
            previous = history_text(message.displayText()).into_owned();
            continue;
        }
        if index >= HISTORY_ROWS { continue; }
        let ai = message.sender == "ai";
        let text = match message.parts.as_mut_slice() {
            [part] if part.kind == MessagePartKind::Markdown && !(ai && part.incomplete) =>
                std::mem::take(&mut part.content),
            _ if ai => final_text(&message),
            _ => message.displayText(),
        };
        if text.trim().is_empty() { continue; }
        let text = history_text(text).into_owned();
        let timestamp = message.timestamp;
        let notice = ai && (message.pluginExtensions.contains_key("host.moss.schedule")
            || message.pluginExtensions.contains_key("host.moss.intervention"));
        let turn = if notice {
            PromptTurn::new(PromptTurnKind::ASSISTANT, text)
        } else {
            let Some(turn) = AIMessageManager::speaker_turn(message, configuration, Some(text))? else { continue; };
            turn
        };
        // Once a turn rolls into the digest, older rows need no token counts.
        let room = remaining.saturating_sub(TURN_COST);
        if older.is_empty() && recent.len() < RECENT_MESSAGES && cap > 0 && room > 0 {
            if let Some(size) = fitted_cost(&turn.content, cap.min(room)) {
                remaining -= size + TURN_COST;
                recent.push(turn);
                continue;
            }
            if cap <= room {
                let text = clip(&turn.content, cap);
                remaining = remaining.saturating_sub(cost(&text) + TURN_COST);
                recent.push(PromptTurn::new(turn.kind, text));
                continue;
            }
        }
        older.push((turn.kind, timestamp, turn.content));
    }
    let mut history = Vec::new();
    let (digest, matched) = retrieval::digest(&older, &previous, input, digest_limit);
    if !digest.is_empty() { history.push(PromptTurn::new(PromptTurnKind::SUMMARY, digest)); }
    AppLogger::v_with_level("MossContext", &format!(
        "history rows={count} recent={} recentEstimate={} condensed={} digestEstimate={} live={} matched={matched}",
        recent.len(), recent_limit - remaining, older.len(),
        history.first().map_or(0, |turn| cost(&turn.content)), live.len(),
    ), operit_util::AppLogger::VERBOSE_LEVEL_2);
    history.extend(recent.into_iter().rev());
    history.extend(AIMessageManager::getMemoryFromMessages(live, configuration)?);
    Ok(history)
}

/// Read one page of historical evidence only in the foreground Moss tool.
/// Return model-facing text from the caller's selected revision, never the
/// hidden reasoning, the raw argument object, or the result of a memory read.
pub(crate) fn recall(
    history: &ChatHistoryManager,
    query: &str,
    before: Option<i64>,
    timestamp: Option<i64>,
    sequence: Option<i32>,
    offset: usize,
) -> Result<serde_json::Value, String> {
    use operit_tools::ToolExecutionManager::ToolExecutionManager;

    let caller = ToolExecutionManager::currentToolRuntimeContext()
        .filter(|context| context.callerChatId.as_deref() == Some(MOSS_CHAT_ID))
        .ok_or("History requires a foreground Moss conversation.")?;
    let author = caller.callerParticipantId.as_deref().ok_or("Missing Moss participant.")?;
    let filter = query.trim().to_lowercase();
    if filter.chars().count() > 100 || timestamp.is_none() && (sequence.is_some() || offset != 0) {
        return Err("Use a short search or specify the exact message timestamp for a page.".into());
    }
    if timestamp.is_some() && (before.is_some() || !filter.is_empty()) {
        return Err("Choose a history search or an exact message.".into());
    }
    let with_usage = |mut result: serde_json::Value| {
        if let Some(usage) = operit_providers::chat::EnhancedAIService::current_moss_request_usage() {
            result["requestUsage"] = usage;
        }
        result
    };
    if let Some(at) = timestamp {
        let messages = history.loadMessagesByTimestamp(MOSS_CHAT_ID, &[at]).map_err(|error| error.to_string())?;
        return history_page(&messages, &caller.extensionOwner, author, "", true, sequence, offset).map(with_usage);
    }
    // A targeted lookup can walk four small pages in one tool request.
    // Drop each hydrated page before loading the next, keep the exclusive
    // cursor at the last inspected row even when a page contains no hits.
    let mut cursor = before;
    let mut pages = if filter.is_empty() { 1 } else { 4 };
    loop {
        let messages = history.loadChatMessagesDesc(MOSS_CHAT_ID.into(), 24, cursor)
            .map_err(|error| error.to_string())?;
        let result = history_page(&messages, &caller.extensionOwner, author, &filter, false, None, 0)?;
        cursor = result["before"].as_i64();
        pages -= 1;
        if pages == 0 || cursor.is_none() || result["matches"].as_array().is_some_and(|hits| !hits.is_empty()) {
            return Ok(with_usage(result));
        }
    }
}

fn history_page(
    messages: &[ChatMessage],
    owner: &str,
    author: &str,
    filter: &str,
    exact: bool,
    sequence: Option<i32>,
    offset: usize,
) -> Result<serde_json::Value, String> {
    use operit_tools::runtime_support::MOSS_MEMORY_TOOL_NAME;
    use serde_json::json;

    let mut matches = Vec::new();
    let mut cursor = None;
    for message in messages {
        cursor = Some(message.timestamp);
        if message.displayMode == ChatMessageDisplayMode::HIDDEN_PLACEHOLDER
            || !matches!(message.sender.as_str(), "user" | "ai") { continue; }
        let text = || history_text(if message.sender == "user" { message.displayText() } else { final_text(message) });
        let same_author = message.sender == "ai" && message.pluginExtensions
            .get(owner).and_then(|v| v["participantId"].as_str()) == Some(author);
        let turn_usage = (same_author && (message.inputTokens > 0 || message.outputTokens > 0))
            .then(|| json!({
                "scope":"selected_reply_total", "model":message.modelName,
                "input":message.inputTokens, "cachedInput":message.cachedInputTokens,
                "uncachedInput":(message.inputTokens - message.cachedInputTokens).max(0),
                "output":message.outputTokens,
            }));
        let mut results = message.parts.iter().filter(|part| {
            same_author && part.kind == MessagePartKind::ToolResult && !part.incomplete
                && part.toolName.as_deref().is_some_and(|name| !name.is_empty() && name != MOSS_MEMORY_TOOL_NAME)
        });
        if exact {
            let result = match sequence {
                Some(index) => {
                    let part = results.find(|part| part.sequence == index)
                        .ok_or("That tool result is unavailable to this participant.")?;
                    history_text(part.attributes.get("model_content").unwrap_or(&part.content).as_str())
                }
                None => text(),
            };
            let mut chars = result.chars().skip(offset);
            let page: String = chars.by_ref().take(1600).collect();
            let next = chars.next().map(|_| offset + 1600);
            return Ok(json!({"timestamp": message.timestamp, "sequence": sequence, "text": page,
                "turnUsage":turn_usage, "nextOffset":next}));
        }
        let text = text();
        let hit = retrieval::locate(&text, filter);
        let text_matches = filter.is_empty() || hit.is_some();
        let tools: Vec<_> = results.filter(|part| text_matches
            || part.toolName.as_ref().is_some_and(|name| retrieval::locate(name, filter).is_some()))
            .take(8).map(|part| json!({"sequence": part.sequence, "name": part.toolName})).collect();
        if tools.is_empty() && (!text_matches || text.is_empty()) { continue; }
        matches.push(json!({"timestamp":message.timestamp, "speaker":message.sender, "turnUsage":turn_usage,
            "text":retrieval::snippet(&text, hit, 105), "results":tools}));
        if matches.len() == 5 { break; }
    }
    if exact { return Err("Moss message is unavailable.".into()); }
    let more = messages.len() == 24 || matches.len() == 5;
    Ok(json!({"matches": matches, "before": cursor.filter(|_| more)}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_model::MessagePart::MessagePart;
    use serde_json::json;

    #[test]
    fn moss_exact_pages_count_unicode_scalars_and_stop_on_the_last_full_page() {
        for n in [0, 1599, 1600, 1601, 3200, 3201] {
            let text = "🌱中a".chars().cycle().take(n).collect::<String>();
            let row = ChatMessage::new_with_markdown_timestamp("user".into(), text.clone(), 42);
            let mut joined = String::new();
            let mut offset = 0;
            loop {
                let got = history_page(std::slice::from_ref(&row), "owner", "p", "", true, None, offset).unwrap();
                joined.push_str(got["text"].as_str().unwrap());
                if offset + 1600 >= n {
                    assert!(got["nextOffset"].is_null());
                    break;
                }
                offset += 1600;
                assert_eq!(got["nextOffset"], offset);
            }
            assert_eq!(joined, text);
        }
    }

    #[test]
    fn recall_pages_are_scoped_to_the_selected_participant_and_model_view() {
        let mut result = MessagePart::toolResult("r".into(), 1, Some("a".into()), "read_file".into(),
            "success".into(), "display only".into());
        result.attributes.insert("model_content".into(), format!("{}end", "测".repeat(1600)));
        let memory = MessagePart::toolResult("m".into(), 2, Some("b".into()),
            operit_tools::runtime_support::MOSS_MEMORY_TOOL_NAME.into(), "success".into(), "private".into());
        let mut reply = ChatMessage::new_with_timestamp("ai".into(), vec![
            MessagePart::thinking("t".into(), 0, "reasoning".into()), result, memory,
            MessagePart::markdown("a".into(), 3, "Report done".into()),
        ], 123);
        reply.pluginExtensions.insert("owner".into(), json!({"participantId":"p"}));
        reply.inputTokens = 101;
        reply.cachedInputTokens = 93;
        reply.outputTokens = 17;
        let history = [reply];
        let hits = history_page(&history, "owner", "p", "report", false, None, 0).unwrap();
        assert_eq!(hits["matches"][0]["results"], json!([{"name":"read_file","sequence":1}]));
        assert_eq!(hits["matches"][0]["text"], "Report done");
        assert_eq!(hits["matches"][0]["turnUsage"]["input"], 101);
        assert_eq!(hits["matches"][0]["turnUsage"]["uncachedInput"], 8);
        let other = history_page(&history, "owner", "other", "report", false, None, 0).unwrap();
        assert!(other["matches"][0]["turnUsage"].is_null());
        assert_eq!(other["matches"][0]["results"], json!([]));
        let page = |author: &str, sequence, offset| history_page(&history, "owner", author, "", true, Some(sequence), offset);
        assert_eq!(page("p", 1, 0).unwrap()["nextOffset"], 1600);
        assert_eq!(page("p", 1, 1600).unwrap()["text"], "end");
        assert!(page("p", 2, 0).is_err());
        assert!(page("other", 1, 0).is_err());
        assert!(page("p", 0, 0).is_err());
    }

    #[test]
    fn targeted_projection_recovers_the_old_selected_topic_without_replaying_the_tool_trace() {
        let profile = json!({
            "id":"speaker","name":"Author","avatarUri":null,"introPrompt":"","userPreferencesText":"",
            "openingStatement":"","modelBinding":{"providerId":"p","modelId":"m"},"ttsConfigId":"voice",
            "toolAccess":{"enabled":false,"allowedBuiltinTools":[],"allowedPackages":[],
                "allowedSkills":[],"allowedMcpServers":[]},"resources":[]
        });
        let mut configuration: ChatConfigurationResult = serde_json::from_value(json!({
            "contextKey":"moss","historyPolicy":{"isolateParticipants":true,"labelUserMessages":true},
            "profile":profile,"participants":[profile],"executionData":{}
        })).unwrap();
        configuration.extensionOwner = "owner".into();
        let mut answer = ChatMessage::new_with_timestamp("ai".into(), vec![
            MessagePart::thinking("t".into(), 0, "private reasoning".into()),
            MessagePart::markdown("d".into(), 1, "obsolete draft".into()),
            MessagePart::toolResult("r".into(), 2, Some("id".into()), "read_file".into(),
                "success".into(), "private tool data".into()),
            MessagePart::markdown("a".into(), 3, "由京都站出发".into()),
        ], 25);
        answer.pluginExtensions.insert("owner".into(), json!({"participantId":"speaker"}));
        let mut messages = vec![
            ChatMessage::new_with_markdown_timestamp("user".into(), "京都旅行安排".into(), 24),
            answer,
        ];
        for i in 26..110 {
            messages.push(ChatMessage::new_with_markdown_timestamp(
                "user".into(), format!("issue {i} {}", "context ".repeat(40)), i,
            ));
        }
        let turns = project_for_input(messages, &configuration, false, 100_000, "上次京都旅行从哪里出发").unwrap();
        assert_eq!(turns[0].kind, PromptTurnKind::SUMMARY);
        let digest = &turns[0].content;
        assert!(digest.contains("京都旅行") && digest.contains("由京都站出发"));
        assert!(!digest.contains("private") && !digest.contains("obsolete"));
        assert!(cost(digest) <= DIGEST_TOKENS && turns.len() <= RECENT_MESSAGES + 1);
        assert!(turns.iter().all(|turn| turn.parts.is_empty()));
    }

    #[test]
    fn targeted_history_cursor_is_the_last_scanned_row_even_without_hits() {
        let messages: Vec<_> = (1..=24).rev().map(|at|
            ChatMessage::new_with_markdown_timestamp("user".into(), "archive".into(), at)
        ).collect();
        let empty = history_page(&messages, "owner", "speaker", "other", false, None, 0).unwrap();
        assert_eq!(empty["before"], 1);
        let hits = history_page(&messages, "owner", "speaker", "archive", false, None, 0).unwrap();
        assert_eq!(hits["matches"].as_array().unwrap().len(), 5);
        assert_eq!(hits["before"], 20);
    }
}
