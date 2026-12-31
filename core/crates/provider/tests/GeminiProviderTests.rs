use operit_model::MessagePart::{MessagePart, MessagePartKind};
use crate::chat::llmprovider::ProviderResponse::response_parts;
use super::GeminiProvider;
use crate::chat::llmprovider::MediaLinkBuilder::MediaLinkBuilder;
use operit_model::ModelConfigData::ModelBuiltinTool;
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_util::ImagePoolManager::ImagePoolManager;

/// Creates a Gemini provider for content-part conversion tests.
fn test_provider() -> GeminiProvider {
    GeminiProvider::new(
        "http://localhost".to_string(),
        String::new().into(),
        "gemini-test".to_string(),
        "GEMINI".to_string(),
        Vec::new(),
        Vec::<ModelBuiltinTool>::new(),
        true,
    )
}

/// Keeps a real function-call signature on its original call part during history replay.
#[test]
fn signed_function_call_response_round_trips_into_continuation() {
    use serde_json::json;

    for signature_key in ["thoughtSignature", "thought_signature"] {
        let mut provider = test_provider();
        let mut call_part = json!({"functionCall": {"name": "echo", "args": {"text": "ping"}}});
        call_part[signature_key] = json!("opaque-signature+/=");
        let response = json!({"candidates": [{"content": {"parts": [call_part]}}]});
        let (events, _) = provider.extract_content_from_json(&response).unwrap();
        let parts = response_parts(events);
        let id = parts.iter().find(|part| part.kind == MessagePartKind::ToolCall).unwrap().toolCallId.clone().unwrap();
        let history = vec![PromptTurn::from_parts(PromptTurnKind::ASSISTANT, parts), PromptTurn::from_parts(PromptTurnKind::TOOL_RESULT,
            vec![MessagePart::toolResult("result".into(), 0, Some(id), "echo".into(), "success".into(), "ping".into())])];
        let (contents, _, _) = provider.build_contents_and_count_tokens(&history, None, false).unwrap();
        assert_eq!(contents[0]["role"], "model");
        assert_eq!(contents[0]["parts"][0]["functionCall"]["args"], json!({"text":"ping"}));
        assert_eq!(contents[0]["parts"][0]["thoughtSignature"], "opaque-signature+/=");
        assert_eq!(contents[1]["parts"][0]["functionResponse"]["name"], "echo");
        assert_eq!(contents[1]["parts"][0]["functionResponse"]["response"]["result"], "ping");
    }
}

/// Parallel responses stay together before signed thinking and prose from the next assistant turn.
#[test]
fn parallel_responses_precede_interleaved_assistant_parts() {
    let mut thought = MessagePart::thinking("thought".into(), 3, "inspect".into());
    thought.providerData.geminiThoughtSignature = Some("signature".into());
    let history = [PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![
        MessagePart::toolCall("first".into(), 0, "a".into(), "read".into(), Default::default()),
        MessagePart::toolCall("second".into(), 1, "b".into(), "read".into(), Default::default()),
        MessagePart::toolResult("rb".into(), 2, Some("b".into()), "read".into(), "success".into(), "two".into()),
        thought,
        MessagePart::markdown("body".into(), 4, "  progress\n".into()),
        MessagePart::toolResult("ra".into(), 5, Some("a".into()), "read".into(), "success".into(), "one".into()),
    ])];
    let (contents, _, _) = test_provider().build_contents_and_count_tokens(&history, None, true).unwrap();
    assert_eq!(contents.len(), 3);
    assert_eq!(contents[1]["parts"][0]["functionResponse"]["id"], "b");
    assert_eq!(contents[1]["parts"][1]["functionResponse"]["id"], "a");
    assert_eq!(contents[2]["parts"][0]["thoughtSignature"], "signature");
    assert_eq!(contents[2]["parts"][0]["text"], "inspect");
    assert_eq!(contents[2]["parts"][1]["text"], "  progress\n");
}

/// Negotiates SSE while deferring credential encoding to the shared HTTP transport.
#[test]
fn streaming_request_negotiates_sse_and_encodes_query_authentication() {
    let provider = test_provider();
    let url = url::Url::parse(&provider.request_url(true).unwrap()).unwrap();
    let pairs = url.query_pairs().collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(pairs.get("alt").map(|s| s.as_ref()), Some("sse"));
    assert!(!pairs.contains_key("key"));
    let url = url::Url::parse(&provider.request_url(false).unwrap()).unwrap();
    assert!(!url.query_pairs().any(|(name, _)| name == "alt"));
}

/// Verifies image media links become Gemini inline_data parts.
#[test]
fn imageLinksBecomeGeminiInlineDataParts() {
    let image_id = ImagePoolManager::add_image_bytes(
        include_bytes!("fixtures/pixel.png"),
        Some("image/png"),
        None,
    );
    let prompt = format!("look {}", MediaLinkBuilder::image(&image_id));
    let provider = test_provider();

    let parts = provider.build_parts_array(&prompt);

    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0]["inline_data"]["mime_type"], "image/png");
    assert!(!parts[0]["inline_data"]["data"]
        .as_str()
        .unwrap_or_default()
        .is_empty());
    assert_eq!(parts[1]["text"], "look");
    ImagePoolManager::remove_image(&image_id);
}

