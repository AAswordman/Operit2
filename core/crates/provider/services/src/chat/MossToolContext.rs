//! Request-only budgets for active Moss tool exchanges. The owning stream
//! and private task trace retain the complete semantic events.
use super::*;
use crate::chat::llmprovider::MediaLinkParser::MediaLinkParser;
use operit_tools::runtime_support::{MOSS_CHECKPOINT_TOOL_NAME, MOSS_REPOSITORY_EVIDENCE_HEADER};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Scope { Foreground, Background }

impl Scope {
    pub(super) fn for_request(
        chat: Option<&str>, function: &FunctionType, prompt: &PromptFunctionType,
        subtask: bool, unattended: bool, text_only: bool,
    ) -> Option<Self> {
        if chat != Some(operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID)
            || *function != FunctionType::CHAT || *prompt != PromptFunctionType::CHAT || text_only {
            return None;
        }
        match (subtask, unattended) {
            (_, true) => Some(Self::Background),
            (false, false) => Some(Self::Foreground),
            (true, false) => None,
        }
    }

    pub(super) fn soft_limit(self, model_limit: i32) -> i64 {
        let limit = match self { Self::Foreground => 24_000, Self::Background => 16_000 };
        if model_limit > 0 { limit.min(i64::from(model_limit) * 3 / 5) } else { limit }
    }
}

/// A resumed assistant turn can contain many batches. Conversely a parallel
/// batch can have separate result turns. Identify it by semantic boundaries,
/// independent of whether the provider uses native calls or text markup.
fn old_results(history: &[PromptTurn]) -> (Vec<(usize, usize)>, bool) {
    let mut results = Vec::new();
    let mut newest = 0;
    let mut checkpoint = false;
    let mut pending = BTreeSet::new();
    let mut start = true;
    for (row, turn) in history.iter().enumerate() {
        if matches!(turn.kind, PromptTurnKind::USER | PromptTurnKind::SYSTEM | PromptTurnKind::SUMMARY) {
            pending.clear();
            start = true;
        }
        if turn.kind == PromptTurnKind::TOOL_RESULT && pending.is_empty() { start = true; }
        for (index, part) in turn.parts.iter().enumerate() {
            if part.isValidatedToolCall() {
                if !start { pending.clear(); }
                start = true;
                pending.insert(part.toolCallId.as_deref().expect("validated call"));
                continue;
            }
            if part.kind != MessagePartKind::ToolResult || part.incomplete { continue; }
            let Some(id) = part.toolCallId.as_deref().filter(|s| !s.is_empty()) else { continue; };
            if start {
                newest = results.len();
                checkpoint = false;
                start = false;
            }
            let paired = pending.remove(id);
            checkpoint |= paired && part.toolName.as_deref() == Some(MOSS_CHECKPOINT_TOOL_NAME)
                && part.attributes.get("status").is_some_and(|v| v == "success");
            results.push((row, index));
        }
    }
    results.truncate(newest);
    (results, checkpoint)
}

