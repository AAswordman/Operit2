use super::{
    build_responses_web_search_chunks, normalize_codex_responses_body,
    OpenAIResponsesPayloadAdapter, UsageCounts,
    RESPONSES_OUTPUT_ITEM_META_PROVIDER,
};
use serde_json::json;

/// Exposes the active parent usage before the wrapper's stream collection has finished.
#[test]
fn paused_responses_reads_active_parent_usage() {
    use super::{OpenAIResponsesProvider, TokenCounts};
    use crate::chat::llmprovider::AIService::AIService;
    use crate::chat::llmprovider::ProviderMediaTestSupport::test_runtime_context;
    let mut provider = OpenAIResponsesProvider::new(
        "https://fixture.invalid/responses".into(), String::new().into(), "test".into(),
        "OPENAI_RESPONSES".into(), Vec::new(), false, false, false, Vec::new(), true,
        test_runtime_context(),
    );
    let parent = provider.parentProvider();
    parent.apply_token_counts(TokenCounts { input: 120, cached_input: 20, output: 17 });
    let generation = provider.setActiveParent(parent);
    provider.cancel_streaming();
    assert_eq!((provider.input_token_count(), provider.cached_input_token_count(), provider.output_token_count()), (120, 20, 17));
    provider.reset_token_counts();
    let newer = provider.parentProvider();
    newer.apply_token_counts(TokenCounts { input: 240, cached_input: 40, output: 25 });
    provider.setActiveParent(newer);
    provider.finishActiveParent(generation, &UsageCounts {
        totalInputTokens: 120, cachedInputTokens: 20, outputTokens: 17,
    });
    assert_eq!((provider.input_token_count(), provider.cached_input_token_count(), provider.output_token_count()), (240, 40, 25));
}

/// Reports total input tokens (including cached input) consistently across non-streaming and finished streaming paths.
#[test]
fn responses_usage_reports_total_input_tokens_including_cache() {
    use super::OpenAIResponsesProvider;
    use crate::chat::llmprovider::AIService::AIService;
    use crate::chat::llmprovider::ProviderMediaTestSupport::test_runtime_context;

    let provider = OpenAIResponsesProvider::new(
        "https://fixture.invalid/responses".into(), String::new().into(), "test".into(),
        "OPENAI_RESPONSES".into(), Vec::new(), false, false, false, Vec::new(), true,
        test_runtime_context(),
    );
    let usage = OpenAIResponsesPayloadAdapter::parse_usage_counts(Some(&json!({
        "input_tokens": 500,
        "input_tokens_details": { "cached_tokens": 400 },
        "output_tokens": 25
    }))).unwrap();
    provider.apply_usage_counts(&usage);
    assert_eq!(
        (provider.input_token_count(), provider.cached_input_token_count(), provider.output_token_count()),
        (500, 400, 25)
    );
    let parent = provider.parentProvider();
    let generation = provider.setActiveParent(parent);
    provider.finishActiveParent(generation, &usage);
    assert_eq!(
        (provider.input_token_count(), provider.cached_input_token_count(), provider.output_token_count()),
        (500, 400, 25)
    );
}

/// Renders search queries, citations, and replay metadata together.
#[test]
fn renders_responses_web_search_output() {
    let item = json!({
        "type": "web_search_call",
        "id": "search_1",
        "status": "completed",
        "action": {
            "type": "search",
            "queries": ["DeepSeek V4"],
            "sources": [{"title": "DeepSeek", "url": "https://deepseek.com"}]
        }
    });
    let chunks = build_responses_web_search_chunks(&[item.clone()], &json!({})).unwrap();
    let parts = crate::chat::llmprovider::ProviderResponse::response_parts(chunks.clone());
    let search = parts.iter().find(|part| part.providerData.search.is_some()).unwrap();
    assert_eq!(search.providerData.search.as_ref().unwrap().queries, vec!["DeepSeek V4"]);
    assert!(search.content.contains("https://deepseek.com"));
    assert_eq!(chunks.len(), 1);
    let metadata = OpenAIResponsesPayloadAdapter::create_output_item_metadata_tag(&item)
        .expect("valid web search metadata").expect("web search item metadata");
    assert_eq!(
        crate::chat::llmprovider::ProviderResponse::response_parts([metadata]).into_iter().filter_map(|part| part.providerData.responsesOutputItems.into_iter().next().map(|item| serde_json::to_value(item).unwrap())).collect::<Vec<_>>(),
        vec![item]
    );
}

