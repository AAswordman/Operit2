use crate::tools::ToolExecutionLimits::ToolExecutionLimits;
use operit_model::MessagePartCodec::{is_tool_result_blob_hash, MessagePartCodec};
use operit_plugin_sdk::js_sdk::results::ToolResultData;
use operit_util::ChatMarkupRegex::ChatMarkupRegex;
use serde::{Deserialize, Serialize};

const TOOL_RESULT_TRUNCATION_SUFFIX: &str = "\n[工具结果过长，已截断]";
pub const ENHANCED_EMPTY_RESPONSE_WARNING: &str = "警告：本轮返回内容全部为空。请继续完成当前任务，并输出正文内容或调用所需工具。";
pub const ENHANCED_PURE_THINKING_ONLY_WARNING: &str = "警告：请输出正文内容，禁止仅输出思考内容。";
pub const ENHANCED_TRUNCATED_TOOL_CALL_WARNING: &str = "警告：检测到工具调用输出被截断。本轮所有工具调用均已作废且不会执行。请尝试减少单次输出、拆分任务，或更换更合适的模型/供应商后重试。";

#[derive(Clone, Serialize, Deserialize)]
pub struct ToolResult {
    pub toolName: String,
    pub success: bool,
    pub result: ToolResultData,
    pub error: Option<String>,
}

pub struct ConversationMarkupManager;

impl ConversationMarkupManager {
    /// Creates an explicit tool-error status message.
    pub fn createToolErrorStatus(toolName: &str, errorMessage: &str) -> String {
        Self::createToolResultXml(toolName, "error", errorMessage)
    }