pub(super) fn compact(history: &mut [PromptTurn], window: i64, scope: Scope, model_limit: i32) -> usize {
    let threshold = scope.soft_limit(model_limit);
    if window < threshold && scope == Scope::Foreground { return 0; }
    let (mut old, checkpoint) = old_results(history);
    if old.is_empty() || (window < threshold && !checkpoint) { return 0; }
    // Reserve existing excerpts before dividing the remaining allowance.
    // Re-excerpting a flattened page can split its cursor/version pair and
    // invalidates an otherwise stable prefix every time another batch arrives.
    let (allowance, cap) = match (scope, checkpoint) {
        (Scope::Foreground, _) => (3600usize, 640),
        (Scope::Background, true) => (1200, 240),
        (Scope::Background, false) => (2000, 384),
    };
    const MIN_EXCERPT: usize = 96;
    let mut remaining = allowance.min(threshold as usize / 5) * 2 / 3;
    // Keep a small, stable prefix of compact source tables as whole records.
    // Cutting through a JSON array or table makes it impossible to verify that
    // every row was read. Large pages still use the ordinary excerpt budget.
    let mut repository_budget = if scope == Scope::Background {
        8_192.min(threshold as usize / 2)
    } else {
        0
    };
    let mut changed = 0;
    old.retain(|&(row, index)| {
        let part = &mut history[row].parts[index];
        if part.attributes.get("moss_excerpt").is_some_and(|v| v == "true") {
            remaining = remaining.saturating_sub(part.content.chars().count());
            return false;
        }
        // Repeated short acknowledgements consume only their actual length.
        // A media link can still expand even when its tag is short.
        let text = part.attributes.get("model_content").unwrap_or(&part.content);
        if part.toolName.as_deref() == Some("visit_web") && text.len() <= repository_budget
            && text.lines().next() == Some(MOSS_REPOSITORY_EVIDENCE_HEADER)
            && (part.attributes.contains_key("model_content") || part.attributes.contains_key("moss_repository_evidence")) {
            repository_budget -= text.len();
            changed += usize::from(project_model_payload(part));
            part.attributes.insert("moss_repository_evidence".into(), "true".into());
            return false;
        }
        let length = text.chars().take(MIN_EXCERPT + 1).count();
        if length <= MIN_EXCERPT && !text.contains('<') {
            remaining = remaining.saturating_sub(length);
            changed += usize::from(project_model_payload(part));
            return false;
        }
        true
    });
    if old.is_empty() { return changed; }
    let per_result = (remaining / old.len()).clamp(MIN_EXCERPT, cap);
    for (row, index) in old {
        let part = &mut history[row].parts[index];
        let projected = project_model_payload(part);
        let text = &part.content;
        let tags = text.contains('<');
        if text.chars().nth(per_result).is_none()
            && (!tags || (!MediaLinkParser::has_image_links(text) && !MediaLinkParser::has_media_links(text))) {
            changed += usize::from(projected);
            continue;
        }
        let stripped;
        let text = if tags {
            let images = MediaLinkParser::replace_image_links(text, |_| "[earlier image]".into());
            stripped = MediaLinkParser::replace_media_links(&images, |kind, _| format!("[earlier {kind}]"));
            &stripped
        } else { text };
        part.content = if part.toolName.as_deref() == Some("visit_web") {
            web_excerpt(text, per_result)
        } else {
            evidence(text, per_result)
        };
        part.attributes.insert("moss_excerpt".into(), "true".into());
        changed += 1;
    }
    changed
}

/// Match the structured bridge even for a short model payload with a large
/// display body. Providers that serialize parts directly must also remeasure.
fn project_model_payload(part: &mut MessagePart) -> bool {
    let model = part.attributes.remove("model_content");
    let display = part.attributes.remove("display");
    let data = part.attributes.remove("result_data");
    let changed = model.is_some() || display.is_some() || data.is_some();
    if let Some(model) = model { part.content = model; }
    changed
}

const OMITTED: &str = "\n[… earlier result excerpt …]\n";

/// Retain the fields that distinguish a repository, and the actual query
/// paired with each count. The matching tool call still carries the full URL.
/// Reserve a small fixed allowance for these receipts even late in a run.
fn web_excerpt(text: &str, limit: usize) -> String {
    if text.starts_with("GitHub repo: ") || text.starts_with("GitHub search: ") {
        let mut lines = text.lines();
        let mut facts = lines.next().unwrap_or_default().to_owned();
        if let Some(source) = lines.next().filter(|s| s.starts_with("Query: ") || s.starts_with("Source: ")) {
            facts.push('\n');
            facts.push_str(source);
        }
        return evidence(&facts, limit.max(272));
    }
    if text.starts_with("README excerpts (author claims)\n") {
        let content = text.split_once("\nFull visit (VFS text with page header, use read_file or grep_code): ")
            .map_or(text, |(body, _)| body);
        let lines = content.lines().collect::<Vec<_>>();
        let mut summary = String::new();
        if let Some(source) = lines.last().filter(|line| line.starts_with("Source: ")) {
            summary.push_str(source);
            summary.push('\n');
        }
        summary.push_str("README claims: ");
        if let Some(intro) = lines.iter().skip(1).find(|line| line.len() >= 24 && !line.starts_with("Source: ")) {
            summary.extend(intro.chars().take(150));
        }
        for pair in lines.windows(2) {
            if matches!(pair[0].to_ascii_lowercase().as_str(), "architecture" | "how it works"
                | "safety" | "local commands" | "架构" | "实现原理" | "安全") {
                summary.push('\n');
                summary.push_str(pair[0]);
                summary.push_str(": ");
                summary.extend(pair[1].chars().take(145));
            }
        }
        return evidence(&summary, limit.max(440));
    }
    if text.starts_with("Visit key: ") {
        for marker in ["\n\nContent Preview:\n", "\n\nContent:\n"] {
            if let Some((_, body)) = text.split_once(marker) {
                return evidence(body, limit);
            }
        }
    }
    evidence(text, limit)
}

