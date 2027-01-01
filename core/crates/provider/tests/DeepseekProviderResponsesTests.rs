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

/// Both tool protocols replay typed thinking in DeepSeek's required field without parsing prose.
#[test]
fn chat_reasoning_replays_with_native_and_xml_tools() {
    use operit_model::MessagePart::MessagePart;
    let reasoning = "reasoning <think>literal</think> 中文";
    let prose = "<think>ordinary prose</think>";
    let parts = vec![
        MessagePart::thinking("thinking".into(), 0, reasoning.into()),
        MessagePart::markdown("text".into(), 1, prose.into()),
        MessagePart { sequence: 2, ..MessagePart::nativeToolCall("call".into(), "call-id".into(), "read_file".into(),
            operit_model::MessagePartData::ToolCallArguments::from_provider(json!({"path":"a"})).unwrap()) },
        MessagePart::toolResult("result".into(), 3, Some("call-id".into()), "read_file".into(), "success".into(), "file".into()),
    ];
    for native in [false, true] {
        let provider = DeepseekProvider::new(
            "https://fixture.invalid/chat/completions".into(), String::new().into(), "test".into(),
            "DEEPSEEK".into(), Vec::new(), false, false, false, Vec::new(), native,
            test_runtime_context(),
        );
        let history = vec![
            PromptTurn::from_parts(PromptTurnKind::ASSISTANT, parts.clone()),
            PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![MessagePart::thinking("only".into(), 0, "thinking only".into())]),
            PromptTurn::new(PromptTurnKind::ASSISTANT, "without thinking"),
        ];
        let messages = provider.build_messages_with_reasoning(&history, native).unwrap();
        assert_eq!(messages[0]["reasoning_content"], reasoning);
        assert!(messages[0]["content"].as_str().unwrap().starts_with(prose));
        assert_eq!(messages[0].get("tool_calls").is_some(), native);
        assert_eq!(messages[1]["role"], if native { "tool" } else { "user" });
        assert_eq!(messages[2]["reasoning_content"], "thinking only");
        assert_eq!(messages[3]["reasoning_content"], "");
        assert_eq!(parts[0].content, reasoning);
    }
}

/// Layout fragments from stored parallel results must not become intervening assistant messages.
#[test]
fn parallel_results_are_contiguous_in_chat_requests() {
    use crate::chat::llmprovider::ProviderMediaTestSupport::send_request;
    use crate::chat::llmprovider::ProviderResponse::{prepare_history, validate_history};
    use operit_model::MessagePart::MessagePart;

    let provider = DeepseekProvider::new(
        "https://fixture.invalid/chat/completions".into(), String::new().into(), "test".into(),
        "DEEPSEEK".into(), Vec::new(), false, false, false, Vec::new(), true,
        test_runtime_context(),
    );
    let parts = vec![
        MessagePart::toolCall("first".into(), 0, "a".into(), "read".into(), Default::default()),
        MessagePart::toolCall("second".into(), 1, "b".into(), "list".into(), Default::default()),
        MessagePart::markdown("before".into(), 2, "\n".into()),
        MessagePart::toolResult("ra".into(), 3, Some("a".into()), "read".into(), "success".into(), "one".into()),
        MessagePart::markdown("between".into(), 4, "\n".into()),
        MessagePart::toolResult("rb".into(), 5, Some("b".into()), "list".into(), "success".into(), "two".into()),
        MessagePart::markdown("after".into(), 6, "\n".into()),
    ];
    let mut request = send_request(vec![
        PromptTurn::from_parts(PromptTurnKind::ASSISTANT, parts),
        PromptTurn::new(PromptTurnKind::USER, "continue"),
    ]);
    prepare_history(&mut request.chat_history);
    validate_history(&request.chat_history).unwrap();
    let body = provider.create_request_body(&request).unwrap();
    let messages = body["messages"].as_array().unwrap();
    assert_eq!(messages[0]["tool_calls"][0]["id"], "a");
    assert_eq!(messages[0]["tool_calls"][1]["id"], "b");
    assert_eq!(messages[1], json!({"role":"tool", "tool_call_id":"a", "content":"one"}));
    assert_eq!(messages[2], json!({"role":"tool", "tool_call_id":"b", "content":"two"}));
    assert_eq!(messages[3], json!({"role":"user", "content":"continue"}));
    assert_eq!(messages.len(), 4);
}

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
    parent.apply_token_counts(TokenCounts { input: 120, cached_input: 20, output: 17 });
    let generation = provider.setActiveParent(parent);
    provider.cancel_streaming();
    assert_eq!((provider.input_token_count(), provider.cached_input_token_count(), provider.output_token_count()), (120, 20, 17));
    provider.reset_token_counts();
    let newer = provider.open_ai_parent(true);
    newer.apply_token_counts(TokenCounts { input: 240, cached_input: 40, output: 25 });
    provider.setActiveParent(newer);
    provider.finishActiveParent(generation);
    assert_eq!((provider.input_token_count(), provider.cached_input_token_count(), provider.output_token_count()), (240, 40, 25));
}

