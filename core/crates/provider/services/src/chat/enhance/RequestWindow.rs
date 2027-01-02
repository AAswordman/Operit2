use std::sync::{Arc, Weak};
use super::MultiServiceManager::SharedAIServiceHandle;
use crate::chat::llmprovider::AIService::{AIService, InputEstimate};
use crate::chat::llmprovider::StructuredToolCallBridge::StructuredToolCallBridge;
use operit_model::ContextWindowBreakdown::ContextWindowBreakdown;
use operit_model::MessagePart::{MessagePart, MessagePartKind};
use operit_model::MessagePartCodec::MessagePartCodec;
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_model::ToolPrompt::ToolPrompt;
use operit_util::ChatMarkupRegex::ChatMarkupRegex;
use operit_util::ChatUtils::ChatUtils;

/// One successful provider input. Its usage already includes cached prompt tokens.
#[derive(Clone, Debug)]
pub(in crate::chat) struct WindowMeasurement {
    service: Weak<tokio::sync::Mutex<Box<dyn AIService>>>,
    input: InputEstimate,
    measured: i64,
}

impl WindowMeasurement {
    /// Binds the report to the service instance that sent this exact prefix.
    pub(in crate::chat) fn new(service: &SharedAIServiceHandle, input: InputEstimate, measured: i64) -> Self {
        Self { service: Arc::downgrade(service), input, measured }
    }

    /// Only append-only inputs can reuse a measurement. Edits and tool changes invalidate it.
    pub(in crate::chat) fn size(&self, service: &SharedAIServiceHandle, input: &InputEstimate) -> i64 {
        if !self.service.ptr_eq(&Arc::downgrade(service)) || !input.prefix.starts_with(&self.input.prefix) {
            return input.tokens;
        }
        self.measured.saturating_add((input.tokens - self.input.tokens).max(0))
    }
}

/// Retains the exact tools of the latest actual request. History already lives
/// in the execution context, so completing the estimate needs no copied prefix.
#[derive(Clone, Debug, Default)]
pub(in crate::chat) struct PreparedRequestWindow {
    historyLength: usize,
    pub(in crate::chat) input: InputEstimate,
    pub(in crate::chat) availableTools: Vec<ToolPrompt>,
    historyCounts: ContextWindowBreakdown,
    schemaTokens: i64,
}

impl PreparedRequestWindow {
    /// Keeps the per-plugin estimates with this window through all tool rounds.
    pub(in crate::chat) fn with_plugin_tokens(mut tokens: std::collections::BTreeMap<String, i64>) -> Self {
        tokens.retain(|_, count| *count != 0);
        let mut window = Self::default();
        window.historyCounts.systemPromptPluginTokens = tokens;
        window
    }

    /// Counts a one-off preview without retaining the tool declarations.
    pub(in crate::chat) fn preview(
        mut self, history: &[PromptTurn], tools: &[ToolPrompt], size: i64,
    ) -> Option<ContextWindowBreakdown> {
        self.schemaTokens = schema_tokens(tools);
        count_history(&mut self.historyCounts, history, !tools.is_empty());
        self.breakdown(size)
    }

    /// Each execution owns one append-only history after the final prompt hooks.
    pub(in crate::chat) fn advance(&mut self, history: &[PromptTurn], tools: Vec<ToolPrompt>) {
        if self.availableTools.is_empty() != tools.is_empty() {
            self.historyLength = 0;
            self.historyCounts = ContextWindowBreakdown {
                systemPromptPluginTokens: std::mem::take(&mut self.historyCounts.systemPromptPluginTokens),
                ..Default::default()
            };
        }
        if self.availableTools != tools {
            self.schemaTokens = schema_tokens(&tools);
            self.availableTools = tools;
        }
        self.appendHistory(history);
    }

    /// Counts only turns appended since the previous provider request.
    pub(in crate::chat) fn appendHistory(&mut self, history: &[PromptTurn]) {
        count_history(
            &mut self.historyCounts,
            &history[self.historyLength..],
            !self.availableTools.is_empty(),
        );
        self.historyLength = history.len();
    }