/// Only inspect model-facing evidence. Preserve scalar locators and failure
/// reasons buried between long fields without copying arrays or display data.
fn evidence(text: &str, limit: usize) -> String {
    if text.chars().nth(limit).is_none() { return text.to_owned(); }
    let mut facts = String::new();
    // A plain log or a top-level array cannot carry receipt fields.
    let parsed = text.trim_start().starts_with('{').then(|| serde_json::from_str::<Value>(text));
    let mut body = text;
    if let Some(Ok(Value::Object(fields))) = &parsed {
        // A live receipt is actionable only with its complete native handle.
        // It may be longer than the ordinary 96-character excerpt budget.
        if fields.get("sessionState").is_some_and(|s| s == "running")
            && fields.get("state").is_some_and(|s| s == "running") {
            if let (Some(node), Some(handle)) = (fields.get("nodeId").and_then(Value::as_str),
                fields.get("sessionId").and_then(Value::as_str)) {
                if !node.is_empty() && handle.starts_with(&format!("terminal://{node}/"))
                    && handle.len() <= 360 && !handle.chars().any(char::is_control) {
                    return json!({"state":"running","nodeId":node,"sessionId":handle,
                        "sessionState":"running","commandRunning":true}).to_string();
                }
            }
        }
        if fields.get("sessionState").is_some_and(|s| s == "closed") {
            if let Some(output) = fields.get("output").or_else(|| fields.get("content")).and_then(Value::as_str) {
                body = output;
            }
        }
        // read_file returns the body before its routing and paging metadata.
        // Taking the suffix of the serialized object loses the last file lines.
        if fields.contains_key("path") && fields.contains_key("returnedBytes") {
            if let Some(content) = fields.get("content").and_then(Value::as_str) {
                body = content;
            }
        }
        // A split UTF-8 line has no nextOffset. Preserve the byte cursor
        // and validator together even when the path is long.
        for key in ["error", "reason", "exitCode", "exit_code", "artifactId",
            "state", "sessionState", "timedOut", "commandRunning",
            "nextByteOffset", "version", "nextOffset", "cursor", "path", "nodeId",
            "sessionId", "truncated", "matched", "url", "stage", "decision", "status"] {
            if key == "sessionId" && fields.get("sessionState").is_some_and(|s| s == "closed") { continue; }
            let Some(value) = fields.get(key).filter(|v| v.is_string() || v.is_number() || v.is_boolean()) else { continue; };
            let line = format!("{key}={value}\n");
            let budget = if key == "version" && fields.get("nextByteOffset").is_some_and(Value::is_number) {
                limit.saturating_sub(OMITTED.chars().count())
            } else { limit / 2 };
            if facts.chars().count() + line.chars().count() <= budget { facts.push_str(&line); }
        }
    }
    let cleaned;
    if body.contains(OMITTED) {
        cleaned = body.replace(OMITTED, "");
        body = &cleaned;
    }
    let remaining = limit - facts.chars().count();
    if body.chars().nth(remaining).is_none() {
        facts.push_str(body);
    } else {
        let available = remaining.saturating_sub(OMITTED.chars().count());
        let front = available * 2 / 3;
        facts.extend(body.chars().take(front));
        facts.push_str(OMITTED);
        let tail = body.char_indices().rev().take(available - front).last();
        if let Some((start, _)) = tail { facts.push_str(&body[start..]); }
    }
    facts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_arrays_unicode_and_existing_omission_markers_keep_exact_boundaries() {
        let raw = json!(["文".repeat(600), {"nodeId":"not a receipt"}]).to_string();
        let excerpt = evidence(&raw, 96);
        assert!(excerpt.starts_with("[\"文") && excerpt.ends_with("receipt\"}]"));
        assert_eq!(excerpt.chars().count(), 96);
        assert!(!excerpt.contains("nodeId="));
        let prior = format!("{}{}{}", "🌱".repeat(200), OMITTED, "尾".repeat(200));
        let excerpt = evidence(&prior, 96);
        assert_eq!(excerpt.matches(OMITTED).count(), 1);
        assert_eq!(excerpt.chars().count(), 96);
        assert!(excerpt.starts_with('🌱') && excerpt.ends_with('尾'));
        let mut image = result("a", "read_file");
        image.content = "<LINK TYPE='IMAGE' ID='x'/>".into();
        let mut turns = vec![PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![
            call("a", "read_file"), image, call("b", "read_file"), result("b", "read_file"),
        ])];
        assert_eq!(compact(&mut turns, 25_000, Scope::Foreground, 80_000), 1);
        assert_eq!(turns[0].parts[1].content, "[earlier image]");
    }

    #[test]
    fn terminal_compaction_keeps_the_exact_pending_owner_and_drops_closed_handles() {
        let id = format!("terminal://desk/{}", "z".repeat(100));
        let mut receipt = json!({"nodeId":"desk","sessionId":id,"state":"running",
            "sessionState":"running","output":"raw".repeat(500)});
        let summary = evidence(&receipt.to_string(),96);
        assert!(summary.contains(&id) && !summary.contains("raw"));
        receipt["sessionState"] = json!("closed");
        receipt["state"] = json!("completed");
        receipt["exitCode"] = json!(0);
        let done = evidence(&receipt.to_string(),96);
        assert!(!done.contains(&id) && done.contains("exitCode=0"));
        assert!(done.chars().count() <= 96);
    }

    #[test]
    fn old_web_results_keep_fields_and_query_instead_of_transport_headers() {
        let fields = "GitHub repo: owner/app lang=Python license=MIT stars=417 forks=23 pushed=2026-12-24T04:00:00Z";
        let model = format!("{fields}\nSource: https://api.github.com/repos/owner/app\ndescription: {}", "x".repeat(500));
        let summary = web_excerpt(&model, 96);
        assert!(summary.contains(fields) && summary.contains("/repos/owner/app"));
        let query = "GitHub search: total_count=123 returned=30 shown=30 incomplete_results=false\nQuery: https://api.github.com/search/repositories?q=desktop";
        assert_eq!(web_excerpt(&format!("{query}\n{}", "row".repeat(400)), 96), query);
        assert_eq!(web_excerpt("Visit key: id\n\nResults:\n1\n\nContent:\nActual body", 96), "Actual body");
    }

    fn call(id: &str, name: &str) -> MessagePart {
        MessagePart::toolCall(format!("call-{id}"), 0, id.into(), name.into(), BTreeMap::new())
    }

    fn result(id: &str, name: &str) -> MessagePart {
        MessagePart::toolResult(format!("result-{id}"), 0, Some(id.into()), name.into(),
            "success".into(), "证据".repeat(1600))
    }

    #[test]
    fn background_compaction_keeps_bounded_source_tables_complete_across_rounds() {
        let mut evidence = result("evidence", "visit_web");
        let table = format!("{MOSS_REPOSITORY_EVIDENCE_HEADER}\n{}\n| final model | 20/30 |", "model row\n".repeat(70));
        let mut forged = result("page", "visit_web");
        forged.content = table.clone();
        evidence.attributes.insert("model_content".into(), table.clone());
        let mut history = vec![
            PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![
                call("evidence", "visit_web"), call("page", "visit_web"), evidence, forged,
            ]),
            PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![
                call("next", "read_file"), result("next", "read_file"),
            ]),
        ];
        assert_eq!(compact(&mut history, 18_000, Scope::Background, 128_000), 2);
        assert_eq!(history[0].parts[2].content, table);
        assert!(history[0].parts[3].attributes.contains_key("moss_excerpt"));
        assert_eq!(compact(&mut history, 22_000, Scope::Background, 128_000), 0);
        assert_eq!(history[0].parts[2].content, table);
    }

    #[test]
    fn only_main_moss_and_unattended_moss_have_a_tool_budget() {
        let chat = operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID;
        let select = |id, subtask, unattended, text| Scope::for_request(
            Some(id), &FunctionType::CHAT, &PromptFunctionType::CHAT, subtask, unattended, text);
        assert_eq!(select(chat, false, false, false), Some(Scope::Foreground));
        assert_eq!(select(chat, true, true, false), Some(Scope::Background));
        assert_eq!(select("ordinary", true, true, false), None);
        assert_eq!(select("ordinary", false, false, false), None);
        assert_eq!(select(chat, true, false, false), None);
        assert_eq!(select(chat, false, false, true), None);
        assert_eq!(Scope::Foreground.soft_limit(10_000), 6_000);
        assert_eq!(Scope::Background.soft_limit(100_000), 16_000);
    }

    #[test]
    fn resumed_single_turn_keeps_entire_newest_parallel_batch_in_both_protocols() {
        let parts = vec![
            call("old", "read_file"), result("old", "read_file"),
            call("a", "read_file"), call("b", "read_file"),
            result("a", "read_file"), result("b", "read_file"),
        ];
        let mut history = vec![PromptTurn::from_parts(PromptTurnKind::ASSISTANT, parts.clone())];
        assert_eq!(compact(&mut history, 16_000, Scope::Background, 100_000), 1);
        let projected = &history[0].parts;
        assert_eq!(projected[0], parts[0]);
        assert!(projected[1].content.chars().count() <= 384);
        assert_eq!(projected[2..], parts[2..]);
        for native in [true, false] {
            let compiled = StructuredToolCallBridge::compileHistoryForProvider(&history, native);
            let ids = compiled.iter().flat_map(|t| &t.parts)
                .filter_map(|p| p.toolCallId.as_deref()).collect::<Vec<_>>();
            assert_eq!(ids, ["old", "old", "a", "b", "a", "b"]);
        }
    }

    #[test]
    fn a_successful_checkpoint_releases_old_payload_but_keeps_locators_and_failure() {
        let mut old = result("a", "read_file");
        old.attributes.insert("status".into(), "error".into());
        old.attributes.insert("model_content".into(), json!({
            "data":"x".repeat(4000), "path":"/work/report.md", "error":"permission denied",
            "status":"failed", "tail":"y".repeat(4000)
        }).to_string());
        old.attributes.insert("result_data".into(), "display-only".into());
        let mut checkpoint = result("b", MOSS_CHECKPOINT_TOOL_NAME);
        checkpoint.attributes.insert("status".into(), "error".into());
        let mut history = vec![
            PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![call("a","read_file"), old]),
            PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![call("b", MOSS_CHECKPOINT_TOOL_NAME)]),
            PromptTurn::from_parts(PromptTurnKind::TOOL_RESULT, vec![checkpoint]),
        ];
        assert_eq!(compact(&mut history, 9_000, Scope::Background, 100_000), 0);
        history[2].parts[0].attributes.insert("status".into(), "success".into());
        assert_eq!(compact(&mut history, 9_000, Scope::Background, 100_000), 1);
        let old = &history[0].parts[1];
        assert!(old.content.contains("/work/report.md") && old.content.contains("permission denied"));
        assert!(!old.attributes.contains_key("result_data") && old.content.chars().count() <= 240);
        assert_eq!(old.attributes["status"], "error");
        assert_eq!(compact(&mut history, 9_000, Scope::Background, 100_000), 0);
    }

    #[test]
    fn a_remote_page_keeps_the_body_suffix_instead_of_the_metadata_suffix() {
        let node = format!("core-{}", "x".repeat(46));
        let mut page = result("a", "read_file");
        page.attributes.insert("model_content".into(), json!({
            "byteOffset":0,"content":format!("BEGIN=137\n{}\nEND=219\n", "x".repeat(38043)),
            "nextByteOffset":null,"nextOffset":null,"nodeId":node,"offset":1,
            "path":format!("{node}:/tmp/example/a.txt"),"returnedBytes":38062,
            "returnedLines":97,"size":38062,"source":"text","truncated":false,
            "version":"W/38062@1797675054"
        }).to_string());
        let last = result("b", "read_file");
        let mut turns = vec![
            PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![call("a", "read_file"), page]),
            PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![call("b", "read_file"), last.clone()]),
        ];
        assert_eq!(compact(&mut turns, 50_000, Scope::Foreground, 128_000), 1);
        let excerpt = &turns[0].parts[1].content;
        assert!(excerpt.contains("BEGIN=137") && excerpt.ends_with("END=219\n"));
        assert!(excerpt.contains("/tmp/example/a.txt") && excerpt.contains("W/38062"));
        assert!(excerpt.chars().count() <= 640);
        assert_eq!(turns[1].parts[1], last);
        assert_eq!(compact(&mut turns, 27_102, Scope::Foreground, 128_000), 0);
        let tiny = json!({"path":"/a","content":"done","returnedBytes":4,"extra":"y".repeat(500)});
        let short = evidence(&tiny.to_string(), 96);
        assert_eq!(short.matches("done").count(), 1);
    }

    #[test]
    fn large_split_line_keeps_the_byte_cursor_and_version_across_a_checkpoint() {
        let mut history = Vec::new();
        for i in 0..12 {
            let id = format!("file-{i}");
            let mut page = result(&id, "read_file");
            page.attributes.insert("model_content".into(), json!({
                "path":"/work/large.md", "content":"资料".repeat(4096),
                "version":"W/900000@2026-12-19T06:23:01Z", "nextOffset":null,
                "nextByteOffset":(i + 1) * 4096, "partialLine":true, "truncated":true,
            }).to_string());
            history.push(PromptTurn::from_parts(PromptTurnKind::ASSISTANT,
                vec![call(&id, "read_file"), page]));
        }
        let newest = vec![call("saved", MOSS_CHECKPOINT_TOOL_NAME), result("saved", MOSS_CHECKPOINT_TOOL_NAME)];
        history.push(PromptTurn::from_parts(PromptTurnKind::ASSISTANT, newest.clone()));
        assert_eq!(compact(&mut history, 100_000, Scope::Background, 128_000), 12);
        for (i, row) in history[..12].iter().enumerate() {
            let page = &row.parts[1];
            assert!(page.content.contains(&format!("nextByteOffset={}", (i + 1) * 4096)));
            assert!(page.content.contains("W/900000@2026-12-19T06:23:01Z"));
            assert!(page.content.chars().count() <= 96);
            assert!(!page.attributes.contains_key("model_content"));
        }
        assert_eq!(history[12].parts, newest);
        assert_eq!(compact(&mut history, 17_000, Scope::Background, 128_000), 0);
    }

    #[test]
    fn growing_background_history_never_rewrites_an_earlier_excerpt() {
        let mut history = Vec::new();
        let mut first = None;
        for round in 0..37 {
            let id = format!("page-{round}");
            let mut page = result(&id, "read_file");
            page.attributes.insert("model_content".into(), json!({
                "path": "/notes", "content": format!("page {round} {} end", "文".repeat(4000)),
                "returnedBytes": 12000, "nextByteOffset": 12000 * (round + 1),
                "version": "W/500000@2026-12-19T06:23:01Z"
            }).to_string());
            let newest = vec![call(&id, "read_file"), page];
            history.push(PromptTurn::from_parts(PromptTurnKind::ASSISTANT, newest.clone()));
            let count = compact(&mut history, 37_000, Scope::Background, 128_000);
            assert_eq!(count, usize::from(round > 0));
            assert_eq!(history.last().unwrap().parts, newest);
            if round > 0 {
                let excerpt = &history[0].parts[1];
                assert!(excerpt.content.contains("nextByteOffset=12000"));
                assert!(excerpt.content.contains("W/500000@2026-12-19T06:23:01Z"));
                assert_eq!(&*first.get_or_insert_with(|| excerpt.clone()), excerpt);
            }
        }
        let saved = vec![call("saved", MOSS_CHECKPOINT_TOOL_NAME), result("saved", MOSS_CHECKPOINT_TOOL_NAME)];
        history.push(PromptTurn::from_parts(PromptTurnKind::ASSISTANT, saved.clone()));
        assert_eq!(compact(&mut history, 9_000, Scope::Background, 128_000), 1);
        assert_eq!(history[0].parts[1], first.unwrap());
        assert_eq!(history.last().unwrap().parts, saved);
        assert_eq!(compact(&mut history, 40_000, Scope::Background, 128_000), 0);
    }

    #[test]
    fn short_acknowledgements_do_not_displace_page_evidence() {
        let mut history = Vec::new();
        for i in 0..20 {
            let id = format!("ack-{i}");
            let mut ack = result(&id, "write_file");
            ack.content = "ok".into();
            history.push(PromptTurn::from_parts(PromptTurnKind::ASSISTANT,
                vec![call(&id, "write_file"), ack]));
        }
        let mut page = result("page", "read_file");
        page.content = "data".repeat(60);
        history.push(PromptTurn::from_parts(PromptTurnKind::ASSISTANT,
            vec![call("page", "read_file"), page]));
        history.push(PromptTurn::from_parts(PromptTurnKind::ASSISTANT,
            vec![call("last", "read_file"), result("last", "read_file")]));
        let original = history.clone();
        assert_eq!(compact(&mut history, 40_000, Scope::Background, 128_000), 0);
        assert_eq!(history, original);
    }

    #[test]
    fn short_model_payload_releases_display_copies_without_changing_either_protocol() {
        let mut old = result("old", "read_file");
        old.attributes.insert("model_content".into(), "完整的短正文".into());
        old.attributes.insert("display".into(), "renderer".repeat(500));
        old.attributes.insert("result_data".into(), "display-only".repeat(1000));
        old.attributes.insert("status".into(), "error".into());
        let mut latest = old.clone();
        latest.toolCallId = Some("new".into());
        let original = vec![
            PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![call("old", "read_file"), old]),
            PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![call("new", "read_file"), latest]),
        ];
        let mut projected = original.clone();
        assert_eq!(compact(&mut projected, 40_000, Scope::Background, 128_000), 1);
        assert_eq!(compact(&mut projected, 40_000, Scope::Background, 128_000), 0);
        let part = &projected[0].parts[1];
        assert_eq!(part.content, "完整的短正文");
        assert_eq!(part.attributes, BTreeMap::from([("status".into(), "error".into())]));
        assert_eq!(projected[1], original[1]);
        for native in [true, false] {
            assert_eq!(StructuredToolCallBridge::compileHistoryForProvider(&projected, native),
                StructuredToolCallBridge::compileHistoryForProvider(&original, native));
        }
    }

    #[test]
    fn parallel_results_split_across_turns_stay_together() {
        let mut history = vec![
            PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![call("a", "read_file"), call("b", "read_file")]),
            PromptTurn::from_parts(PromptTurnKind::TOOL_RESULT, vec![result("a", "read_file")]),
            PromptTurn::from_parts(PromptTurnKind::TOOL_RESULT, vec![result("b", "read_file")]),
        ];
        assert_eq!(compact(&mut history, 90_000, Scope::Background, 100_000), 0);
    }

    #[test]
    fn reduce_old_payloads_without_changing_calls_or_new_results() {
        let call = MessagePart::toolCall("tool".into(), 0, "a".into(), "visit_web".into(), BTreeMap::new());
        let mut old = MessagePart::toolResult("first".into(), 1, Some("a".into()), "visit_web".into(),
            "success".into(), "display only".into());
        old.attributes.insert("model_content".into(), format!("first{}end", "很长".repeat(600)));
        let latest = MessagePart::toolResult("next".into(), 2, Some("b".into()), "read_file".into(),
            "success".into(), "abc".repeat(9000));
        let mut history = vec![
            PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![call.clone()]),
            PromptTurn::from_parts(PromptTurnKind::TOOL_RESULT, vec![old.clone()]),
            PromptTurn::from_parts(PromptTurnKind::TOOL_RESULT, vec![latest.clone()]),
        ];
        assert_eq!(compact(&mut history, 23_999, Scope::Foreground, 100_000), 0);
        assert_eq!(history[1].parts[0], old);
        assert_eq!(compact(&mut history, 24_000, Scope::Foreground, 100_000), 1);
        assert_eq!(history[0].parts[0], call);
        assert_eq!(history[1].parts[0].toolCallId, old.toolCallId);
        assert!(history[1].parts[0].content.starts_with("first"));
        assert!(history[1].parts[0].content.ends_with("end"));
        assert!(!history[1].parts[0].attributes.contains_key("model_content"));
        assert_eq!(history[2].parts[0], latest);
        assert_eq!(compact(&mut history, 40_000, Scope::Foreground, 100_000), 0);
    }
}
