//! Streaming regressions for concurrent Anthropic `tool_use` content blocks.

use super::{ClaudeProvider, ClaudeToolBlocks};
use operit_util::ChatMarkupRegex::ChatMarkupRegex;
use serde_json::{json, Map, Value};

fn provider() -> ClaudeProvider {
    ClaudeProvider::new(
        "https://example.test/v1/messages".into(),
        "test-key".into(),
        "claude-test".into(),
        "ANTHROPIC_GENERIC".into(),
        Vec::new(),
        true,
    )
}

/// Replays a list of SSE payloads through the streaming parser and returns one joined output.
fn replay(events: &[Value]) -> String {
    let mut provider = provider();
    let mut chunks = Vec::new();
    let mut accumulated_usage = Map::new();
    let mut tool_blocks = ClaudeToolBlocks::default();
    let mut in_thinking = false;
    let mut completed = false;
    for event in events {
        provider
            .process_streaming_event(
                &event.to_string(),
                &mut chunks,
                &mut accumulated_usage,
                &mut tool_blocks,
                &mut in_thinking,
                &mut completed,
            )
            .unwrap();
        if completed {
            tool_blocks.finish(&mut chunks).unwrap();
        }
    }
    operit_model::MessagePartCodec::MessagePartCodec::assistantMarkup(&crate::chat::llmprovider::ProviderResponse::response_parts(chunks))
}

fn tool_start(index: i64, name: &str) -> Value {
    json!({
        "type": "content_block_start",
        "index": index,
        "content_block": {"type": "tool_use", "id": format!("toolu_{index}"), "name": name, "input": {}}
    })
}

fn tool_delta(index: i64, partial_json: &str) -> Value {
    json!({
        "type": "content_block_delta",
        "index": index,
        "delta": {"type": "input_json_delta", "partial_json": partial_json}
    })
}

fn block_stop(index: i64) -> Value {
    json!({"type": "content_block_stop", "index": index})
}

fn message_stop() -> Value {
    json!({"type": "message_stop"})
}

/// Collects every complete tool call parsed from the streamed markup.
fn parsed_calls(markup: &str) -> Vec<(String, String)> {
    ChatMarkupRegex::tool_call_matches(markup)
        .into_iter()
        .map(|call| (call.name, call.body))
        .collect()
}