    /// Includes the current tool declarations exactly once.
    pub(in crate::chat) fn breakdown(&self, size: i64) -> Option<ContextWindowBreakdown> {
        let mut counts = self.historyCounts.clone();
        counts.toolTokens += self.schemaTokens;
        counts.conversationTokens += self.input.thinking;
        (size > 0 && counts != ContextWindowBreakdown::default()).then_some(counts)
    }

    /// Appends the final pending response only when it has not been committed.
    pub(in crate::chat) fn completeHistory(
        &self,
        history: &mut Vec<PromptTurn>,
        pendingResponse: impl FnOnce() -> Vec<MessagePart>,
    ) {
        // Normal completion has appended this round already. Empty/pure-thinking
        // completion can return earlier; include that response at most once.
        if history.len() == self.historyLength {
            let response = pendingResponse();
            if response.is_empty() {
                return;
            }
            history.push(PromptTurn::from_parts(PromptTurnKind::ASSISTANT, response));
        }
    }
}

/// Computes category token breakdown across system prompt, tools, files, tool results, and conversation.
pub fn calculate_context_window_breakdown(
    prepared_history: &[PromptTurn],
    available_tools: &[ToolPrompt],
    total_window_size: i64,
) -> Option<ContextWindowBreakdown> {
    PreparedRequestWindow::default().preview(prepared_history, available_tools, total_window_size)
}

/// Estimates the declarations shared by all turns in a request.
fn schema_tokens(tools: &[ToolPrompt]) -> i64 {
    StructuredToolCallBridge::buildToolsJson(Some(tools))
        .as_deref()
        .map_or(0, ChatUtils::estimate_token_count)
}

/// Accumulates semantic payloads without rebuilding a provider request.
fn count_history(
    counts: &mut ContextWindowBreakdown,
    prepared_history: &[PromptTurn],
    native: bool,
) {
    for turn in prepared_history {
        let mut text = std::borrow::Cow::Borrowed(&turn.content);
        for part in &turn.parts {
            match part.kind {
                MessagePartKind::ToolCall if !part.isValidatedToolCall() => continue,
                MessagePartKind::ToolCall => {
                    let call = if native {
                        StructuredToolCallBridge::toolCall(part).to_string()
                    } else {
                        MessagePartCodec::assistantMarkup(std::slice::from_ref(part))
                    };
                    counts.toolTokens += ChatUtils::estimate_token_count(&call);
                }
                MessagePartKind::ToolResult => {
                    if part.incomplete || part.toolCallId.as_deref().is_none_or(str::is_empty) {
                        continue;
                    }
                    let payload = part.attributes.get("model_content").unwrap_or(&part.content);
                    counts.toolResultTokens += ChatUtils::estimate_token_count(payload);
                }
                MessagePartKind::Markdown | MessagePartKind::Status => text.to_mut().push_str(&part.content),
                // The serialized input supplies only the reasoning actually sent.
                MessagePartKind::Thinking => continue,
            }
        }
        if text.is_empty() {
            continue;
        }
        match turn.kind {
            PromptTurnKind::SYSTEM => {
                counts.systemPromptTokens += ChatUtils::estimate_token_count(&text);
            }
            PromptTurnKind::TOOL_CALL => {
                counts.toolTokens += ChatUtils::estimate_token_count(&text);
            }
            PromptTurnKind::TOOL_RESULT => {
                counts.toolResultTokens += ChatUtils::estimate_token_count(&text);
            }
            PromptTurnKind::ASSISTANT | PromptTurnKind::SUMMARY | PromptTurnKind::SWITCH => {
                counts.conversationTokens += ChatUtils::estimate_token_count(&text);
            }
            PromptTurnKind::USER => {
                let (file_tokens, text_tokens) = estimate_user_turn_file_and_text_tokens(&text);
                counts.fileTokens += file_tokens;
                counts.conversationTokens += text_tokens;
            }
        }
    }
}

