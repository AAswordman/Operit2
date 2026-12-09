use crate::tools::ToolExecutionLimits::ToolExecutionLimits;
use operit_plugin_sdk::js_sdk::results::ToolResultData;
use serde::{Deserialize, Serialize};

const TOOL_RESULT_TRUNCATION_SUFFIX: &str = "\n[工具结果过长，已截断]";
pub const ENHANCED_EMPTY_RESPONSE_WARNING: &str = "警告：本轮返回内容全部为空。请继续完成当前任务，并输出正文内容或调用所需工具。";
pub const ENHANCED_PURE_THINKING_ONLY_WARNING: &str = "警告：请输出正文内容，禁止仅输出思考内容。";

#[derive(Clone, Serialize, Deserialize)]
pub struct ToolResult {
    pub toolName: String,
    pub success: bool,
    pub result: ToolResultData,
    pub error: Option<String>,
}

pub struct ConversationMarkupManager;

impl ConversationMarkupManager {
    /// Builds a bounded semantic result and its provider/display projections without XML parsing.
    pub fn toolResultPart(
        callId: String,
        result: &ToolResult,
        modelResult: &ToolResult,
        display: Option<&operit_plugin_sdk::js_sdk::tool_display::ToolDisplayDeclaration>,
    ) -> operit_model::MessagePart::MessagePart {
        let payload = |result: &ToolResult, detail: String| {
            let text = if result.success { detail } else {
                [result.error.as_deref().unwrap_or("").trim(), detail.trim()]
                    .into_iter().filter(|value| !value.is_empty()).collect::<Vec<_>>().join("\n\n")
            };
            Self::truncatePayload(&text, ToolExecutionLimits::MAX_SINGLE_TOOL_RESULT_MESSAGE_CHARS)
        };
        let content = payload(result, result.result.toString());
        let modelContent = payload(modelResult, modelResult.result.toModelString());
        let mut part = operit_model::MessagePart::MessagePart::toolResult(
            format!("result-{callId}"), 0, Some(callId), result.toolName.clone(),
            if result.success { "success" } else { "error" }.into(), content,
        );
        if part.content != modelContent { part.attributes.insert("model_content".into(), modelContent); }
        if let Some(display) = display {
            part.attributes.insert("display".into(), serde_json::to_string(display).expect("tool display serializes"));
            if display.result_renderer != operit_plugin_sdk::js_sdk::tool_display::ToolResultRenderer::Text {
                let data = match result.result.displayData() {
                    ToolResultData::JsonResultData(data) => serde_json::to_string(&data.value),
                    data => serde_json::to_string(data),
                }.expect("tool result serializes");
                if data.len() <= ToolExecutionLimits::MAX_SINGLE_TOOL_RESULT_MESSAGE_CHARS {
                    part.attributes.insert("result_data".into(), data);
                }
            }
        }
        part
    }

