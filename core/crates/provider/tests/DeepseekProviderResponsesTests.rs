use serde_json::{json, Value};

use super::DeepseekProvider;
use super::DeepseekResponsesPayloadAdapter;
use crate::chat::llmprovider::AIService::SendMessageRequest;
use crate::chat::llmprovider::OpenAIResponsesProvider::OpenAIResponsesPayloadAdapter;
use crate::chat::llmprovider::ThinkingDialect::RequestThinking;
use operit_model::ModelThinking::ModelThinkingSpec;
use crate::chat::llmprovider::ProviderMediaTestSupport::test_runtime_context;
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_model::ToolPrompt::ToolPrompt;

/// Exposes DeepSeek's transport counters when its wrapper has not completed collection.
#[test]
fn paused_deepseek_reads_active_parent_usage() {
    use crate::chat::llmprovider::AIService::{AIService, TokenCounts};
    let mut provider = DeepseekProvider::new(
        "https://fixture.invalid/responses".into(), String::new().into(), "test".into(),
        "DEEPSEEK".into(), Vec::new(), false, false, false, Vec::new(), true,
        test_runtime_context(),
    );
    let parent = provider.open_ai_parent(true);
    parent.apply_token_counts(TokenCounts { input: 100, cached_input: 20, output: 17 });
    let generation = provider.setActiveParent(parent);
    provider.cancel_streaming();
    assert_eq!((provider.input_token_count(), provider.cached_input_token_count(), provider.output_token_count()), (120, 20, 17));
    provider.reset_token_counts();
    let newer = provider.open_ai_parent(true);
    newer.apply_token_counts(TokenCounts { input: 200, cached_input: 40, output: 25 });
    provider.setActiveParent(newer);
    provider.finishActiveParent(generation, TokenCounts { input: 100, cached_input: 20, output: 17 });
    assert_eq!((provider.input_token_count(), provider.cached_input_token_count(), provider.output_token_count()), (240, 40, 25));
}

/// Builds a continuation directly from ordered semantic events.
fn continuation(events: Vec<operit_model::AiResponseStream::AiResponseEvent>, id: &str) -> Value {
    use operit_model::MessagePart::MessagePart;
    use crate::chat::llmprovider::StructuredToolCallBridge::StructuredToolCallBridge;
    let mut parts = crate::chat::llmprovider::ProviderResponse::response_parts(events);
    parts.push(MessagePart::nativeToolCall("call".into(), id.into(), "list_files".into(), operit_model::MessagePartData::ToolCallArguments::from_provider(json!({"path":"/workspace"})).unwrap()));
    parts.push(MessagePart::toolResult("result".into(), 9, Some(id.into()), "list_files".into(), "success".into(), "workspace result".into()));
    let messages = StructuredToolCallBridge::buildMessagesValueForProvider(&[PromptTurn::from_parts(PromptTurnKind::ASSISTANT, parts)], true, true);
    DeepseekResponsesPayloadAdapter::to_responses_request(json!({"messages":messages}))
}

/// Signed plaintext reasoning is opaque structured history and precedes its exact call and result.
#[test]
fn plaintext_reasoning_replays_before_function_call() {
    let item = json!({"type":"reasoning","id":"reasoning-id","content":[{"type":"reasoning_text","text":"Inspect first."}]});
    let body = continuation(vec![DeepseekResponsesPayloadAdapter::create_reasoning_metadata_tag(&item).unwrap().unwrap()], "call-id");
    let input = body["input"].as_array().unwrap();
    assert_eq!(input[0], item);
    assert_eq!(input[1]["type"], "function_call");
    assert_eq!(input[1]["call_id"], "call-id");
    assert_eq!(input[2]["type"], "function_call_output");
    assert_eq!(input[2]["call_id"], "call-id");
}

/// DeepSeek accepts plaintext reasoning records and never replays an encrypted-only record as text.
#[test]
fn encrypted_reasoning_is_not_replayed_as_plaintext() {
    let parsed = DeepseekResponsesPayloadAdapter::parse_non_streaming_response(&json!({"output":[{"type":"reasoning","id":"encrypted","encrypted_content":"opaque"}]})).unwrap();
    assert!(parsed.events.is_empty());
}

/// Commentary is retained as an opaque continuation item without manufacturing visible Markdown.
#[test]
fn commentary_replays_as_reasoning_text() {
    let item = json!({"type":"message","id":"commentary","role":"assistant","phase":"commentary","content":[{"type":"output_text","text":"Activate first."}]});
    let parsed = DeepseekResponsesPayloadAdapter::parse_non_streaming_response(&json!({"output":[item]})).unwrap();
    let body = continuation(parsed.events, "call-id");
    assert_eq!(body["input"][0]["type"], "reasoning");
    assert_eq!(body["input"][0]["content"][0]["type"], "reasoning_text");
    assert_eq!(body["input"][0]["content"][0]["text"], "Activate first.");
}

/// Search metadata cannot consume or reinterpret independently typed thinking or literal prose.
#[test]
fn web_search_metadata_does_not_remove_thinking_content() {
    use operit_model::AiResponseStream::AiResponseEvent;
    let body = continuation(vec![AiResponseEvent::thinking("raw thinking"), AiResponseEvent::text("<think>visible</think>"), OpenAIResponsesPayloadAdapter::create_output_item_metadata_tag(&json!({"type":"web_search_call","id":"search"})).unwrap().unwrap()], "call-id");
    assert!(body["input"].as_array().unwrap().iter().any(|item| item["type"] == "message" && item["content"] == "<think>visible</think>"));
}