/// Verifies Gemini pairs package-proxy calls with the proxied tool result name.
#[test]
fn packageProxyResultMatchesGeminiFunctionCall() {
    let provider = test_provider();
    let image_id = ImagePoolManager::add_image_bytes(include_bytes!("fixtures/pixel.png"), Some("image/png"), None);
    let expected_image = ImagePoolManager::get_image(&image_id).unwrap().base64;
    let history = vec![PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![MessagePart::nativeToolCall("call".into(), "id".into(), "package_proxy".into(), operit_model::MessagePartData::ToolCallArguments::from_provider(serde_json::json!({"tool_name":"daily_life:get_current_date","params":{}})).unwrap())]),
        PromptTurn::from_parts(PromptTurnKind::TOOL_RESULT, vec![MessagePart::toolResult("result".into(), 0, Some("id".into()), "daily_life:get_current_date".into(), "success".into(), format!("2026-09-12{}", MediaLinkBuilder::image(&image_id)))])];

    let (contents, _, _) = provider
        .build_contents_and_count_tokens(&history, None, true)
        .expect("Gemini contents must be buildable");
    ImagePoolManager::remove_image(&image_id);
    assert_eq!(contents.len(), 2);
    assert_eq!(
        contents[0].pointer("/parts/0/functionCall/name"),
        Some(&serde_json::json!("package_proxy"))
    );
    assert_eq!(
        contents[1].pointer("/parts/0/functionResponse/name"),
        Some(&serde_json::json!("package_proxy"))
    );
    assert_eq!(
        contents[1].pointer("/parts/0/functionResponse/response/result"),
        Some(&serde_json::json!("2026-09-12"))
    );
    assert_eq!(contents[1]["parts"][1]["inline_data"]["mime_type"], "image/png");
    assert_eq!(contents[1]["parts"][1]["inline_data"]["data"], expected_image);
}

/// Verifies audio and video media links become Gemini inline_data parts.
#[test]
fn audioAndVideoLinksBecomeGeminiInlineDataParts() {
    use operit_util::MediaPoolManager::MediaPoolManager;

    let audio_id = MediaPoolManager::add_media_bytes(b"audio", "audio/mpeg");
    let video_id = MediaPoolManager::add_media_bytes(b"video", "video/mp4");
    let prompt = format!(
        "listen {} watch {}",
        MediaLinkBuilder::audio(&audio_id),
        MediaLinkBuilder::video(&video_id)
    );
    let provider = test_provider();

    let parts = provider.build_parts_array(&prompt);

    MediaPoolManager::remove_media(&audio_id);
    MediaPoolManager::remove_media(&video_id);

    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0]["inline_data"]["mime_type"], "audio/mpeg");
    assert_eq!(parts[0]["inline_data"]["data"], "YXVkaW8=");
    assert_eq!(parts[1]["inline_data"]["mime_type"], "video/mp4");
    assert_eq!(parts[1]["inline_data"]["data"], "dmlkZW8=");
    assert_eq!(parts[2]["text"], "listen  watch");
}

/// Verifies overlapping think/thinking ranges cannot invert the slice cursor.
#[test]
fn native_prose_keeps_thinking_tags_literal() {
    let literal = "<think>a<thinking>b</thinking>c</think>tail";
    let (contents, _, _) = test_provider().build_contents_and_count_tokens(&[PromptTurn::new(PromptTurnKind::ASSISTANT, literal)], None, false).unwrap();
    assert_eq!(contents[0]["parts"][0]["text"], literal);
}

#[test]
fn tool_results_keep_literal_content_tags() {
    let provider = test_provider();
    for payload in ["before</content>after", "<content>literal</content>tail"] {
        let history = vec![PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![MessagePart::nativeToolCall("call".into(), "id".into(), "read_file".into(), operit_model::MessagePartData::ToolCallArguments::from_provider(serde_json::json!({})).unwrap())]),
            PromptTurn::from_parts(PromptTurnKind::TOOL_RESULT, vec![MessagePart::toolResult("result".into(), 0, Some("id".into()), "read_file".into(), "success".into(), payload.into())])];
        let (contents, _, _) = provider.build_contents_and_count_tokens(&history, None, true).unwrap();
        assert_eq!(contents[1]["parts"][0]["functionResponse"]["response"]["result"], payload);
    }
}

/// Reports total prompt tokens (including cached input) on AIService::input_token_count.
#[test]
fn apply_usage_reports_total_input_tokens_including_cache() {
    use crate::chat::llmprovider::AIService::AIService;
    use serde_json::json;

    let mut provider = test_provider();
    provider.apply_usage(Some(&json!({
        "promptTokenCount": 537115,
        "cachedContentTokenCount": 431738,
        "candidatesTokenCount": 3274,
        "thoughtsTokenCount": 1757
    })));
    assert_eq!(provider.input_token_count(), 537115);
    assert_eq!(provider.cached_input_token_count(), 431738);
    assert_eq!(provider.output_token_count(), 3274);
    assert_eq!(provider.reasoning_token_count(), 1757);
}

