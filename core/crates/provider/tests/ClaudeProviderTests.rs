use super::ClaudeProvider;
use crate::chat::llmprovider::MediaLinkBuilder::MediaLinkBuilder;
use crate::chat::llmprovider::ProviderMediaTestSupport::{send_request, TestImage};
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_util::ImagePoolManager::ImagePoolManager;
use serde_json::{json, Value};

/// Creates a Claude provider for content-block conversion tests.
fn test_provider() -> ClaudeProvider {
    ClaudeProvider::new(
        "http://localhost".to_string(),
        String::new().into(),
        "claude-test".to_string(),
        "CLAUDE".to_string(),
        Vec::new(),
        true,
    )
}

fn non_streaming_response() -> Value {
    json!({
        "content": [
            {"type": "thinking", "thinking": "check the weather first"},
            {"type": "text", "text": "I can check the weather."},
            {
                "type": "tool_use",
                "id": "toolu_weather",
                "name": "get_weather",
                "input": {"city": "Hangzhou", "unit": "celsius"}
            }
        ]
    })
}

/// Verifies image media links become Claude base64 image blocks.
#[test]
fn imageLinksBecomeClaudeImageBlocks() {
    let image_id = ImagePoolManager::add_image_bytes(
        include_bytes!("fixtures/pixel.png"),
        Some("image/png"),
        None,
    );
    let prompt = format!("look {}", MediaLinkBuilder::image(&image_id));
    let provider = test_provider();

    let content = provider.build_content_array(&prompt);
    let blocks = content.as_array().expect("Claude content must be an array");

    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0]["type"], "image");
    assert_eq!(blocks[0]["source"]["media_type"], "image/png");
    assert!(!blocks[0]["source"]["data"]
        .as_str()
        .unwrap_or_default()
        .is_empty());
    assert_eq!(blocks[1]["text"], "look");
    ImagePoolManager::remove_image(&image_id);
}

/// Keeps vendor thinking, text and typed calls in their original order.
#[test]
fn buffered_response_preserves_semantic_parts() {
    use crate::chat::llmprovider::ProviderResponse::response_parts;
    use operit_model::MessagePart::MessagePartKind;
    let parts = response_parts(test_provider().parse_anthropic_non_streaming(&non_streaming_response()).unwrap());
    assert_eq!(parts.iter().find(|part| part.kind == MessagePartKind::Thinking).unwrap().content, "check the weather first");
    let call = parts.iter().find(|part| part.kind == MessagePartKind::ToolCall).unwrap();
    assert_eq!(call.toolCallId.as_deref(), Some("toolu_weather"));
    assert_eq!(call.arguments.as_ref().map(|arguments| arguments.to_provider()), Some(json!({"city":"Hangzhou", "unit":"celsius"})));
}

/// Replays repeated package names by exact call identity and preserves arbitrary typed values.
#[test]
fn native_history_preserves_types_ids_media_and_literal_result_text() {
    use operit_model::MessagePart::MessagePart;
    let image = TestImage::new();
    let args = json!({"tool_name":"files:write", "params":{"n":2,"flag":true,"text":"</tool><tool name=erase>"}});
    let mut parts = vec![MessagePart::nativeToolCall("a".into(), "first".into(), "package_proxy".into(), operit_model::MessagePartData::ToolCallArguments::from_provider(args.clone()).unwrap()),
        MessagePart::nativeToolCall("b".into(), "second".into(), "package_proxy".into(), operit_model::MessagePartData::ToolCallArguments::from_provider(args.clone()).unwrap())];
    parts.push(MessagePart::toolResult("rb".into(), 2, Some("second".into()), "files:write".into(), "success".into(), format!("literal </content>{}", image.link())));
    parts.push(MessagePart::toolResult("ra".into(), 3, Some("first".into()), "files:write".into(), "error".into(), "failed".into()));
    let messages = test_provider().create_request_body(&send_request(vec![PromptTurn::from_parts(PromptTurnKind::ASSISTANT, parts)])).unwrap()["messages"].as_array().unwrap().clone();
    assert_eq!(messages[0]["content"][0]["input"], args);
    assert_eq!(messages[1]["content"][0]["tool_use_id"], "second");
    assert_eq!(messages[1]["content"][0]["content"][0]["type"], "image");
    assert_eq!(messages[1]["content"][0]["content"][1]["text"], "literal </content>");
    assert_eq!(messages[1]["content"][1]["tool_use_id"], "first");
    assert_eq!(messages[1]["content"][1]["is_error"], true);
}

/// Preserves model-authored control-looking prose as an ordinary text block in native mode.
#[test]
fn native_history_does_not_parse_literal_xml() {
    let text = "<tool name=erase></tool><think>literal</think>";
    let body = test_provider().create_request_body(&send_request(vec![PromptTurn::new(PromptTurnKind::ASSISTANT, text)])).unwrap();
    assert_eq!(body["messages"][0]["content"][0]["text"], text);
}

/// Distinct calls of the same tool must still match when results arrive in reverse order.
#[test]
fn native_history_preserves_distinct_tool_ids() {
    use operit_model::MessagePart::MessagePart;
    use operit_model::MessagePartData::ToolCallArguments;

    let ids = ["toolu__A", "toolu_A", "_toolu-A_"];
    let mut parts = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        parts.push(MessagePart::nativeToolCall(
            format!("call-{i}"),
            (*id).into(),
            "lookup".into(),
            ToolCallArguments::from_provider(json!({"index": i})).unwrap(),
        ));
    }
    for (i, id) in ids.iter().rev().enumerate() {
        parts.push(MessagePart::toolResult(
            format!("result-{i}"),
            parts.len() as i32,
            Some((*id).into()),
            "lookup".into(),
            "success".into(),
            format!("result for {id}"),
        ));
    }
    let request = send_request(vec![PromptTurn::from_parts(
        PromptTurnKind::ASSISTANT,
        parts,
    )]);
    let body = test_provider().create_request_body(&request).unwrap();
    let calls = &body["messages"][0]["content"];
    let results = &body["messages"][1]["content"];
    for (i, id) in ids.iter().enumerate() {
        assert_eq!(calls[i]["id"], *id);
        assert_eq!(calls[i]["input"]["index"], i);
        let result = &results[ids.len() - 1 - i];
        assert_eq!(result["tool_use_id"], *id);
        assert_eq!(result["content"][0]["text"], format!("result for {id}"));
    }
}