    /// Creates a conversation warning without fabricating a tool result.
    pub fn createWarningStatus(warningMessage: &str) -> String {
        format!(r#"<status type="warning">{}</status>"#, warningMessage)
    }

    /// Formats one result within a single Unicode-scalar budget.
    pub fn formatToolResultForMessage(result: &ToolResult) -> String {
        Self::formatToolResultWithDetail(result, &result.result.toModelString())
    }

    /// Formats one bounded result and records the address of its complete payload.
    pub fn formatToolResultForMessageWithBlobHash(
        result: &ToolResult,
        blobHash: Option<&str>,
    ) -> String {
        let markup = Self::formatToolResultForMessage(result);
        Self::withBlobHashAttribute(markup, blobHash)
    }

    /// Applies the same status envelope and budget to either result projection.
    fn formatToolResultWithDetail(result: &ToolResult, detail: &str) -> String {
        if result.success {
            Self::createBoundedToolResultXml(
                &result.toolName,
                "success",
                detail,
            )
        } else {
            let message = result.error.clone().unwrap_or_default().trim().to_string();
            let detail = detail.trim().to_string();
            let errorPayload = if !message.is_empty() && !detail.is_empty() {
                format!("{message}\n\n{detail}")
            } else if !message.is_empty() {
                message
            } else {
                detail
            };
            Self::createBoundedToolResultXml(&result.toolName, "error", &errorPayload)
        }
    }

    /// Returns the exact full payload kept under a tool result's content address.
    pub fn toolResultPayload(result: &ToolResult) -> String {
        if result.success {
            return result.result.toString();
        }
        let message = result.error.clone().unwrap_or_default().trim().to_string();
        let detail = result.result.toString().trim().to_string();
        if !message.is_empty() && !detail.is_empty() {
            format!("{message}\n\n{detail}")
        } else if !message.is_empty() {
            message
        } else {
            detail
        }
    }

    /// Adds structured UI metadata without changing the text-only model result contract.
    pub fn formatToolResultForDisplay(
        result: &ToolResult,
        display: Option<&operit_plugin_sdk::js_sdk::tool_display::ToolDisplayDeclaration>,
    ) -> String {
        Self::formatToolResultForDisplayWithModelResultAndBlobHash(result, result, display, None)
    }

    /// Persists both projections, including invocations that emitted multiple result steps.
    pub fn formatToolResultForDisplayWithModelResult(
        result: &ToolResult,
        modelResult: &ToolResult,
        display: Option<&operit_plugin_sdk::js_sdk::tool_display::ToolDisplayDeclaration>,
    ) -> String {
        Self::formatToolResultForDisplayWithModelResultAndBlobHash(result, modelResult, display, None)
    }

    /// Adds structured UI metadata and the complete payload's address to one bounded result.
    pub fn formatToolResultForDisplayWithBlobHash(
        result: &ToolResult,
        display: Option<&operit_plugin_sdk::js_sdk::tool_display::ToolDisplayDeclaration>,
        blobHash: Option<&str>,
    ) -> String {
        Self::formatToolResultForDisplayWithModelResultAndBlobHash(result, result, display, blobHash)
    }

    /// Persists both projections and the blob address in one bounded envelope.
    pub fn formatToolResultForDisplayWithModelResultAndBlobHash(
        result: &ToolResult,
        modelResult: &ToolResult,
        display: Option<&operit_plugin_sdk::js_sdk::tool_display::ToolDisplayDeclaration>,
        blobHash: Option<&str>,
    ) -> String {
        let detail = result.result.toString();
        let mut markup = Self::formatToolResultWithDetail(result, &detail);
        let mut attributes = String::new();
        let mut append = |name: &str, value: String| {
            let escaped = value
                .replace('&', "&amp;")
                .replace('"', "&quot;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            attributes.push_str(&format!(" {name}=\"{escaped}\""));
        };
        if detail != modelResult.result.toModelString() {
            let modelMarkup = Self::formatToolResultForMessage(modelResult);
            let blocks = ChatMarkupRegex::tool_result_blocks(&modelMarkup);
            let body = &blocks[0].body;
            // Persist the complete, already bounded result body.
            append("model_content", body.to_string());
        }
        if let Some(display) = display {
            append(
                "display",
                serde_json::to_string(display).expect("tool display serializes"),
            );
        }
        // Keep complete typed results only when they fit the existing per-result budget.
        // The text result remains available when a structured payload is too large.
        if display.is_some_and(|display| {
            display.result_renderer
                != operit_plugin_sdk::js_sdk::tool_display::ToolResultRenderer::Text
        }) {
            let data = match result.result.displayData() {
                ToolResultData::JsonResultData(data) => serde_json::to_string(&data.value),
                data => serde_json::to_string(data),
            }
            .expect("tool result serializes");
            if data.len() <= ToolExecutionLimits::MAX_SINGLE_TOOL_RESULT_MESSAGE_CHARS {
                append("result_data", data);
            }
        }
        if let Some(end) = markup.find('>') {
            markup.insert_str(end, &attributes);
        }
        Self::withBlobHashAttribute(markup, blobHash)
    }

    /// Bounds each result independently while preserving every result slot in invocation order.
    pub fn buildToolResultMessage(results: &[ToolResult]) -> String {
        Self::buildToolResultMessageWithBlobHashes(results, &[])
    }