/// Separates attachment markup from authored user text.
fn estimate_user_turn_file_and_text_tokens(content: &str) -> (i64, i64) {
    let mut ranges = ChatMarkupRegex::attachment_ranges(content);
    ranges.extend(ChatMarkupRegex::workspace_attachment_ranges(content));
    if ranges.is_empty() {
        return (0, ChatUtils::estimate_token_count(content));
    }
    ranges.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        if start >= end {
            continue;
        }
        if let Some(last) = merged.last_mut() {
            if start <= last.1 {
                last.1 = last.1.max(end);
                continue;
            }
        }
        merged.push((start, end));
    }
    if merged.is_empty() {
        return (0, ChatUtils::estimate_token_count(content));
    }
    let mut file_tokens = 0i64;
    let mut remainder = String::with_capacity(content.len());
    let mut cursor = 0usize;
    for (start, end) in merged {
        if cursor < start {
            remainder.push_str(&content[cursor..start]);
        }
        file_tokens += ChatUtils::estimate_token_count(&content[start..end]);
        cursor = end;
    }
    if cursor < content.len() {
        remainder.push_str(&content[cursor..]);
    }
    let trimmed_remainder = remainder.trim();
    let text_tokens = if trimmed_remainder.is_empty() {
        0
    } else {
        ChatUtils::estimate_token_count(trimmed_remainder)
    };
    (file_tokens, text_tokens)
}

#[cfg(test)]
mod context_window_breakdown_tests {
    use super::{calculate_context_window_breakdown, ChatUtils, MessagePart, PreparedRequestWindow};
    use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
    use operit_model::ToolPrompt::ToolPrompt;

    /// A package may contribute through composition and finalization in the same request.
    #[tokio::test]
    async fn system_prompt_plugin_tokens_follow_the_window_without_double_counting() {
        use crate::chat::hooks::PromptHookRegistry::{
            measure_prompt, record_plugin_mutation, take_plugin_tokens, PromptHookContext, PromptHookMutation,
        };
        let tokens = measure_prompt(async {
            let mut context = PromptHookContext {
                stage: "compose_system_prompt_sections".into(), system_prompt: Some("base".into()),
                ..Default::default()
            };
            for (owner, text) in [("one", "1111base"), ("two", "1111base22222222")] {
                let change = PromptHookMutation { system_prompt: Some(text.into()), ..Default::default() };
                record_plugin_mutation(owner, &context, &change);
                context.system_prompt = change.system_prompt;
            }
            context.stage = "before_send_to_model".into();
            context.prepared_history.push(PromptTurn::new(PromptTurnKind::SYSTEM, context.system_prompt.take().unwrap()));
            let mut history = context.prepared_history.clone();
            history.push(PromptTurn::new(PromptTurnKind::USER, "unrelated user message"));
            history.push(PromptTurn::new(PromptTurnKind::SYSTEM, "3333"));
            record_plugin_mutation("one", &context, &PromptHookMutation {
                prepared_history: Some(history.clone()), ..Default::default()
            });
            let mut window = PreparedRequestWindow::with_plugin_tokens(take_plugin_tokens());
            let preview = window.clone().preview(&history, &[], 20).unwrap();
            window.advance(&history, vec![ToolPrompt::new("read".into(), "Read".into())]);
            let sent = window.breakdown(20).unwrap();
            assert_eq!(sent.systemPromptTokens, 5);
            assert_eq!(sent.systemPromptPluginTokens, preview.systemPromptPluginTokens);
            sent.systemPromptPluginTokens
        }).await;
        assert_eq!(tokens, [("one".into(), 2), ("two".into(), 2)].into());
    }