/// Builds a continuation directly from ordered semantic events.
fn continuation(events: Vec<operit_model::AiResponseStream::AiResponseEvent>, id: &str) -> Value {
    use operit_model::MessagePart::MessagePart;
    use crate::chat::llmprovider::StructuredToolCallBridge::StructuredToolCallBridge;
    let mut parts = crate::chat::llmprovider::ProviderResponse::response_parts(events);
    parts.push(MessagePart::nativeToolCall("call".into(), id.into(), "list_files".into(), operit_model::MessagePartData::ToolCallArguments::from_provider(json!({"path":"/workspace"})).unwrap()));
    parts.push(MessagePart::toolResult("result".into(), 9, Some(id.into()), "list_files".into(), "success".into(), "workspace result".into()));
    let history = [PromptTurn::from_parts(PromptTurnKind::ASSISTANT, parts)];
    let messages = StructuredToolCallBridge::buildResponsesMessages(
        StructuredToolCallBridge::compileHistoryForProvider(&history, true), true, true,
    );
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

/// Keeps all plaintext reasoning items in a mixed response, including items without IDs.
#[test]
fn mixed_reasoning_items_keep_idless_plaintext_in_both_tool_protocols() {
    use crate::chat::llmprovider::ProviderMediaTestSupport::send_request;
    use crate::chat::llmprovider::ProviderResponse::response_parts;
    use operit_model::MessagePart::MessagePart;

    let first = json!({"type":"reasoning","id":"rs_first","content":[{"type":"reasoning_text","text":"first"}]});
    let second = json!({"type":"reasoning","content":[{"type":"reasoning_text","text":"second"}]});
    let third = json!({"type":"reasoning","content":[{"type":"reasoning_text","text":"second"},{"type":"reasoning_text","text":"third"}]});
    let mut blank_id = third.clone();
    blank_id["id"] = json!(" ");
    let parsed = DeepseekResponsesPayloadAdapter::parse_non_streaming_response(&json!({"output":[
        first, second, blank_id, {"type":"reasoning","encrypted_content":"opaque"}
    ]})).unwrap();

    for native in [true, false] {
        let provider = DeepseekProvider::new(
            "https://fixture.invalid/responses".into(), String::new().into(), "test".into(),
            "DEEPSEEK".into(), Vec::new(), false, false, false, Vec::new(), native, test_runtime_context(),
        );
        let mut parts = response_parts(parsed.events.clone());
        parts.push(MessagePart::toolCall("call".into(), 5, "a".into(), "read".into(), Default::default()));
        parts.push(MessagePart::toolResult("result".into(), 6, Some("a".into()), "read".into(), "success".into(), "file".into()));
        let request = send_request(vec![PromptTurn::from_parts(PromptTurnKind::ASSISTANT, parts)]);
        let body = provider.create_request_body(&request).unwrap();
        let input = body["input"].as_array().unwrap();
        assert_eq!(&input[..3.min(input.len())], &[first.clone(), second.clone(), third.clone()]);
        assert_eq!(input.len(), 5);
        if native {
            assert_eq!(input[3]["type"], "function_call");
            assert_eq!(input[4]["type"], "function_call_output");
            assert_eq!(input[3]["call_id"], input[4]["call_id"]);
        } else {
            assert_eq!(input[3]["role"], "assistant");
            assert_eq!(input[4]["role"], "user");
        }
    }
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
    assert_eq!(body["input"][0], json!({"type":"reasoning","content":[{"type":"reasoning_text","text":"raw thinking"}]}));
    assert_eq!(body["input"][1]["type"], "web_search_call");
    assert!(body["input"].as_array().unwrap().iter().any(|item| item["type"] == "message" && item["content"] == "<think>visible</think>"));
}

/// XML tools remain text while their reasoning is replayed as a distinct Responses item.
#[test]
fn responses_xml_tool_history_keeps_reasoning_separate() {
    use crate::chat::llmprovider::ProviderMediaTestSupport::send_request;
    use operit_model::MessagePart::MessagePart;
    let provider = DeepseekProvider::new(
        "https://fixture.invalid/responses".into(), String::new().into(), "test".into(),
        "DEEPSEEK".into(), Vec::new(), false, false, false, Vec::new(), false, test_runtime_context(),
    );
    let parts = vec![
        MessagePart::thinking("thought".into(), 0, "inspect".into()),
        MessagePart::toolCall("call".into(), 1, "a".into(), "read".into(), Default::default()),
        MessagePart::toolResult("result".into(), 2, Some("a".into()), "read".into(), "success".into(), "file".into()),
    ];
    let request = send_request(vec![PromptTurn::from_parts(PromptTurnKind::ASSISTANT, parts)]);
    let body = provider.create_request_body(&request).unwrap();
    let input = body["input"].as_array().unwrap();
    assert_eq!(input.len(), 3);
    assert_eq!(input[0]["content"][0]["text"], "inspect");
    assert_eq!(input[1]["role"], "assistant");
    assert!(input[1]["content"].as_str().unwrap().starts_with("<tool "));
    assert_eq!(input[2]["role"], "user");
    assert!(input[2]["content"].as_str().unwrap().starts_with("<tool_result"));
}

/// Server-default thinking must preserve both structured and text-only turns across searches.
#[test]
fn responses_replay_each_turn_once_with_default_settings() {
    use crate::chat::llmprovider::ProviderMediaTestSupport::send_request;
    use crate::chat::llmprovider::ProviderResponse::response_parts;
    use operit_model::AiResponseStream::AiResponseEvent;
    let item = json!({"type":"reasoning","id":"rs_1","content":[{"type":"reasoning_text","text":"first"}]});
    let parsed = DeepseekResponsesPayloadAdapter::parse_non_streaming_response(&json!({"output":[
        item, {"type":"web_search_call","id":"ws_1"},
        {"type":"message","role":"assistant","content":[{"type":"output_text","text":"answer"}]}
    ]})).unwrap();
    let mut request = send_request(vec![
        PromptTurn::new(PromptTurnKind::USER, "search"),
        PromptTurn::from_parts(PromptTurnKind::ASSISTANT, response_parts(parsed.events)),
        PromptTurn::new(PromptTurnKind::USER, "follow up"),
        PromptTurn::from_parts(PromptTurnKind::ASSISTANT, response_parts(vec![
            AiResponseEvent::thinking("second"), AiResponseEvent::text("done"),
        ])),
        PromptTurn::new(PromptTurnKind::USER, "continue"),
    ]);
    request.preserve_think_in_history = false;
    for native in [true, false] {
        let provider = DeepseekProvider::new(
            "https://fixture.invalid/responses".into(), String::new().into(), "test".into(),
            "DEEPSEEK".into(), Vec::new(), false, false, false, Vec::new(), native, test_runtime_context(),
        );
        let body = provider.create_request_body(&request).unwrap();
        let input = body["input"].as_array().unwrap();
        assert_eq!(input[1], item);
        assert_eq!(input[2]["id"], "ws_1");
        assert_eq!(input[3]["content"], "answer");
        assert_eq!(input[5]["content"][0]["text"], "second");
        assert_eq!(input[6]["content"], "done");
        assert_eq!(input.len(), 8);
    }
}

/// Internal part size must never change the request or the compaction threshold.
#[tokio::test]
async fn tool_round_estimates_use_only_the_selected_protocol_input() {
    use crate::chat::llmprovider::AIService::AIService;
    use crate::chat::llmprovider::ProviderMediaTestSupport::send_request;
    use operit_model::MessagePart::MessagePart;
    use operit_util::ChatUtils::ChatUtils;

    let mut history = vec![PromptTurn::new(PromptTurnKind::USER, "inspect")];
    for index in 0..20 {
        let id = format!("call-{index}");
        let parts = vec![
            MessagePart::thinking("thought".into(), 0, "think".into()),
            MessagePart::toolCall("call".into(), 1, id.clone(), "list_files".into(),
                [("path".into(), ".".into())].into()),
            MessagePart::toolResult("result".into(), 2, Some(id), "list_files".into(),
                "success".into(), "directory".into()),
        ];
        history.push(PromptTurn::from_parts(PromptTurnKind::ASSISTANT, parts));
    }
    let mut request = send_request(history);
    request.available_tools.push(ToolPrompt::new("list_files".into(), "List a directory".into()));
    let mut noisy = request.chat_history.clone();
    for turn in &mut noisy[1..] {
        let call = &mut turn.parts[1];
        call.partId = "internal".repeat(100);
        call.providerData.providerCallId = Some("opaque".repeat(100));
        call.providerData.geminiThoughtSignature = Some("signature".repeat(100));
        let result = &mut turn.parts[2];
        result.attributes.insert("display".into(), "ui".repeat(500));
        result.attributes.insert("model_content".into(), result.content.clone());
        result.content = "rendered".repeat(500);
    }
    for route in ["chat/completions", "responses"] {
        for native in [true, false] {
            let provider = DeepseekProvider::new(
                format!("https://fixture.invalid/v1/{route}"), String::new().into(), "test".into(),
                "DEEPSEEK".into(), Vec::new(), false, false, false, Vec::new(), native, test_runtime_context(),
            );
            let tools = &request.available_tools;
            let expected = provider.create_request_body(&request).unwrap();
            let estimate = provider.calculate_input_tokens(&request.chat_history, tools).await.unwrap();
            assert_eq!(provider.calculate_input_tokens(&noisy, tools).await.unwrap(), estimate);
            let mut replay = send_request(noisy.clone());
            replay.available_tools = tools.clone();
            assert_eq!(provider.create_request_body(&replay).unwrap(), expected);
            assert!(!expected.to_string().contains("operit_provider_data"));
            assert_eq!(provider.input_token_count(), 0);
            if native {
                let declarations = ChatUtils::estimate_token_count(&expected["tools"].to_string());
                let argument_text = r#"list_files{"path":"."}"#;
                let round = if route == "responses" {
                    ChatUtils::estimate_token_count("think") + ChatUtils::estimate_token_count(argument_text)
                } else {
                    ChatUtils::estimate_token_count(&format!("think{argument_text}"))
                };
                assert_eq!(estimate, declarations + ChatUtils::estimate_token_count("inspect")
                    + 20 * (round + ChatUtils::estimate_token_count("directory")));
            } else {
                assert!(expected.get("tools").is_none());
                assert_eq!(provider.calculate_input_tokens(&noisy, &[]).await.unwrap(), estimate);
            }
        }
    }
}

/// Cached input is already included. Only the replayed parts of a reply cost extra.
#[tokio::test]
async fn measured_window_tracks_replayed_input() {
    use crate::chat::llmprovider::AIService::AIService;
    use crate::chat::llmprovider::ProviderMediaTestSupport::send_request;
    use crate::chat::enhance::MultiServiceManager::SharedAIServiceHandle;
    use crate::chat::enhance::RequestWindow::WindowMeasurement;
    use crate::chat::llmprovider::RateLimitedAIService::RateLimitedAIService;
    use operit_model::MessagePart::MessagePart;

    for responses in [false, true] {
        let route = if responses { "responses" } else { "chat/completions" };
        let mut provider = DeepseekProvider::new(
            format!("https://fixture.invalid/{route}"), String::new().into(), "test".into(),
            "DEEPSEEK".into(), Vec::new(), false, false, false, Vec::new(), true,
            test_runtime_context(),
        );
        let mut history = vec![PromptTurn::new(PromptTurnKind::USER, "test")];
        let parent = provider.open_ai_parent(responses);
        parent.apply_reported_usage(&json!({
            "prompt_tokens": 900000, "prompt_tokens_details": {"cached_tokens": 700000},
            "completion_tokens": 300,
        }));
        let generation = provider.setActiveParent(parent);
        provider.finishActiveParent(generation);
        let measured = provider.reported_token_usage().unwrap().totalInputTokens.unwrap();
        provider.reset_token_counts();
        let wrapped = RateLimitedAIService::new(Box::new(provider), None, None);
        let handle: SharedAIServiceHandle = std::sync::Arc::new(tokio::sync::Mutex::new(Box::new(wrapped)));
        let service = handle.lock().await;
        let input = service.estimate_input(&send_request(history.clone())).await.unwrap();
        let measurement = WindowMeasurement::new(&handle, input.clone(), measured);
        assert_eq!(measurement.size(&handle, &input), 900000);
        history.push(PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![
            MessagePart::thinking("thought".into(), 0, "abcd".into()),
            MessagePart::markdown("reply".into(), 1, "efgh".into()),
        ]));
        let appended = service.estimate_input(&send_request(history.clone())).await.unwrap();
        assert_eq!(appended.thinking, 1);
        assert_eq!(measurement.size(&handle, &appended), 900002);
        history[0] = PromptTurn::new(PromptTurnKind::USER, "edit");
        let edited = service.estimate_input(&send_request(history)).await.unwrap();
        assert_eq!(measurement.size(&handle, &edited), 3);
    }
}