    /// Bounds each result and records the address of its complete payload.
    pub fn buildToolResultMessageWithBlobHashes(
        results: &[ToolResult],
        blobHashes: &[Option<String>],
    ) -> String {
        results
            .iter()
            .enumerate()
            .map(|(index, result)| {
                Self::formatToolResultForMessageWithBlobHash(
                    result,
                    blobHashes.get(index).and_then(Option::as_deref),
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Replaces referenced oversized tool payloads with bounded read-back previews for the provider.
    pub fn projectToolResultMessageForSend(
        message: &str,
        inlineLimit: Option<usize>,
    ) -> Result<String, String> {
        let Some(limit) = inlineLimit.filter(|limit| *limit > 0)
        else {
            return Ok(message.to_string());
        };
        let parts = MessagePartCodec::parseAssistantMarkup(message)
            .map_err(|error| format!("Cannot project tool results for send: {error}"))?;
        Ok(MessagePartCodec::assistantMarkupWithToolResultLimit(
            &parts,
            Some(limit),
        ))
    }

    /// Creates the error message for an unavailable tool.
    pub fn createToolNotAvailableError(toolName: &str, details: Option<&str>) -> String {
        let owned;
        let errorMessage = match details {
            Some(value) => value,
            None => {
                owned = format!("The tool `{}` is not available.", toolName);
                &owned
            }
        };
        Self::createToolErrorStatus(toolName, errorMessage)
    }

    /// Records a valid content address on the opening tag without touching the bounded payload.
    fn withBlobHashAttribute(markup: String, blobHash: Option<&str>) -> String {
        let Some(hash) = blobHash.filter(|hash| is_tool_result_blob_hash(hash)) else {
            return markup;
        };
        let Some(end) = markup.find('>') else {
            return markup;
        };
        let mut markup = markup;
        markup.insert_str(end, &format!(" blob_hash=\"{hash}\""));
        markup
    }

    /// Wraps a tool payload in one uniquely named result element.
    fn createToolResultXml(toolName: &str, status: &str, content: &str) -> String {
        let tagName = ChatMarkupRegex::generate_random_tool_result_tag_name();
        format!(r#"<{tagName} name="{toolName}" status="{status}">{content}</{tagName}>"#)
    }

    /// Reserves wrapper and truncation-marker space using the same character unit.
    fn createBoundedToolResultXml(
        toolName: &str,
        status: &str,
        rawPayload: &str,
    ) -> String {
        let tagName = ChatMarkupRegex::generate_random_tool_result_tag_name();
        let wrap = |payload: &str| {
            format!(r#"<{tagName} name="{toolName}" status="{status}">{payload}</{tagName}>"#)
        };
        let maxPayloadChars = ToolExecutionLimits::MAX_SINGLE_TOOL_RESULT_MESSAGE_CHARS
            .saturating_sub(wrap("").chars().count());
        let boundedPayload = Self::truncatePayload(rawPayload, maxPayloadChars);
        wrap(&boundedPayload)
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
    use operit_tools::tools::ToolResultDataClasses::{
        DirectoryListingData, FileEntry, StringResultData, TerminalCommandResultData,
        TerminalImplementation, TerminalType, ToolResultData,
    };
    use operit_tools::ConversationMarkupManager::{ConversationMarkupManager, ToolResult};

    #[test]
    fn tool_result_bodies_preserve_source_tags_without_inner_envelopes() {
        use operit_model::MessagePartCodec::MessagePartCodec;
        use operit_model::MessagePart::MessagePartKind;
        let source = "<content>before</content>after</content><error>literal</error>";
        for success in [true, false] {
            let result = ToolResult {
                toolName: "read_file".into(), success, error: None,
                result: ToolResultData::StringResultData(StringResultData { value: source.into() }),
            };
            for markup in [
                ConversationMarkupManager::formatToolResultForMessage(&result),
                ConversationMarkupManager::formatToolResultForDisplay(&result, None),
            ] {
                let blocks = operit_util::ChatMarkupRegex::ChatMarkupRegex::tool_result_blocks(&markup);
                assert_eq!(blocks[0].body, source);
                let parts = MessagePartCodec::parseAssistantMarkup(&markup).unwrap();
                assert_eq!(parts.iter().find(|part| part.kind == MessagePartKind::ToolResult).unwrap().content, source);
            }
        }
    }

    /// Supplies a mutation whose source must remain visible only in the display projection.
    fn file_mutation_result(name: &str, diff: String) -> ToolResult {
        use operit_plugin_sdk::js_sdk::results::{FileApplyResultData, FileOperationData};
        ToolResult {
            toolName: name.to_string(), success: true, error: None,
            result: ToolResultData::FileApplyResultData(FileApplyResultData {
                operation: FileOperationData {
                    operation: "write".into(), path: "/work/a.txt".into(), successful: true,
                    details: "Updated /work/a.txt".into(),
                },
                diffContent: Some(diff), aiDiffInstructions: String::new(),
            }),
        }
    }

    /// Separates mutation projections by result type, including renamed and package-owned tools.
    #[test]
    fn file_mutation_model_projection_survives_display_storage() {
        use operit_model::MessagePartCodec::MessagePartCodec;
        for name in ["write_file", "edit_file", "apply_file", "create_file", "custom:mutation"] {
            let result = file_mutation_result(name, "--- a\n+++ b\n-old_source\n+new_source".into());
            let model = ConversationMarkupManager::formatToolResultForMessage(&result);
            let display = ConversationMarkupManager::formatToolResultForDisplay(&result, None);
            assert!(display.contains("-old_source\n+new_source"));
            assert!(display.contains("<file-diff"));
            assert!(model.contains("Updated /work/a.txt\nChanges: +1 -1 lines"));
            assert!(!model.contains("source"));
            assert!(!model.contains("file-diff"));

            let parts = MessagePartCodec::parseAssistantMarkup(&display).unwrap();
            let stored = serde_json::to_string(&parts).unwrap();
            let restored: Vec<operit_model::MessagePart::MessagePart> = serde_json::from_str(&stored).unwrap();
            let reloaded = MessagePartCodec::assistantMarkup(&restored);
            assert!(reloaded.contains("Changes: +1 -1 lines"));
            assert!(!reloaded.contains("source"));
            assert!(!reloaded.contains("model_content"));
            assert_eq!(MessagePartCodec::assistantMarkup(&parts), reloaded);
        }
    }

    /// Projects before display truncation so even an oversized diff cannot hide its summary.
    #[test]
    fn file_mutation_summary_survives_large_display_and_error_envelopes() {
        use operit_model::MessagePartCodec::MessagePartCodec;
        let mut result = file_mutation_result("write_file", "+large_source\n".repeat(20_000));
        for failed in [false, true] {
            result.success = !failed;
            result.error = failed.then(|| "verification failed".into());
            let display = ConversationMarkupManager::formatToolResultForDisplay(&result, None);
            assert!(display.contains(super::TOOL_RESULT_TRUNCATION_SUFFIX));
            let parts = MessagePartCodec::parseAssistantMarkup(&display).unwrap();
            let model = MessagePartCodec::assistantMarkup(&parts);
            assert!(model.contains("Changes: +20000 -0 lines"));
            assert!(!model.contains("large_source"));
            assert_eq!(model.contains("verification failed"), failed);
        }
    }

    /// Leaves ordinary source reads intact even when the source describes file-result markup.
    #[test]
    fn source_read_is_not_treated_as_a_mutation_summary() {
        let source = "<file-diff>source</file-diff><file-request-content><![CDATA[example]]></file-request-content>";
        let result = ToolResult {
            toolName: "read_file".into(), success: true, error: None,
            result: ToolResultData::StringResultData(StringResultData { value: source.into() }),
        };
        assert!(ConversationMarkupManager::formatToolResultForMessage(&result).contains(source));
        assert!(!ConversationMarkupManager::formatToolResultForDisplay(&result, None).contains("model_content="));
    }

    #[test]
    fn blob_hash_is_recorded_on_message_and_display_but_not_sent_to_provider() {
        use operit_model::MessagePartCodec::MessagePartCodec;
        let hash = "a".repeat(64);
        let result = ToolResult {
            toolName: "read_file".into(),
            success: true,
            error: None,
            result: ToolResultData::StringResultData(StringResultData { value: "payload".into() }),
        };
        let markup = ConversationMarkupManager::formatToolResultForMessageWithBlobHash(
            &result,
            Some(&hash),
        );
        assert!(markup.contains(&format!("blob_hash=\"{hash}\"")));
        let display = ConversationMarkupManager::formatToolResultForDisplayWithBlobHash(
            &result,
            None,
            Some(&hash),
        );
        assert!(display.contains(&format!("blob_hash=\"{hash}\"")));
        let parsed = MessagePartCodec::parseAssistantMarkup(&markup).unwrap();
        let part = parsed
            .iter()
            .find(|part| part.kind == operit_model::MessagePart::MessagePartKind::ToolResult)
            .unwrap();
        assert_eq!(part.attributes.get("blob_hash").map(String::as_str), Some(hash.as_str()));
        assert!(!MessagePartCodec::assistantMarkup(std::slice::from_ref(part)).contains("blob_hash="));

        let invalid = ConversationMarkupManager::formatToolResultForMessageWithBlobHash(
            &result,
            Some("not-a-hash"),
        );
        assert!(!invalid.contains("blob_hash="));
    }

    #[test]
    fn provider_projection_replaces_only_referenced_oversized_results() {
        let hash = "b".repeat(64);
        let content = "x".repeat(5_000);
        let result = ToolResult {
            toolName: "read_file".into(),
            success: true,
            error: None,
            result: ToolResultData::StringResultData(StringResultData {
                value: content.clone(),
            }),
        };
        let message = ConversationMarkupManager::buildToolResultMessageWithBlobHashes(
            std::slice::from_ref(&result),
            &[Some(hash.clone())],
        );
        assert!(message.contains(&content));
        let projected = ConversationMarkupManager::projectToolResultMessageForSend(
            &message,
            Some(500),
        )
        .unwrap();
        assert!(!projected.contains(&content));
        assert!(projected.contains("read_tool_result"));
        assert!(!projected.contains("blob_hash="));
        assert_eq!(
            ConversationMarkupManager::projectToolResultMessageForSend(
                &message,
                None,
            )
            .unwrap(),
            message
        );
    }

    #[test]
    fn display_metadata_preserves_native_result_type_and_stays_out_of_provider_text() {
        use operit_model::MessagePartCodec::MessagePartCodec;
        use operit_plugin_sdk::js_sdk::tool_display::ToolDisplayDeclaration;
        let result = ToolResult {
            toolName: "example:z42".into(),
            success: true,
            error: None,
            result: ToolResultData::DirectoryListingData(DirectoryListingData {
                path: "/remote/a&b".into(),
                entries: vec![],
            }),
        };
        let display = ToolDisplayDeclaration {
            label: std::collections::BTreeMap::from([("fr".into(), "Lire & \"voir\"".into())]),
            icon: "folder".into(),
            target_parameter: Some("document".into()),
            result_renderer: operit_plugin_sdk::js_sdk::tool_display::ToolResultRenderer::Directory,
        };
        let markup = ConversationMarkupManager::formatToolResultForDisplay(&result, Some(&display));
        let parts = MessagePartCodec::parseAssistantMarkup(&markup).unwrap();
        let part = parts
            .iter()
            .find(|part| part.kind == operit_model::MessagePart::MessagePartKind::ToolResult)
            .expect(&markup);
        assert!(
            part.attributes.contains_key("display"),
            "{markup} {:?}",
            part.attributes
        );
        assert_eq!(
            serde_json::from_str::<ToolDisplayDeclaration>(&part.attributes["display"]).unwrap(),
            display
        );
        let data: serde_json::Value =
            serde_json::from_str(&part.attributes["result_data"]).unwrap();
        assert_eq!(data["__type"], "DirectoryListingData");
        assert_eq!(data["path"], "/remote/a&b");
        assert_eq!(data["entries"], serde_json::json!([]));
        assert!(!MessagePartCodec::assistantMarkup(&parts).contains("result_data="));
        assert!(!MessagePartCodec::assistantMarkup(&parts).contains("display="));
        assert!(
            !ConversationMarkupManager::formatToolResultForMessage(&result)
                .contains("result_data=")
        );
        let stored = serde_json::to_string(&parts).unwrap();
        let restored: Vec<operit_model::MessagePart::MessagePart> =
            serde_json::from_str(&stored).unwrap();
        assert_eq!(restored, parts);
    }

    #[test]
    fn plugin_owned_json_uses_its_declared_renderer_without_native_type_inference() {
        use operit_plugin_sdk::js_sdk::tool_display::{ToolDisplayDeclaration, ToolResultRenderer};
        let payload = serde_json::json!({"path":"/plugin-owned", "entries":[]});
        let result = ToolResult {
            toolName: "example:unrelated_name".into(),
            success: true,
            error: None,
            result: ToolResultData::JsonResultData(
                operit_plugin_sdk::js_sdk::results::JsonResultData {
                    value: payload.clone(),
                },
            ),
        };
        assert!(
            !ConversationMarkupManager::formatToolResultForDisplay(&result, None)
                .contains("result_data=")
        );
        let mut display = ToolDisplayDeclaration {
            label: std::collections::BTreeMap::from([("en".into(), "View".into())]),
            ..Default::default()
        };
        assert!(
            !ConversationMarkupManager::formatToolResultForDisplay(&result, Some(&display))
                .contains("result_data=")
        );
        display.result_renderer = ToolResultRenderer::Directory;
        let markup = ConversationMarkupManager::formatToolResultForDisplay(&result, Some(&display));
        let parts = operit_model::MessagePartCodec::MessagePartCodec::parseAssistantMarkup(&markup)
            .unwrap();
        let part = parts
            .iter()
            .find(|part| part.kind == operit_model::MessagePart::MessagePartKind::ToolResult)
            .unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&part.attributes["result_data"]).unwrap(),
            payload
        );
    }

    #[test]
    fn formats_runtime_tool_result_data_with_to_string() {
        let result = ToolResult {
            toolName: "execute_in_terminal_session".to_string(),
            success: true,
            result: ToolResultData::TerminalCommandResultData(TerminalCommandResultData {
                command: "Write-Output direct-package-ok".to_string(),
                output: "direct-package-ok\n".to_string(),
                exitCode: 0,
                sessionId: "session-1".to_string(),
                platform: "windows".to_string(),
                terminal: TerminalImplementation::Native,
                terminalType: TerminalType::Powershell,
                timedOut: false,
            }),
            error: None,
        };

        let formatted = ConversationMarkupManager::formatToolResultForMessage(&result);

        assert!(formatted.contains("Terminal Command Execution Result:"));
        assert!(formatted.contains("Command: Write-Output direct-package-ok"));
        assert!(formatted.contains("Session: session-1"));
        assert!(formatted.contains("Output:"));
        assert!(!formatted.contains(r#""__type":"TerminalCommandResultData""#));
    }

    #[test]
    fn formats_file_collection_tool_result_data_with_to_string() {
        let result = ToolResult {
            toolName: "list_files".to_string(),
            success: true,
            result: ToolResultData::DirectoryListingData(DirectoryListingData {
                path: "C:\\work".to_string(),
                entries: vec![FileEntry {
                    name: "notes.txt".to_string(),
                    isDirectory: false,
                    size: 42,
                    permissions: "rw-r--r--".to_string(),
                    lastModified: "2026-06-16T00:00:00Z".to_string(),
                }],
            }),
            error: None,
        };

        let formatted = ConversationMarkupManager::formatToolResultForMessage(&result);

        assert!(formatted.contains("Directory listing for C:\\work:"));
        assert!(formatted.contains("notes.txt"));
        assert!(!formatted.contains(r#""__type":"DirectoryListingData""#));
    }

    #[test]
    fn package_payload_keeps_nested_type_field_as_text() {
        let payload = r#"{"command":"Write-Output direct-package-ok","output":"direct-package-ok\n","exitCode":0,"sessionId":"super_admin_default_session","timedOut":false,"terminalEnvironment":{"__type":"TerminalInfoResultData","platform":"windows","terminal":"native","terminalType":"powershell","types":[]}}"#;
        let result = ToolResult {
            toolName: "super_admin:terminal".to_string(),
            success: true,
            result: ToolResultData::StringResultData(StringResultData {
                value: payload.to_string(),
            }),
            error: None,
        };

        let formatted = ConversationMarkupManager::formatToolResultForMessage(&result);

        assert!(formatted.contains(payload));
    }

    #[test]
    fn package_payload_keeps_top_level_type_field_as_text() {
        let payload = r#"{"__type":"PackageOwnedType","value":"plain package json"}"#;
        let result = ToolResult {
            toolName: "example_package:tool".to_string(),
            success: true,
            result: ToolResultData::StringResultData(StringResultData {
                value: payload.to_string(),
            }),
            error: None,
        };

        let formatted = ConversationMarkupManager::formatToolResultForMessage(&result);

        assert!(formatted.contains(payload));
    }

    #[test]
    fn package_proxy_payload_keeps_top_level_type_field_as_text() {
        let payload = r#"{"__type":"PackageOwnedType","value":"plain package json"}"#;
        let result = ToolResult {
            toolName: "package_proxy".to_string(),
            success: true,
            result: ToolResultData::StringResultData(StringResultData {
                value: payload.to_string(),
            }),
            error: None,
        };

        let formatted = ConversationMarkupManager::formatToolResultForMessage(&result);

        assert!(formatted.contains(payload));
    }

    /// Preserves every result when a batch exceeds the former shared limit.
    #[test]
    fn keeps_every_large_result_in_order() {
        let results = ["first_tool", "second_tool"].map(|name| ToolResult {
            toolName: name.to_string(),
            success: true,
            result: ToolResultData::StringResultData(StringResultData {
                value: "a".repeat(63_000),
            }),
            error: None,
        });
        let message = ConversationMarkupManager::buildToolResultMessage(&results);
        let blocks = operit_util::ChatMarkupRegex::ChatMarkupRegex::tool_result_blocks(&message);
        assert_eq!(blocks.len(), results.len());
        for (block, result) in blocks.iter().zip(&results) {
            assert_eq!(
                operit_util::ChatMarkupRegex::attr_value(&block.raw, "name"),
                Some(result.toolName.clone())
            );
            assert!(block.raw.chars().count() <= crate::tools::ToolExecutionLimits::ToolExecutionLimits::MAX_SINGLE_TOOL_RESULT_MESSAGE_CHARS);
        }
    }

    /// Uses one character unit for ASCII, CJK, emoji, wrapper names, and truncation markers.
    #[test]
    fn bounds_unicode_results_without_dropping_result_slots() {
        let limit = crate::tools::ToolExecutionLimits::ToolExecutionLimits::MAX_SINGLE_TOOL_RESULT_MESSAGE_CHARS;
        for (name, payload) in [
            ("grep_code", "a".repeat(364_096)),
            ("中文工具", "证".repeat(100_000)),
            ("emoji_tool", "🦀".repeat(100_000)),
        ] {
            let results = vec![
                ToolResult {
                    toolName: name.to_string(),
                    success: true,
                    result: ToolResultData::StringResultData(StringResultData { value: payload }),
                    error: None,
                },
                ToolResult {
                    toolName: "read_file_part".to_string(),
                    success: true,
                    result: ToolResultData::StringResultData(StringResultData {
                        value: "read-ok".to_string(),
                    }),
                    error: None,
                },
            ];
            let message = ConversationMarkupManager::buildToolResultMessage(&results);
            let blocks =
                operit_util::ChatMarkupRegex::ChatMarkupRegex::tool_result_blocks(&message);
            assert_eq!(blocks.len(), 2);
            assert_eq!(blocks[0].raw.chars().count(), limit);
            assert!(blocks[0].body.ends_with(super::TOOL_RESULT_TRUNCATION_SUFFIX));
            assert_eq!(blocks[1].body, "read-ok");
        }
    }

    /// Preserves the error status when a Unicode failure detail needs truncation.
    #[test]
    fn bounds_error_results_with_the_same_character_budget() {
        let result = ToolResult {
            toolName: "失败工具".to_string(),
            success: false,
            result: ToolResultData::StringResultData(StringResultData {
                value: "错误🦀".repeat(50_000),
            }),
            error: Some("execution failed".to_string()),
        };
        let message = ConversationMarkupManager::formatToolResultForMessage(&result);
        let blocks = operit_util::ChatMarkupRegex::ChatMarkupRegex::tool_result_blocks(&message);
        assert_eq!(blocks.len(), 1);
        assert_eq!(message.chars().count(), crate::tools::ToolExecutionLimits::ToolExecutionLimits::MAX_SINGLE_TOOL_RESULT_MESSAGE_CHARS);
        assert!(blocks[0]
            .body
            .starts_with("execution failed"));
        assert!(blocks[0].body.ends_with(super::TOOL_RESULT_TRUNCATION_SUFFIX));
    }

    /// Leaves the only truly empty batch empty instead of inventing a result.
    #[test]
    fn empty_batch_has_no_result_message() {
        assert_eq!(ConversationMarkupManager::buildToolResultMessage(&[]), "");
    }

    /// Includes XML and marker lengths without truncating payloads already exactly at the budget.
    #[test]
    fn truncation_respects_exact_payload_boundaries() {
        let result = |value: String| ToolResult {
            toolName: "grep_code".to_string(),
            success: true,
            result: ToolResultData::StringResultData(StringResultData { value }),
            error: None,
        };
        let empty = ConversationMarkupManager::formatToolResultForMessage(&result(String::new()));
        let limit = crate::tools::ToolExecutionLimits::ToolExecutionLimits::MAX_SINGLE_TOOL_RESULT_MESSAGE_CHARS;
        let payload_limit = limit - empty.chars().count();
        for size in [0, payload_limit - 1, payload_limit, payload_limit + 1] {
            let message =
                ConversationMarkupManager::formatToolResultForMessage(&result("x".repeat(size)));
            let blocks =
                operit_util::ChatMarkupRegex::ChatMarkupRegex::tool_result_blocks(&message);
            assert_eq!(blocks.len(), 1);
            assert!(message.chars().count() <= limit);
            if size <= payload_limit {
                assert_eq!(
                    blocks[0].body,
                    "x".repeat(size)
                );
            } else {
                assert!(blocks[0].body.ends_with(super::TOOL_RESULT_TRUNCATION_SUFFIX));
            }
        }
    }
}

#[cfg(test)]
mod nova_blob_projection_tests {
    use super::*;
    use operit_plugin_sdk::js_sdk::results::{StringResultData, ToolResultData};
    #[test]
    fn per_result_addresses_survive_later_batches_and_never_cross_associate() {
        let result = |name: &str| ToolResult { toolName:name.into(),success:true,error:None,
            result:ToolResultData::StringResultData(StringResultData {value:"界".repeat(6000)}) };
        let mut message = ConversationMarkupManager::formatToolResultForMessageWithBlobHash(&result("first"),Some(&"a".repeat(64)));
        message.push_str(&ConversationMarkupManager::formatToolResultForMessageWithBlobHash(&result("second"),Some(&"b".repeat(64))));
        message.push_str(&ConversationMarkupManager::formatToolResultForMessage(&result("unaddressed")));
        let projected = ConversationMarkupManager::projectToolResultMessageForSend(&message,Some(500)).unwrap();
        let blocks=ChatMarkupRegex::tool_result_blocks(&projected);
        assert_eq!(blocks.len(),3);
        assert!(blocks[0].body.contains(&"a".repeat(64))); assert!(!blocks[0].body.contains(&"b".repeat(64)));
        assert!(blocks[1].body.contains(&"b".repeat(64))); assert!(!blocks[1].body.contains(&"a".repeat(64)));
        assert_eq!(blocks[2].body,"界".repeat(6000));
        assert!(!projected.contains("blob_hash="));
    }
}