    /// The same history can be replayed with or without thinking text.
    #[test]
    fn only_replayed_thinking_counts_as_conversation() {
        let history = [PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![
            MessagePart::thinking("thinking".into(), 0, "abcd".into()),
            MessagePart::markdown("answer".into(), 1, "efgh".into()),
        ])];
        for (thinking, expected) in [(0, 1), (1, 2)] {
            let mut window = PreparedRequestWindow::default();
            window.input.thinking = thinking;
            let preview = window.clone().preview(&history, &[], 2);
            window.advance(&history, vec![]);
            assert_eq!(window.breakdown(2), preview);
            assert_eq!(preview.unwrap().conversationTokens, expected);
        }
    }

    /// Provider overhead must not change any category estimate.
    #[test]
    fn splits_all_five_categories_independently_of_window_size() {
        let history = vec![
            PromptTurn::new(
                PromptTurnKind::SYSTEM,
                "You are an autonomous systems engineer working carefully.",
            ),
            PromptTurn::new(
                PromptTurnKind::USER,
                "Please review this config <attachment id=\"a\" filename=\"cfg.json\" type=\"application/json\">{\"port\":8080,\"tls\":true}</attachment> <workspace_attachment>/workspace/app</workspace_attachment>",
            ),
            PromptTurn::new(
                PromptTurnKind::TOOL_CALL,
                "<tool name=\"read_file\"><param name=\"path\">cfg.json</param></tool>",
            ),
            PromptTurn::new(
                PromptTurnKind::TOOL_RESULT,
                "<tool_result name=\"read_file\" status=\"success\">{\"port\":8080}</tool_result>",
            ),
            PromptTurn::new(
                PromptTurnKind::ASSISTANT,
                "Configuration verified cleanly.",
            ),
        ];
        let tools = vec![ToolPrompt::new(
            "read_file".to_string(),
            "Reads a UTF-8 file from the workspace.".to_string(),
        )];
        let breakdown = calculate_context_window_breakdown(&history, &tools, 1200)
            .expect("breakdown should be computed when turns or tools exist");
        assert!(breakdown.systemPromptTokens > 0);
        assert!(breakdown.toolTokens > 0);
        assert!(breakdown.fileTokens > 0);
        assert!(breakdown.toolResultTokens > 0);
        assert!(breakdown.conversationTokens > 0);
        assert_eq!(
            breakdown.systemPromptTokens,
            ChatUtils::estimate_token_count(&history[0].content)
        );
        assert_eq!(
            Some(breakdown),
            calculate_context_window_breakdown(&history, &tools, 80_000)
        );
    }

    /// Large semantic history must not inflate the original system instructions.
    #[test]
    fn structured_history_counts_visible_payloads_once() {
        let mut result = MessagePart::toolResult(
            "result".into(),
            2,
            Some("id".into()),
            "read_file".into(),
            "success".into(),
            "display only".into(),
        );
        result
            .attributes
            .insert("model_content".into(), "data".repeat(30_000));
        let history = [
            PromptTurn::new(PromptTurnKind::SYSTEM, "rule"),
            PromptTurn::from_parts(PromptTurnKind::USER, vec![MessagePart::markdown(
                "user".into(), 0, "test <attachment id=\"a\" filename=\"cfg.json\" type=\"application/json\">{}</attachment>".into())]),
            PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![
                MessagePart::markdown("reply".into(), 0, "text".repeat(40_000)),
                MessagePart::toolCall("call".into(), 1, "id".into(), "read_file".into(),
                    std::collections::BTreeMap::from([("path".into(), "path".repeat(500))])),
                result,
            ]),
        ];
        for tools in [vec![], vec![ToolPrompt::new("read_file".into(), "Read".into())]] {
            let counts = calculate_context_window_breakdown(&history, &tools, 80_000).unwrap();
            assert_eq!(counts.systemPromptTokens, 1);
            assert_eq!(counts.conversationTokens, 40_001);
            assert_eq!(counts.toolResultTokens, 30_000);
            assert!(counts.toolTokens >= 500);
            assert!(counts.fileTokens > 0);
        }
    }

    /// Appended history and changing tool schemas must match independent full estimates.
    #[test]
    fn incremental_counts_match_full_history_across_tool_rounds() {
        let history = [
            PromptTurn::new(PromptTurnKind::SYSTEM, "instructions"),
            PromptTurn::from_parts(
                PromptTurnKind::ASSISTANT,
                vec![MessagePart::toolCall(
                    "call".into(),
                    0,
                    "id".into(),
                    "read_file".into(),
                    Default::default(),
                )],
            ),
            PromptTurn::from_parts(
                PromptTurnKind::TOOL_RESULT,
                vec![MessagePart::toolResult(
                    "result".into(),
                    0,
                    Some("id".into()),
                    "read_file".into(),
                    "success".into(),
                    "data".repeat(1000),
                )],
            ),
            PromptTurn::new(PromptTurnKind::ASSISTANT, "finished"),
        ];
        let tools = vec![ToolPrompt::new("read_file".into(), "Read".into())];
        let changed = vec![ToolPrompt::new("read_file".into(), "Read a long file".into())];
        let mut window = PreparedRequestWindow::default();
        for (length, declarations) in [
            (1, tools.clone()),
            (3, tools.clone()),
            (3, changed),
            (3, vec![]),
            (3, tools),
        ] {
            let prefix = &history[..length];
            let expected = calculate_context_window_breakdown(prefix, &declarations, 5000);
            window.advance(prefix, declarations);
            assert_eq!(window.breakdown(5000), expected);
        }
        window.appendHistory(&history);
        window.appendHistory(&history);
        assert_eq!(
            window.breakdown(5000),
            calculate_context_window_breakdown(&history, &window.availableTools, 5000)
        );
    }

    /// Empty input must not create synthetic category counts.
    #[test]
    fn zero_window_or_empty_categories_return_none_without_inventing_buckets() {
        let history = vec![PromptTurn::new(PromptTurnKind::USER, "Hello world")];
        assert!(calculate_context_window_breakdown(&history, &[], 0).is_none());
        assert!(calculate_context_window_breakdown(&[], &[], 500).is_none());
        let text_only = calculate_context_window_breakdown(&history, &[], 50)
            .expect("single user turn should produce conversation breakdown");
        assert_eq!(text_only.systemPromptTokens, 0);
        assert_eq!(text_only.toolTokens, 0);
        assert_eq!(text_only.fileTokens, 0);
        assert_eq!(text_only.toolResultTokens, 0);
        assert_eq!(text_only.conversationTokens, 3);
    }
}

