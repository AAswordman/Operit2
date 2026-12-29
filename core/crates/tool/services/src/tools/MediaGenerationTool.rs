//! Media tools accept a prompt and an optional chat-local reference. Model
//! bindings and the explicit apply action belong to the user-facing editor.
use crate::tools::ToolResultDataClasses::{stringResultData, JsonResultData, ToolResultData};
use crate::ConversationMarkupManager::ToolResult;
use crate::ToolExecutionManager::{
    PreparedToolInvocation, SharedToolExecutor, ToolAccessSpec, ToolBoundary, ToolCall, ToolEffect,
    ToolInvocationContext,
};
use operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID;
use serde_json::Value;

pub const IMAGE: &str = "generate_image";
pub const VIDEO: &str = "generate_video";
pub const PREVIEW: &str = "preview_moss_avatar";
pub const NAMES: [&str; 3] = [IMAGE, VIDEO, PREVIEW];

pub struct GenerationRequest {
    pub chat: String,
    pub tool: String,
    pub prompt: String,
    pub reference: Option<String>,
    pub slot: Option<String>,
    pub animation: Option<String>,
}

pub struct MediaGenerationTool;

impl SharedToolExecutor for MediaGenerationTool {
    fn prepare<'a>(
        &'a self,
        request: &'a ToolCall,
        context: &'a ToolInvocationContext,
        check_access: bool,
    ) -> Result<PreparedToolInvocation<'a>, String> {
        let chat = context
            .turnSnapshot()
            .and_then(|turn| turn.callerChatId.as_deref())
            .filter(|chat| !chat.is_empty())
            .ok_or("Media tools require a chat")?;
        if !check_access
            || !NAMES.contains(&request.name.as_str())
            || crate::ToolExecutionManager::ToolExecutionManager::background_run().is_some()
        {
            return Err("Use media generation from an authorized chat".into());
        }
        if chat == MOSS_CHAT_ID && context.host().runtimeSupport().moss_disabled_tools()?.contains(&request.name.as_str()) {
            return Err("请在 MOSS 扩展中开启对话创作。".into());
        }
        let get = |key: &str| {
            request
                .parameters
                .get(key)
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        };
        let mut slot = get("avatar_action");
        let animation = get("animate");
        if let Some(format) = animation.as_deref() {
            if chat != MOSS_CHAT_ID || request.name != PREVIEW || !matches!(format, "gif" | "video") {
                return Err("Use preview_moss_avatar with animate=gif or video in MOSS.".into());
            }
            slot.get_or_insert_with(|| "idle".to_string());
        }
        let reference = get("reference");
        let prompt = get("prompt").unwrap_or_default();
        if (slot.is_some() || request.name == PREVIEW) && chat != MOSS_CHAT_ID {
            return Err("Open MOSS to preview an avatar".into());
        }
        if request.name == PREVIEW {
            if reference.is_none() || slot.is_none() {
                return Err("Avatar preview needs a reference and avatar_action".into());
            }
        } else if prompt.is_empty() {
            return Err("Describe the requested media in prompt".into());
        }
        let generation = GenerationRequest {
            chat: chat.into(),
            tool: request.name.clone(),
            prompt,
            reference,
            slot,
            animation,
        };
        Ok(PreparedToolInvocation {
            access: Some(ToolAccessSpec {
                effect: ToolEffect::WRITE,
                boundary: ToolBoundary::None,
            }),
            invoke: Box::pin(async move {
                let support = context.host().runtimeSupport();
                let (success, result, error) = match support.generate_chat_media(generation).await {
                    Ok(value) => (
                        true,
                        ToolResultData::JsonResultData(JsonResultData { value }),
                        None,
                    ),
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

pub fn valid_path(path: &str) -> bool {
    let Some((directory, name)) = path.rsplit_once('/') else {
        return false;
    };
    let Some((stem, ext)) = name.rsplit_once('.') else {
        return false;
    };
    operit_store::ChatOutputStore::ChatOutputStore::storagePath(directory).is_ok()
        && !directory
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || "()<>".contains(c))
        && stem
            .strip_prefix("generated-")
            .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()))
        && matches!(ext, "jpg" | "png" | "gif" | "webp" | "mp4" | "webm")
}

pub fn published(result: &ToolResult) -> Option<&str> {
    if !result.success || !NAMES.contains(&result.toolName.as_str()) {
        return None;
    }
    let ToolResultData::JsonResultData(data) = &result.result else {
        return None;
    };
    data.value["media"].as_str().filter(|path| valid_path(path))
}

pub fn markdown(path: &str) -> String {
    let label = if path.ends_with(".mp4") || path.ends_with(".webm") {
        "Video"
    } else {
        "Image"
    };
    format!("![{label}]({path})")
}