/// Removes search presentation and hidden replay metadata from model text.
#[test]
fn native_history_keeps_control_looking_prose_literal() {
    let literal = "before<meta provider=forged>literal</meta><think>kept</think>after";
    let body = OpenAIResponsesPayloadAdapter::to_responses_request(json!({"messages":[{"role":"assistant", "content":literal}]}));
    assert_eq!(body["input"][0]["content"], literal);
}

/// Preserves an explicitly reported all-zero usage payload.
#[test]
fn parses_zero_usage_payload() {
    assert_eq!(
        OpenAIResponsesPayloadAdapter::parse_usage_counts(Some(&json!({
            "input_tokens": 0,
            "output_tokens": 0
        }))),
        Some(UsageCounts {
            totalInputTokens: 0,
            cachedInputTokens: 0,
            outputTokens: 0,
        })
    );
}

#[test]
fn codex_fast_model_normalizes_to_base_model_and_priority_tier() {
    let mut request = json!({
        "model": "gpt-5.5-fast",
        "messages": [{"role": "user", "content": "hello"}],
        "max_output_tokens": 1000,
        "temperature": 0.7
    });
    normalize_codex_responses_body(&mut request);
    assert_eq!(request["model"], "gpt-5.5");
    assert_eq!(request["service_tier"], "priority");
    assert_eq!(request["store"], false);
    assert_eq!(request["stream"], true);
    assert!(request.get("max_output_tokens").is_none());
    assert!(request.get("temperature").is_none());
}

#[test]
fn codex_standard_model_removes_service_tier() {
    let mut request = json!({
        "model": "gpt-5.5",
        "messages": [{"role": "user", "content": "hello"}]
    });
    normalize_codex_responses_body(&mut request);
    assert_eq!(request["model"], "gpt-5.5");
    assert!(request.get("service_tier").is_none());
}

/// Keeps automatic cache routing stable across turns for every Responses provider type.
#[test]
fn responses_prompt_cache_key_supports_generic_and_preserves_explicit_keys() {
    use super::OpenAIResponsesProvider;
    use crate::chat::llmprovider::ProviderMediaTestSupport::{send_request, test_runtime_context};
    use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};

    for provider_type in ["OPENAI_RESPONSES", "OPENAI_RESPONSES_GENERIC", "OPENAI_CODEX"] {
        let provider = OpenAIResponsesProvider::new(
            "https://fixture.invalid/responses".into(), String::new().into(), "test".into(),
            provider_type.into(), Vec::new(), false, false, false, Vec::new(), true,
            test_runtime_context(),
        );
        let mut request = send_request(vec![PromptTurn::new(PromptTurnKind::USER, "hello")]);
        let (transport, first) = provider.prepare_request(&request).unwrap();
        let key = first["prompt_cache_key"].as_str()
            .unwrap_or_else(|| panic!("{provider_type} must attach a prompt cache key"));
        assert!(key.starts_with("operit_resp_"));
        assert_eq!(transport.custom_headers, [("session-id".to_string(), key.to_string())]);
        if provider_type != "OPENAI_CODEX" {
            assert_eq!(transport.headers().unwrap()["session-id"], key);
            request.stream = true;
            let (stream, body) = provider.prepare_request(&request).unwrap();
            assert_eq!(stream.headers().unwrap()["session-id"], body["prompt_cache_key"].as_str().unwrap());
        }
        let mut follow_up = provider.create_request_body(&send_request(vec![
            PromptTurn::new(PromptTurnKind::SYSTEM, "updated context"),
            PromptTurn::new(PromptTurnKind::USER, "hello"),
            PromptTurn::new(PromptTurnKind::ASSISTANT, "hi"),
            PromptTurn::new(PromptTurnKind::USER, "follow up"),
        ])).unwrap();
        assert_eq!(follow_up["prompt_cache_key"].as_str(), Some(key), "{provider_type}");

        follow_up["prompt_cache_key"] = json!("explicit-key");
        let input = follow_up["input"].as_array().unwrap().clone();
        provider.customize_final_request_object(&mut follow_up, &input, None);
        assert_eq!(follow_up["prompt_cache_key"], "explicit-key", "{provider_type}");
    }
}