/// A gateway may open several tool blocks before stopping any; the last stop must not be the only
/// call that survives. This mirrors the three-call batch captured from a compatible gateway that
/// emitted `start(0)`, `start(1)`, `start(2)`, `stop(2)` and closed the response.
#[test]
fn concurrent_tool_blocks_survive_when_only_the_last_block_stops() {
    let markup = replay(&[
        tool_start(0, "tavily:search"),
        tool_delta(0, r#"{"query":"concept bottleneck"}"#),
        tool_start(1, "tavily:search"),
        tool_delta(1, r#"{"query":"concept leakage"}"#),
        tool_start(2, "crossref:search_by_title"),
        tool_delta(2, r#"{"title":"Concept Bottleneck Models"}"#),
        block_stop(2),
        message_stop(),
    ]);

    let calls = parsed_calls(&markup);
    assert_eq!(calls.len(), 3, "every opened tool block must survive: {markup}");
    assert_eq!(calls[0].0, "tavily:search");
    assert!(calls[0].1.contains("concept bottleneck"));
    assert_eq!(calls[1].0, "tavily:search");
    assert!(calls[1].1.contains("concept leakage"));
    assert_eq!(calls[2].0, "crossref:search_by_title");
    assert!(calls[2].1.contains("Concept Bottleneck Models"));
    assert_no_unclosed_tool_tags(&markup);
}

/// The same batch with only the first block stopped must also keep all three calls.
#[test]
fn concurrent_tool_blocks_survive_when_only_the_first_block_stops() {
    let markup = replay(&[
        tool_start(0, "a"),
        tool_delta(0, r#"{"x":1}"#),
        tool_start(1, "b"),
        tool_delta(1, r#"{"y":2}"#),
        tool_start(2, "c"),
        tool_delta(2, r#"{"z":3}"#),
        block_stop(0),
        message_stop(),
    ]);

    let calls = parsed_calls(&markup);
    assert_eq!(calls.len(), 3, "unstopped blocks must be closed at message end: {markup}");
    assert_eq!(calls.iter().map(|call| call.0.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
    assert_no_unclosed_tool_tags(&markup);
}

/// Interleaved deltas must land in their own block instead of the most recently opened one.
#[test]
fn interleaved_deltas_do_not_cross_blocks() {
    let markup = replay(&[
        tool_start(0, "first"),
        tool_start(1, "second"),
        tool_delta(1, r#"{"which":"one"}"#),
        tool_delta(0, r#"{"which":"zero"}"#),
        block_stop(0),
        block_stop(1),
        message_stop(),
    ]);

    let calls = parsed_calls(&markup);
    assert_eq!(calls.len(), 2, "{markup}");
    assert_eq!(calls[0].0, "first");
    assert!(calls[0].1.contains("zero") && !calls[0].1.contains("\"one\""));
    assert_eq!(calls[1].0, "second");
    assert!(calls[1].1.contains("one") && !calls[1].1.contains("\"zero\""));
}

/// A spec-compliant stream (start/deltas/stop per block, sequential) keeps its original shape.
#[test]
fn sequential_blocks_stream_in_order() {
    let markup = replay(&[
        tool_start(0, "first"),
        tool_delta(0, r#"{"a":1}"#),
        block_stop(0),
        tool_start(1, "second"),
        tool_delta(1, r#"{"b":2}"#),
        block_stop(1),
        message_stop(),
    ]);

    let calls = parsed_calls(&markup);
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "first");
    assert!(markup.find("name=\"first\"").unwrap() < markup.find("name=\"second\"").unwrap());
    assert_no_unclosed_tool_tags(&markup);
}

/// Gateways that omit `index` keep the single-block behavior.
#[test]
fn blocks_without_index_still_stream() {
    let markup = replay(&[
        json!({
            "type": "content_block_start",
            "content_block": {"type": "tool_use", "id": "toolu_x", "name": "read_file", "input": {}}
        }),
        json!({
            "type": "content_block_delta",
            "delta": {"type": "input_json_delta", "partial_json": "{\"path\":\"README.md\"}"}
        }),
        json!({"type": "content_block_stop"}),
        message_stop(),
    ]);

    let calls = parsed_calls(&markup);
    assert_eq!(calls.len(), 1, "{markup}");
    assert_eq!(calls[0].0, "read_file");
    assert!(calls[0].1.contains("README.md"));
}

/// Truncated arguments are published immediately and stay persistable when final validation fails.
#[test]
fn truncated_arguments_are_preserved_but_not_executable() {
    let mut provider = provider();
    let mut chunks = Vec::new();
    let mut blocks = ClaudeToolBlocks::default();
    let mut usage = Map::new();
    let mut thinking = false;
    let mut completed = false;
    let raw = "{\"path\":\"中文🌙half";
    for event in std::iter::once(tool_start(0, "read_file")).chain(raw.chars().map(|ch| tool_delta(0, &ch.to_string()))) {
        provider.process_streaming_event(&event.to_string(), &mut chunks, &mut usage, &mut blocks, &mut thinking, &mut completed).unwrap();
    }
    let mut state = operit_model::AiResponseStream::AiResponseState::default();
    for event in chunks { state.apply(&event).unwrap(); }
    assert_eq!(state.parts().last().unwrap().content, raw);
    assert!(state.parts().last().unwrap().incomplete);
    assert!(blocks.finish(&mut Vec::new()).is_err());
    assert!(state.apply(&operit_model::AiResponseStream::AiResponseEvent::RoundCommitted).is_err());
}

/// Duplicate starts cannot overwrite active arguments or replay emitted calls.
#[test]
fn duplicate_starts_preserve_the_original_call() {
    let markup = replay(&[
        tool_start(0, "original"),
        tool_delta(0, r#"{"query":"kept"}"#),
        tool_start(0, "duplicate"),
        block_stop(0),
        tool_start(0, "duplicate"),
        block_stop(0),
        message_stop(),
    ]);
    let calls = parsed_calls(&markup);
    assert_eq!(calls.len(), 1, "{markup}");
    assert_eq!(calls[0].0, "original");
    assert!(calls[0].1.contains("kept"));
    assert_no_unclosed_tool_tags(&markup);
}

/// A later stopped block waits behind earlier open ones, and ignores late deltas.
#[test]
fn later_blocks_do_not_bypass_earlier_blocks() {
    let markup = replay(&[
        tool_start(0, "first"),
        tool_start(1, "second"),
        block_stop(0),
        tool_start(2, "third"),
        block_stop(2),
        tool_delta(2, r#"{"ignored":true}"#),
        block_stop(1),
        message_stop(),
    ]);
    let names: Vec<_> = parsed_calls(&markup).into_iter().map(|call| call.0).collect();
    assert_eq!(names, ["first", "second", "third"]);
    assert!(!markup.contains("ignored"));
}

/// Every generated tool tag in the streamed markup must be closed exactly once.
fn assert_no_unclosed_tool_tags(markup: &str) {
    let mut stack: Vec<String> = Vec::new();
    let mut cursor = 0;
    while let Some(offset) = markup[cursor..].find('<') {
        let start = cursor + offset;
        let tail = &markup[start..];
        let name = ChatMarkupRegex::extract_opening_tag_name(tail);
        let closing = tail.starts_with("</");
        match (name, closing) {
            (Some(name), false) if ChatMarkupRegex::is_tool_tag_name(Some(&name)) => {
                stack.push(name.clone());
                cursor = start + 1;
            }
            _ if closing => {
                let name_end = tail[2..].find('>').map(|end| start + 2 + end);
                if let Some(name_end) = name_end {
                    let close_name = &markup[start + 2..name_end];
                    if ChatMarkupRegex::is_tool_tag_name(Some(close_name)) {
                        let open = stack.pop();
                        assert_eq!(
                            open.as_deref(),
                            Some(close_name),
                            "tool tag `{close_name}` closed out of order in {markup}"
                        );
                    }
                }
                cursor = start + 1;
            }
            _ => cursor = start + 1,
        }
    }
    assert!(stack.is_empty(), "unclosed tool tags {stack:?} in {markup}");
}