#[cfg(test)]
mod completed_request_window_tests {
    use super::PreparedRequestWindow;
    use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
    use std::collections::HashMap;

    fn turn(kind: PromptTurnKind, content: &str) -> PromptTurn {
        PromptTurn {
            parts: Vec::new(),
            kind,
            content: content.into(),
            tool_name: None,
            metadata: HashMap::new(),
        }
    }

    #[test]
    fn completed_reply_reuses_the_prepared_prefix_without_copying_or_duplicating_response() {
        let mut history = vec![
            turn(PromptTurnKind::SYSTEM, "plugin-modified system prompt"),
            turn(PromptTurnKind::USER, "plugin-modified current input"),
            turn(PromptTurnKind::ASSISTANT, "completed reply"),
        ];
        let prefix = history.as_ptr();
        let request = PreparedRequestWindow {
            historyLength: 2,
            ..Default::default()
        };
        request.completeHistory(&mut history, || {
            panic!("already recorded response must not be copied")
        });
        assert_eq!(history.as_ptr(), prefix);
        assert_eq!(history.len(), 3);
        assert_eq!(history[1].content, "plugin-modified current input");
        assert_eq!(history[2].content, "completed reply");
    }

    #[test]
    fn pure_thinking_completion_is_included_once_when_normal_history_append_was_skipped() {
        let mut history = vec![turn(PromptTurnKind::USER, "question")];
        let request = PreparedRequestWindow {
            historyLength: 1,
            ..Default::default()
        };
        request.completeHistory(&mut history, || {
            vec![operit_model::MessagePart::MessagePart::thinking(
                "thinking".into(),
                0,
                "thinking only".into(),
            )]
        });
        request.completeHistory(&mut history, || panic!("response must be included only once"));
        assert_eq!(history.len(), 2);
        assert_eq!(history[1].kind, PromptTurnKind::ASSISTANT);
    }

    #[test]
    fn empty_completion_does_not_create_a_synthetic_assistant_turn() {
        let mut history = vec![turn(PromptTurnKind::USER, "question")];
        let request = PreparedRequestWindow {
            historyLength: 1,
            ..Default::default()
        };
        request.completeHistory(&mut history, Vec::new);
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn tool_continuation_keeps_all_prior_rounds_and_the_latest_response_once() {
        let mut history = vec![
            turn(PromptTurnKind::USER, "question"),
            turn(PromptTurnKind::ASSISTANT, "tool invocation"),
            turn(PromptTurnKind::TOOL_RESULT, "tool result"),
        ];
        let request = PreparedRequestWindow {
            historyLength: 3,
            ..Default::default()
        };
        request.completeHistory(&mut history, || {
            vec![operit_model::MessagePart::MessagePart::markdown(
                "reply".into(),
                0,
                "reply after tool result".into(),
            )]
        });
        request.completeHistory(&mut history, || panic!("last round must not be duplicated"));
        assert_eq!(history.len(), 4);
        assert_eq!(history[2].kind, PromptTurnKind::TOOL_RESULT);
        assert_eq!(history[3].parts[0].content, "reply after tool result");
    }
}