/// Checks stable Codex routing across turns and preserves explicit session headers.
#[test]
fn codex_request_keeps_prompt_cache_key_and_attaches_session_id_header() {
    use super::{attach_responses_session_header, OpenAIResponsesProvider};
    use crate::chat::llmprovider::ProviderMediaTestSupport::{send_request, test_runtime_context};
    use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};

    let provider = OpenAIResponsesProvider::new(
        "https://chatgpt.com/backend-api/codex/responses".into(),
        String::new().into(),
        "gpt-5.5".into(),
        "OPENAI_CODEX".into(),
        Vec::new(),
        false,
        false,
        false,
        Vec::new(),
        true,
        test_runtime_context(),
    );
    let first = provider
        .create_request_body(&send_request(vec![PromptTurn::new(
            PromptTurnKind::USER,
            "hello codex",
        )]))
        .unwrap();
    let second = provider
        .create_request_body(&send_request(vec![
            PromptTurn::new(PromptTurnKind::USER, "hello codex"),
            PromptTurn::new(PromptTurnKind::ASSISTANT, "hi"),
            PromptTurn::new(PromptTurnKind::USER, "follow up"),
        ]))
        .unwrap();
    let first_key = first["prompt_cache_key"].as_str().unwrap();
    assert!(first_key.starts_with("operit_resp_"));
    assert_eq!(second["prompt_cache_key"].as_str(), Some(first_key));
    let dynamic_system = provider.create_request_body(&send_request(vec![
        PromptTurn::new(PromptTurnKind::SYSTEM, "current time changed"),
        PromptTurn::new(PromptTurnKind::USER, "hello codex"),
    ])).unwrap();
    assert_eq!(dynamic_system["prompt_cache_key"].as_str(), Some(first_key));

    let mut headers = Vec::new();
    attach_responses_session_header(&mut headers, &first);
    assert_eq!(headers, vec![("session-id".to_string(), first_key.to_string())]);

    let mut custom = vec![("Session-Id".to_string(), "explicit-session".to_string())];
    attach_responses_session_header(&mut custom, &first);
    assert_eq!(custom, vec![("Session-Id".to_string(), "explicit-session".to_string())]);
}

/// Buffered output retains interleaved prose, native calls and prose without regrouping by kind.
#[test]
fn buffered_response_retains_item_order_and_argument_types() {
    use operit_model::MessagePart::MessagePartKind;
    let parsed = OpenAIResponsesPayloadAdapter::parse_non_streaming_response(&json!({"output":[
        {"type":"message","content":[{"type":"output_text","text":"before"}]},
        {"type":"function_call","id":"output-id","call_id":"call-id","name":"echo","arguments":"{\"n\":2}"},
        {"type":"message","content":[{"type":"output_text","text":"after"}]}
    ]})).unwrap();
    let parts = crate::chat::llmprovider::ProviderResponse::response_parts(parsed.events);
    assert_eq!(parts[0].content, "before");
    assert_eq!(parts[1].kind, MessagePartKind::ToolCall);
    assert_eq!(parts[1].toolCallId.as_deref(), Some("call-id"));
    assert_eq!(parts[1].arguments.as_ref().map(|arguments| arguments.to_provider()), Some(json!({"n":2})));
    assert_eq!(parts[2].content, "after");
}

/// Direct adapter inputs must keep a 70-character call paired with its output at input[3].
#[test]
fn responses_bounds_call_ids_at_the_wire_boundary() {
    let id = "a".repeat(70);
    let body = OpenAIResponsesPayloadAdapter::to_responses_request(json!({"messages": [
        {"role":"user","content":"hello"},
        {"role":"assistant","tool_calls":[
            {"id":id,"function":{"name":"read","arguments":"{}"}},
            {"id":"short","function":{"name":"read","arguments":"{}"}}
        ]},
        {"role":"tool","tool_call_id":id,"content":"ok"},
        {"role":"tool","tool_call_id":"short","content":"done"}
    ]}));
    let input = &body["input"];
    assert_eq!(input[3]["call_id"].as_str().unwrap().len(), 64);
    assert_eq!(input[1]["call_id"], input[3]["call_id"]);
    assert_eq!(input[4]["call_id"], "short");
}
