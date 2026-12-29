use std::collections::BTreeMap;
use std::sync::Arc;
use base64::Engine;

use operit_host_api::RuntimeStorageHost;
use operit_plugin_sdk::javascript::{
    JsDeviceToolAction, JsDeviceToolCall, JsToolCallRequest, JsToolCallResult, JsToolCallResultData,
};
use operit_store::ChatOutputStore::ChatOutputStore;
use operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore;
use operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID;
use operit_util::ImagePoolManager::ImagePoolManager;
use operit_util::MediaLinkBuilder::MediaLinkBuilder;
use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::ConversationMarkupManager::ToolResult;
use crate::ToolExecutionManager::{
    PreparedToolInvocation, SharedToolExecutor, ToolAccessSpec, ToolBoundary, ToolCall, ToolEffect,
    ToolInvocationContext,
};
use crate::runtime_support::{CoreNodeReferenceMatch, formatCoreNodeReferenceCandidates};
use crate::tools::ToolResultDataClasses::{JsonResultData, ToolResultData, stringResultData};

pub const MOSS_BROWSER_TOOL_NAME: &str = "operate_moss_browser";
pub(crate) const MOSS_BROWSER_DEVICE_OPERATION: &str = "moss_browser_window";
pub const MAX_BROWSER_FRAME_BYTES: usize = 1024 * 1024;
const SCREENSHOT_LABEL: &str = "浏览器截图";

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MossBrowserCommand {
    List,
    Run {
        #[serde(default)]
        window_id: Option<String>,
        steps: Vec<MossBrowserStep>,
        capture: Option<MossBrowserCapture>,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MossBrowserCapture {
    Inspect,
    Deliver,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum MossBrowserStep {
    Open,
    Click { x: f64, y: f64 },
    Type { text: String },
    Navigate { url: String },
    Key { key: MossBrowserKey },
    Snapshot,
    Wait { ms: u32 },
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MossBrowserKey {
    Enter,
    Tab,
    Escape,
    Backspace,
    AddressBar,
    SelectAll,
}

impl MossBrowserCommand {
    pub fn validate(&self) -> Result<(), String> {
        let Self::Run {
            window_id,
            steps,
            capture,
        } = self else {
            return Ok(());
        };
        if let Some(window_id) = window_id {
            if window_id.is_empty()
                || window_id.len() > 128
                || window_id.starts_with("display:")
                || window_id.chars().any(|c| c.is_whitespace() || c.is_control())
            {
                return Err("Select a Chrome or Chromium window ID from the browser list".into());
            }
        }
        if steps.len() > 16 || (steps.is_empty() && capture.is_none()) {
            return Err("Provide up to 16 browser steps or request a screenshot".into());
        }
        let mut wait_ms = 0u64;
        for step in steps {
            match step {
                MossBrowserStep::Click { x, y }
                    if !(0.0..1.0).contains(x) || !(0.0..1.0).contains(y) =>
                {
                    return Err("Click coordinates must be fractions in the range [0, 1)".into());
                }
                MossBrowserStep::Type { text } if text.is_empty() || text.len() > 4096 => {
                    return Err("Browser text must contain between 1 and 4096 bytes".into());
                }
                MossBrowserStep::Navigate { url }
                    if url.len() > 2048
                        || !(url.starts_with("http://") || url.starts_with("https://"))
                        || url.chars().any(|c| c.is_whitespace() || c.is_control()) =>
                {
                    return Err("Choose an HTTP(S) page.".into());
                }
                MossBrowserStep::Snapshot => {}
                MossBrowserStep::Wait { ms } => wait_ms += u64::from(*ms),
                _ => {}
            }
        }
        if wait_ms > 5000 {
            return Err("The total browser wait must be at most 5000 milliseconds".into());
        }
        Ok(())
    }

    pub fn capture(&self) -> Option<MossBrowserCapture> {
        match self {
            Self::List => None,
            Self::Run { capture, .. } => *capture,
        }
    }
}

pub struct MossBrowserTool;

pub fn supports_browser(platform: &str) -> bool {
    ["windows", "linux"].iter().any(|name| platform.eq_ignore_ascii_case(name))
}

impl SharedToolExecutor for MossBrowserTool {
    fn prepare<'a>(
        &'a self,
        request: &'a ToolCall,
        context: &'a ToolInvocationContext,
        check_access: bool,
    ) -> Result<PreparedToolInvocation<'a>, String> {
        let chat_id = context
            .turnSnapshot()
            .and_then(|turn| turn.callerChatId.as_deref());
        if !check_access || chat_id != Some(MOSS_CHAT_ID) {
            return Err("Use the browser tool from the Moss conversation".into());
        }
        if context.host().runtimeSupport().moss_disabled_tools()?.contains(&MOSS_BROWSER_TOOL_NAME) {
            return Err("请在 MOSS 扩展中开启浏览器操作。".into());
        }
        if request.parameters.len() != 2 {
            return Err("Provide node_id and command".into());
        }
        let node = request
            .parameters
            .get("node_id")
            .and_then(Value::as_str)
            .filter(|node| !node.trim().is_empty())
            .ok_or("Specify the browser device in node_id")?;
        let command = request
            .parameters
            .get("command")
            .and_then(Value::as_str)
            .ok_or("Provide the browser command as JSON text")?;
        if command.len() > 32 * 1024 {
            return Err("The browser command exceeds 32 KiB".into());
        }
        let command: MossBrowserCommand = serde_json::from_str(command)
            .map_err(|error| format!("Invalid browser command: {error}"))?;
        command.validate()?;
        let effect = match &command {
            MossBrowserCommand::Run { steps, .. } if !steps.is_empty() => ToolEffect::WRITE,
            _ => ToolEffect::READ,
        };
        Ok(PreparedToolInvocation {
            access: Some(ToolAccessSpec {
                effect,
                boundary: ToolBoundary::None,
            }),
            invoke: Box::pin(async move {
                let (success, result, error) = match execute(context, node, command).await {
                    Ok(result) => (true, result, None),
                    Err(error) => (false, stringResultData(""), Some(error)),
                };
                vec![ToolResult {
                    toolName: request.name.clone(),
                    success,
                    result,
                    error,
                }]
            }),
        })
    }
}

async fn execute(
    context: &ToolInvocationContext,
    reference: &str,
    command: MossBrowserCommand,
) -> Result<ToolResultData, String> {
    let support = context.host().runtimeSupport();
    let state = support.moss_routes()?;
    let navigation = matches!(&command, MossBrowserCommand::Run { window_id: None, steps, .. }
        if matches!(steps.first(), Some(MossBrowserStep::Navigate { .. })));
    let selected;
    let reference = if reference.trim() == "auto" {
        if !navigation { return Err("Specify the exact device for an existing page.".into()); }
        selected = support.moss_browser_node(&state)?;
        selected.as_str()
    } else {
        reference.trim()
    };
    let node = match state.resolveNodeReference(reference) {
        CoreNodeReferenceMatch::Resolved(node) if node.reachable => node,
        CoreNodeReferenceMatch::Resolved(_) => {
            return Err("The browser device is offline".into());
        }
        CoreNodeReferenceMatch::Unknown => {
            return Err("Unknown browser device. Call list_core_nodes".into());
        }
        CoreNodeReferenceMatch::Ambiguous(nodes) => {
            return Err(format!(
                "Choose a browser device: {}",
                formatCoreNodeReferenceCandidates(&nodes)
            ));
        }
    };
    if !supports_browser(&node.platform) {
        return Err("Moss browser automation requires a Windows or Linux device".into());
    }
    let capture = command.capture();
    let output = match capture {
        Some(MossBrowserCapture::Deliver) => Some(screenshot_output(context)?),
        _ => None,
    };
    let request = JsToolCallRequest {
        tool_type: "default".into(),
        tool_name: MOSS_BROWSER_DEVICE_OPERATION.into(),
        parameters: BTreeMap::from([(
            "command".into(),
            serde_json::to_value(command).map_err(|error| error.to_string())?,
        )]),
        device: Some(JsDeviceToolCall {
            node_id: node.nodeId.clone(),
            invocation_id: Uuid::new_v4().to_string(),
            action: JsDeviceToolAction::Execute,
            timeout_ms: 45_000,
        }),
    };
    let started = operit_host_api::TimeUtils::currentTimeMillis();
    let reply = support.executeDeviceTool(request).await;
    let result = browser_result(reply, capture, output, &node.nodeId, navigation).await;
    if navigation {
        support.record_moss_browser(&node.nodeId, result.is_ok(),
            operit_host_api::TimeUtils::currentTimeMillis().saturating_sub(started));
    }
    result
}

pub(super) fn device_reply(
    data: JsToolCallResultData,
    capture: Option<MossBrowserCapture>,
    accepts_browser_frame: bool,
) -> Result<JsToolCallResultData, String> {
    match data {
        JsToolCallResultData::Value(frame) if capture.is_some() && !accepts_browser_frame => {
            let jpeg = frame["jpeg"].as_str().ok_or("Chrome did not return a screenshot")?;
            let bytes = decode_frame(jpeg)?;
            frame_size(&bytes)?;
            Ok(JsToolCallResultData::Binary(bytes))
        }
        data => Ok(data),
    }
}

async fn browser_result(
    reply: JsToolCallResult,
    capture: Option<MossBrowserCapture>,
    output: Option<(Arc<dyn RuntimeStorageHost>, String)>,
    node_id: &str,
    navigation: bool,
) -> Result<ToolResultData, String> {
    if !reply.success {
        return Err(reply
            .error
            .unwrap_or_else(|| "The browser device did not complete the operation".into()));
    }
    let mut tab = None;
    let reply = match reply.data {
        JsToolCallResultData::Value(mut value) if capture.is_some() => {
            let encoded = value["jpeg"].as_str().ok_or("Chrome did not return a screenshot")?;
            let bytes = decode_frame(encoded)?;
            value.as_object_mut().ok_or("Missing browser metadata")?.remove("jpeg");
            tab = browser_tab(&value, node_id);
            JsToolCallResultData::Binary(bytes)
        }
        data => data,
    };
    match (capture, reply) {
        (None, JsToolCallResultData::Value(mut value)) => {
            if navigation || value.get("windowId").is_some() {
                if !value.is_object() { value = json!({"result": value}); }
                value["nodeId"] = json!(node_id);
            }
            Ok(ToolResultData::JsonResultData(JsonResultData { value }))
        }
        (Some(mode), JsToolCallResultData::Binary(bytes)) => {
            frame_size(&bytes)?;
            match mode {
                MossBrowserCapture::Inspect => {
                    let tab = tab.ok_or("Chrome screenshot did not include its original tab ID")?;
                    let id = ImagePoolManager::add_image_bytes(&bytes, Some("image/jpeg"), None);
                    if id == "error" {
                        return Err("Could not attach the browser frame for model inspection".into());
                    }
                    let model = stringResultData(format!(
                        "Browser tab: {}\n{}", tab, MediaLinkBuilder::image(&id),
                    ));
                    Ok(ToolResultData::presented(
                        ToolResultData::JsonResultData(JsonResultData { value: tab }),
                        model,
                    ))
                }
                MossBrowserCapture::Deliver => {
                    let (storage, directory) = output.ok_or("Missing Moss screenshot output")?;
                    let filename = format!("moss-browser-{}.jpg", Uuid::new_v4().simple());
                    let storage_path = ChatOutputStore::storagePath(&directory)?;
                    RuntimeFileSyncStore::new(storage, RUNTIME_SYNC_DIR_PATH)
                        .writeBytes(&format!("{storage_path}/{filename}"), &bytes).await?;
                    Ok(ToolResultData::JsonResultData(JsonResultData {
                        value: json!({
                            "screenshot": format!("{directory}/{filename}"),
                            "nodeId": node_id,
                            "browser":tab,
                            "publishedWithAnswer": true,
                        }),
                    }))
                }
            }
        }
        _ => Err("The browser returned an image for a command that did not request a screenshot.".into()),
    }
}

pub fn decode_frame(encoded: &str) -> Result<Vec<u8>, String> {
    if encoded.len() > MAX_BROWSER_FRAME_BYTES.div_ceil(3) * 4 {
        return Err("The browser screenshot exceeds 1 MiB".into());
    }
    base64::engine::general_purpose::STANDARD.decode(encoded).map_err(|e| e.to_string())
}

pub fn frame_size(bytes: &[u8]) -> Result<(u32, u32), String> {
    if bytes.len() > MAX_BROWSER_FRAME_BYTES || image::guess_format(bytes).ok() != Some(image::ImageFormat::Jpeg) {
        return Err("The browser device returned an invalid or oversized JPEG".into());
    }
    let size = image::ImageReader::with_format(std::io::Cursor::new(bytes), image::ImageFormat::Jpeg)
        .into_dimensions().map_err(|error| format!("Invalid browser JPEG: {error}"))?;
    if !(1..=1280).contains(&size.0) || !(1..=4096).contains(&size.1) {
        return Err("The browser device returned oversized screenshot dimensions".into());
    }
    Ok(size)
}

fn browser_tab(value: &Value, node: &str) -> Option<Value> {
    let id = value.get("windowId")?.as_str()?;
    if id.is_empty() || id.len() > 128 || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
        return None;
    }
    let title: String = value["title"].as_str().unwrap_or_default().chars().take(100).collect();
    Some(json!({"nodeId":node, "windowId":id, "title":title}))
}

/// Persist only the target identity and delivered asset. Tool arguments stay private.
pub fn browser_card(part: &operit_model::MessagePart::MessagePart) -> Option<Value> {
    if part.kind != operit_model::MessagePart::MessagePartKind::ToolResult
        || part.toolName.as_deref() != Some(MOSS_BROWSER_TOOL_NAME)
        || part.attributes.get("status")?.as_str() != "success" { return None; }
    let value: Value = serde_json::from_str(&part.content).ok()?;
    let node = value["nodeId"].as_str()?;
    if value["publishedWithAnswer"] == true {
        let path = value["screenshot"].as_str().filter(|p| valid_screenshot_path(p))?;
        let mut tab = browser_tab(&value["browser"], node)?;
        tab["screenshot"] = json!(path);
        return Some(tab);
    }
    browser_tab(&value, node)
}

fn screenshot_output(
    context: &ToolInvocationContext,
) -> Result<(Arc<dyn RuntimeStorageHost>, String), String> {
    let storage = context
        .host()
        .getContext()
        .runtimeStorageHost
        .ok_or("Moss screenshot output requires runtime storage")?;
    context
        .host()
        .runtimeSupport()
        .chatHistoryManager()?
        .ensureOutputDirectory(MOSS_CHAT_ID)
        .map_err(|error| error.to_string())?;
    let directory = ChatOutputStore::new(storage.clone())
        .prepare(MOSS_CHAT_ID)?
        .ok_or("The Moss conversation has no output directory")?;
    if !valid_screenshot_directory(&directory) {
        return Err("The Moss conversation's output directory cannot be embedded as a screenshot".into());
    }
    Ok((storage, directory))
}

pub fn published_screenshot(result: &ToolResult) -> Option<&str> {
    if !result.success || result.toolName != MOSS_BROWSER_TOOL_NAME {
        return None;
    }
    let ToolResultData::JsonResultData(data) = &result.result else {
        return None;
    };
    let path = data.value.get("screenshot")?.as_str()?;
    valid_screenshot_path(path).then_some(path)
}

pub fn screenshot_markdown(path: &str) -> String {
    format!("![{SCREENSHOT_LABEL}]({path})")
}

pub fn is_screenshot_markdown(line: &str) -> bool {
    line.strip_prefix("![")
        .and_then(|line| line.strip_prefix(SCREENSHOT_LABEL))
        .and_then(|line| line.strip_prefix("]("))
        .and_then(|path| path.strip_suffix(')'))
        .is_some_and(valid_screenshot_path)
}

fn valid_screenshot_path(path: &str) -> bool {
    let Some((directory, filename)) = path.rsplit_once('/') else {
        return false;
    };
    valid_screenshot_directory(directory)
        && filename
            .strip_prefix("moss-browser-")
            .and_then(|name| name.strip_suffix(".jpg"))
            .is_some_and(|id| id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

fn valid_screenshot_directory(directory: &str) -> bool {
    ChatOutputStore::storagePath(directory).is_ok()
        && !directory
            .chars()
            .any(|ch| ch.is_control() || ch.is_whitespace() || "()<>".contains(ch))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn captures_preserve_the_requested_wire_format_and_exact_jpeg() {
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode(&[42, 100, 120], 1, 1, image::ExtendedColorType::Rgb8).unwrap();
        let frame = json!({
            "windowId":"abcd", "title":"Page",
            "jpeg":base64::engine::general_purpose::STANDARD.encode(&bytes)
        });
        for mode in [MossBrowserCapture::Inspect, MossBrowserCapture::Deliver] {
            let original = device_reply(JsToolCallResultData::Value(frame.clone()), Some(mode), false).unwrap();
            assert!(matches!(original, JsToolCallResultData::Binary(data) if data == bytes));
            let current = device_reply(JsToolCallResultData::Value(frame.clone()), Some(mode), true).unwrap();
            assert!(matches!(current, JsToolCallResultData::Value(data) if data == frame));
        }
        let snapshot = json!({"windowId":"abcd","last":"text"});
        assert!(matches!(device_reply(JsToolCallResultData::Value(snapshot.clone()), None, false),
            Ok(JsToolCallResultData::Value(value)) if value == snapshot));
        assert!(device_reply(JsToolCallResultData::Value(json!({"jpeg":"!"})),
            Some(MossBrowserCapture::Deliver), false).is_err());
    }

    #[tokio::test]
    async fn inspected_screenshot_retains_the_exact_tab_in_the_result_part() {
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode(&[42, 100, 120], 1, 1, image::ExtendedColorType::Rgb8).unwrap();
        let result = browser_result(JsToolCallResult {
            success: true, error: None,
            data: JsToolCallResultData::Value(json!({
                "windowId":"original-tab", "title":"Same title",
                "jpeg":base64::engine::general_purpose::STANDARD.encode(bytes),
            })),
        }, Some(MossBrowserCapture::Inspect), None, "desk", true).await.unwrap();
        let receipt = ToolResult { toolName: MOSS_BROWSER_TOOL_NAME.into(), success: true,
            error: None, result };
        let part = crate::ConversationMarkupManager::ConversationMarkupManager::toolResultPart(
            "capture".into(), &receipt, &receipt, None);
        assert_eq!(browser_card(&part), Some(json!({
            "nodeId":"desk", "windowId":"original-tab", "title":"Same title",
        })));
        assert!(part.attributes["model_content"].contains("original-tab"));
        assert!(!part.content.contains("jpeg"));
    }

    #[test]
    fn browser_batches_reject_invalid_targets_bounds_and_excess_wait() {
        for command in [
            r#"{"kind":"run","window_id":"display:1","steps":[],"capture":"deliver"}"#,
            r#"{"kind":"run","window_id":"42","steps":[{"kind":"click","x":1,"y":0.5}]}"#,
            r#"{"kind":"run","window_id":"42","steps":[{"kind":"wait","ms":3000},{"kind":"wait","ms":2001}]}"#,
        ] {
            let command: MossBrowserCommand = serde_json::from_str(command).unwrap();
            assert!(command.validate().is_err());
        }
        let valid: MossBrowserCommand = serde_json::from_str(
            r#"{"kind":"run","window_id":"x11:42","steps":[{"kind":"click","x":0.75,"y":0.5},{"kind":"type","text":"Operit"}],"capture":"deliver"}"#,
        ).unwrap();
        assert!(valid.validate().is_ok());
        let navigate: MossBrowserCommand = serde_json::from_str(
            r#"{"kind":"run","window_id":null,"steps":[{"kind":"navigate","url":"https://github.com/login"}],"capture":"inspect"}"#,
        ).unwrap();
        assert!(navigate.validate().is_ok());
    }

    #[test]
    fn receipt_exposes_only_the_page_handle_and_the_verified_capture() {
        use operit_model::MessagePart::MessagePart;
        let path = "/operitapp/outputs/demo/moss-browser-0123456789abcdef0123456789abcdef.jpg";
        let part = MessagePart::toolResult("p".into(), 0, None, MOSS_BROWSER_TOOL_NAME.into(), "success".into(),
            json!({"browser":{"windowId":"shared-123","title":"Report","other":"private"},
                "screenshot":path,"nodeId":"desktop","publishedWithAnswer":true}).to_string());
        assert_eq!(browser_card(&part), Some(json!({
            "nodeId":"desktop","windowId":"shared-123","title":"Report","screenshot":path
        })));
        assert!(browser_tab(&json!({"windowId":"display:1"}), "desktop").is_none());
        assert!(frame_size(b"not a screenshot").is_err());
    }

    #[test]
    fn only_generated_output_paths_are_eligible_for_screenshot_publication() {
        let path = "/operitapp/outputs/2026-12-15_12-00-00-000/moss-browser-0123456789abcdef0123456789abcdef.jpg";
        assert!(is_screenshot_markdown(&screenshot_markdown(path)));
        assert!(!is_screenshot_markdown(&screenshot_markdown("/operitapp/workspaces/example.jpg")));
        assert!(!is_screenshot_markdown(&screenshot_markdown("/operitapp/outputs/demo/../example.jpg")));
    }
}