    /// Truncates text on Unicode scalar boundaries while retaining the explicit marker.
    fn truncatePayload(payload: &str, maxChars: usize) -> String {
        if payload.chars().count() <= maxChars {
            return payload.to_string();
        }
        if maxChars == 0 {
            return String::new();
        }
        let suffix_len = TOOL_RESULT_TRUNCATION_SUFFIX.chars().count();
        if suffix_len >= maxChars {
            return TOOL_RESULT_TRUNCATION_SUFFIX
                .chars()
                .take(maxChars)
                .collect();
        }
        let keep = maxChars - suffix_len;
        let mut truncated = payload.chars().take(keep).collect::<String>();
        truncated = truncated.trim_end().to_string();
        truncated.push_str(TOOL_RESULT_TRUNCATION_SUFFIX);
        truncated
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::ToolResultDataClasses::stringResultData;
    use operit_plugin_sdk::js_sdk::results::{FileApplyResultData, FileOperationData, JsonResultData};
    use operit_plugin_sdk::js_sdk::tool_display::{ToolDisplayDeclaration, ToolResultRenderer};

    /// Creates one semantic result with explicitly supplied status and opaque text.
    fn result(success: bool, text: &str) -> ToolResult {
        ToolResult { toolName: "example:tool".into(), success, result: stringResultData(text), error: None }
    }

    /// Preserves control-looking payloads and error details without introducing nested envelopes.
    #[test]
    fn result_payloads_remain_literal_and_errors_are_reported_once() {
        let source = "<content>before</content>after</content><error>literal</error>";
        for success in [true, false] {
            let part = ConversationMarkupManager::toolResultPart("id".into(), &result(success, source), &result(success, source), None);
            assert_eq!(part.content, source);
            assert_eq!(part.toolCallId.as_deref(), Some("id"));
            assert_eq!(part.attributes["status"], if success { "success" } else { "error" });
        }
        let mut failed = result(false, "ordinary output");
        failed.error = Some("execution failed".into());
        let part = ConversationMarkupManager::toolResultPart("id".into(), &failed, &failed, None);
        assert_eq!(part.content, "execution failed\n\nordinary output");
    }

    /// Keeps mutation source in its display projection and stores compact model content independently.
    #[test]
    fn mutation_projections_survive_structured_storage() {
        for name in ["write_file", "edit_file", "apply_file", "custom:mutation"] {
            let result = ToolResult { toolName: name.into(), success: true, error: None, result: ToolResultData::FileApplyResultData(FileApplyResultData {
                operation: FileOperationData { operation: "write".into(), path: "/work/a.txt".into(), successful: true, details: "Updated /work/a.txt".into() },
                diffContent: Some("-old_source\n+new_source".into()), aiDiffInstructions: String::new(),
            }) };
            let part = ConversationMarkupManager::toolResultPart("id".into(), &result, &result, None);
            let restored: operit_model::MessagePart::MessagePart = serde_json::from_str(&serde_json::to_string(&part).unwrap()).unwrap();
            assert_eq!(part, restored);
            assert!(part.content.contains("old_source"));
            assert!(part.attributes["model_content"].contains("Changes: +1 -1 lines"));
            assert!(!part.attributes["model_content"].contains("source"));
        }
    }

    /// Stores typed plugin display data only for an explicitly declared non-text renderer.
    #[test]
    fn display_metadata_is_explicit_and_preserves_json_types() {
        let payload = serde_json::json!({"path":"/a&b", "entries":[]});
        let result = ToolResult { result: ToolResultData::JsonResultData(JsonResultData { value: payload.clone() }), ..result(true, "") };
        let mut display = ToolDisplayDeclaration::default();
        for declaration in [None, Some(&display)] {
            let part = ConversationMarkupManager::toolResultPart("id".into(), &result, &result, declaration);
            assert!(!part.attributes.contains_key("result_data"));
        }
        display.result_renderer = ToolResultRenderer::Directory;
        let part = ConversationMarkupManager::toolResultPart("id".into(), &result, &result, Some(&display));
        assert_eq!(serde_json::from_str::<serde_json::Value>(&part.attributes["result_data"]).unwrap(), payload);
        assert_eq!(serde_json::from_str::<ToolDisplayDeclaration>(&part.attributes["display"]).unwrap(), display);
    }

    /// Bounds Unicode payloads independently of their type and preserves the real failure status.
    #[test]
    fn semantic_payload_budgets_preserve_unicode_and_status() {
        let limit = ToolExecutionLimits::MAX_SINGLE_TOOL_RESULT_MESSAGE_CHARS;
        for success in [true, false] {
            for size in [0, limit - 1, limit, limit + 1] {
                let text = "文".repeat(size);
                let result = result(success, &text);
                let part = ConversationMarkupManager::toolResultPart("id".into(), &result, &result, None);
                assert!(part.content.chars().count() <= limit);
                if size <= limit { assert_eq!(part.content, text); }
                else { assert!(part.content.ends_with(TOOL_RESULT_TRUNCATION_SUFFIX)); }
            }
        }
        let payload = serde_json::json!({"oversized":"x".repeat(limit+1)});
        let result = ToolResult { result: ToolResultData::JsonResultData(JsonResultData { value: payload }), ..result(true, "") };
        let display = ToolDisplayDeclaration { result_renderer: ToolResultRenderer::Directory, ..Default::default() };
        let part = ConversationMarkupManager::toolResultPart("id".into(), &result, &result, Some(&display));
        assert!(!part.attributes.contains_key("result_data"));
    }
}