/// Gemini accepts parameterless functions and open-ended package arguments separately.
#[test]
fn declares_open_object_and_parameterless_tools() {
    use operit_model::ToolPrompt::{ToolParameterSchema, ToolPrompt};
    use serde_json::json;

    let mut proxy = ToolPrompt::new("package_proxy".into(), String::new());
    let mut params = ToolParameterSchema::new("params".into(), "Package arguments".into());
    params.r#type = "object".into();
    proxy.parametersStructured = Some(vec![params]);
    let tools = test_provider().build_tool_definitions_for_gemini(&[
        proxy,
        ToolPrompt::new("list_core_nodes".into(), String::new()),
    ]);
    let schema = &tools[0]["parametersJsonSchema"];
    assert_eq!(schema["properties"]["params"]["additionalProperties"], true);
    assert_eq!(schema["required"], json!(["params"]));
    assert!(tools[0].get("parameters").is_none());
    assert_eq!(tools[1], json!({"name":"list_core_nodes", "description":""}));
}

/// Only Gemini's two supported penalty controls belong in generationConfig.
#[test]
fn maps_builtin_penalties() {
    use operit_model::ModelParameter::{ModelParameter, ParameterCategory, ParameterValueType};
    use serde_json::{json, Map, Value};

    let parameters = ["presence_penalty", "frequency_penalty", "repetition_penalty"].map(|name| {
        let mut parameter = ModelParameter::new(
            name.into(), name.into(), name.into(), json!(0), json!(0.5), true,
            ParameterValueType::FLOAT,
        );
        parameter.category = ParameterCategory::REPETITION;
        parameter
    });
    let mut root = Map::new();
    let mut config = Map::new();
    test_provider().apply_model_parameters(&mut root, &mut config, &parameters).unwrap();
    assert!(root.is_empty());
    assert_eq!(Value::Object(config), json!({"presencePenalty":0.5, "frequencyPenalty":0.5}));
}

/// A trailing signature is not output and must not overwrite a preceding signed part.
#[tokio::test(flavor = "current_thread")]
async fn standalone_signatures_survive_streaming_and_history() {
    use crate::chat::llmprovider::ProviderResponse::normalize_text_protocol;
    use serde_json::json;
    for native in [true, false] {
        let mut provider = test_provider();
        provider.enable_tool_call = native;
        let mut events = Vec::new();
        for (part, output) in [
            (json!({"text":"answer"}), true),
            (json!({"text":"", "thoughtSignature":"one"}), false),
            (json!({"thought_signature":"two"}), false),
            (json!({"text":"mo"}), true),
            (json!({"text":"re"}), true),
        ] {
            let chunk = json!({"candidates":[{"content":{"parts":[part]}}]});
            let (delta, has_output) = provider.extract_content_from_json(&chunk).unwrap();
            assert_eq!(has_output, output);
            events.extend(delta);
        }
        if !native {
            let source = super::response_stream_from_events(std::mem::take(&mut events));
            let mut stream = normalize_text_protocol(source, vec![]);
            stream.collect(&mut |event| events.push(event)).await;
            assert!(stream.terminal_failure().is_none());
        }
        let history = [PromptTurn::from_parts(PromptTurnKind::ASSISTANT, response_parts(events))];
        let (contents, _, _) = provider.build_contents_and_count_tokens(&history, None, false).unwrap();
        assert_eq!(contents[0]["parts"], json!([
            {"text":"answer"}, {"text":"", "thoughtSignature":"one"},
            {"text":"", "thoughtSignature":"two"}, {"text":"more"}
        ]));
    }
}

/// Hiding thought summaries must not expose them or move their signatures onto the answer.
#[test]
fn signed_thought_and_answer_keep_separate_boundaries() {
    use serde_json::json;
    let mut provider = test_provider();
    let parts = json!([
        {"thought":true,"text":"summary","thoughtSignature":"reasoning"},
        {"text":"answer","thoughtSignature":"answer-signature"}, {"text":"tail"}
    ]);
    let response = json!({"candidates":[{"content":{"parts":parts}}]});
    let (events, _) = provider.extract_content_from_json(&response).unwrap();
    let history = [PromptTurn::from_parts(PromptTurnKind::ASSISTANT, response_parts(events))];
    let (shown, _, _) = provider.build_contents_and_count_tokens(&history, None, true).unwrap();
    assert_eq!(shown[0]["parts"], parts);
    let (hidden, _, _) = provider.build_contents_and_count_tokens(&history, None, false).unwrap();
    assert_eq!(hidden[0]["parts"], json!([
        {"text":"","thoughtSignature":"reasoning"},
        {"text":"answer","thoughtSignature":"answer-signature"}, {"text":"tail"}
    ]));
}
