//! Accessibility tools shared by every host, without platform dispatch.
use operit_host_api::UiAutomation::{UiAction, UiAutomationHost, UiNode, UiScope};
use operit_tools::tools::ToolResultDataClasses::{
    JsonResultData, SimplifiedUINode, ToolResultData, UIActionResultData, UIPageResultData,
};
use operit_tools::ConversationMarkupManager::ToolResult;
use operit_tools::ToolExecutionManager::{
    AITool, ToolAccessSpec, ToolBoundary, ToolEffect, AsyncToolExecutor, ToolInvocationContext, ToolInvocationFuture, ToolValidationResult,
};
use serde_json::{Map, Value};
use operit_plugin_sdk::js_sdk::ui::UIErrorCode;
use std::sync::Arc;

/// Executes all UI operations against the owning host's accessibility provider.
pub struct UiToolExecutor {
    pub host: Option<Arc<dyn UiAutomationHost>>,
}

impl UiToolExecutor {
    /// Validates arguments and dispatches a snapshot or input command.
    async fn execute(&self, tool: &AITool) -> Result<ToolResultData, String> {
        // Releasing the last chat is idempotent even on a capture-only host.
        if self.host.is_none() && tool.name == "focus_window" && tool.parameters.len() == 1
            && tool.parameters[0].name == "close_windows" && tool.parameters[0].value == "true" {
            return Ok(ToolResultData::UIActionResultData(UIActionResultData {
                effect_verified: false,
                action_type: tool.name.clone(), action_description: "No window selected".into(),
                coordinates: None, element_id: None,
            }));
        }
        let host = self
            .host
            .as_ref()
            .ok_or("UI_UNSUPPORTED: This host does not support whole-device UI automation")?;
        if tool
            .parameters
            .iter()
            .any(|parameter| parameter.name == "display")
        {
            return Err("This UI interface addresses the active surface; explicit display selection is not supported".into());
        }
        if tool.name == "capture_ui_frame" {
            let mut include_image = None;
            let mut window = None;
            for param in &tool.parameters {
                match param.name.as_str() {
                    "window_id" if window.is_none() && !param.value.trim().is_empty() => window = Some(param.value.as_str()),
                    "include_image" if include_image.is_none() => include_image = Some(param.value.parse::<bool>().map_err(|e| e.to_string())?),
                    _ => return Err(format!("Invalid frame argument: {}", param.name)),
                }
            }
            let include_image = include_image.ok_or("include_image is required")?;
            let frame = host.capture_surface(window, if include_image { 896 } else { 256 }, 80)
                .await.map_err(|error| host_failure(&tool.name, error))?;
            return frame_result(frame, include_image).map_err(|reason| format!("UI_CAPTURE_FAILED: {reason}"));
        }
        if tool.name == "list_windows" {
            if !tool.parameters.is_empty() {
                return Err("list_windows accepts no parameters".into());
            }
            let inventory = host.window_inventory().await.map_err(|error| host_failure(&tool.name, error))?;
            return Ok(ToolResultData::JsonResultData(JsonResultData {
                value: serde_json::json!(inventory),
            }));
        }
        if tool.name == "get_page_info" {
            if tool.parameters.len() > 1 || tool.parameters.iter().any(|p| p.name != "window_id" || p.value.trim().is_empty()) {
                return Err("get_page_info accepts only an optional nonempty window_id".into());
            }
            let window_id = tool.parameters.first().map(|p| p.value.as_str());
            let page = host.get_page_info(window_id).await.map_err(|error| host_failure(&tool.name, error))?;
            let ui_elements = plugin_node(page.ui_elements);
            let summary = ui_elements.toTreeString(None);
            let data = UIPageResultData {
                window_id: page.window_id,
                summary,
                package_name: page.package_name,
                activity_name: page.activity_name,
                ui_elements,
                truncated: page.truncated,
                scope: match page.scope {
                    UiScope::Desktop => "desktop",
                    UiScope::Window => "window",
                }
                .into(),
            };
            return Ok(ToolResultData::UIPageResultData(data));
        }
        let mut parameters = Map::new();
        for parameter in &tool.parameters {
            if parameters.contains_key(&parameter.name) {
                return Err(format!("Duplicate UI argument: {}", parameter.name));
            }
            parameters.insert(
                parameter.name.clone(),
                Value::String(parameter.value.clone()),
            );
        }
        let mut operation = tool.name.as_str();
        let target = if operation == "focus_window" { None } else {
            parameters.remove("window_id").map(|value| text(&value).trim().to_owned())
        };
        if target.as_deref() == Some("") { return Err("window_id must not be empty".into()); }
        let allowed = match operation {
            "focus_window" => &["window_id", "close_windows"][..],
            "tap" | "long_press" => &["x", "y"][..],
            "scroll" => &["direction", "x", "y"][..],
            "swipe" => &["start_x", "start_y", "end_x", "end_y", "duration"][..],
            "set_input_text" => &["text", "resource_id"][..],
            "press_key" => &["key_code"][..],
            "click_element" => &[],
            _ => return Err(format!("Unknown UI operation: {operation}")),
        };
        if operation != "click_element" {
            for key in parameters.keys() {
                if !allowed.contains(&key.as_str()) {
                    return Err(format!("Unexpected {operation} parameter: {key}"));
                }
            }
        }
        if operation == "click_element" {
            let criteria = click_criteria(&parameters)?;
            let page = host.get_page_info(target.as_deref()).await.map_err(|error| host_failure(&tool.name, error))?;
            let mut matches = Vec::new();
            collect_matches(&page.ui_elements, &criteria, &mut matches)?;
            let index = criteria
                .get("index")
                .map(parse_index)
                .transpose()?
                .unwrap_or(0);
            let node = matches
                .get(index)
                .ok_or("UI_TARGET_NOT_FOUND: No accessible element matches the requested selector and index")?;
            let (x, y) = click_position(node).map_err(|reason| format!(
                "UI_INPUT_REJECTED: {reason}; target={:?}, bounds={:?}",
                criteria, node.bounds
            ))?;
            parameters =
                Map::from_iter([("x".into(), Value::from(x)), ("y".into(), Value::from(y))]);
            operation = "tap";
        }
        if operation == "scroll" && parameters.contains_key("x") != parameters.contains_key("y") {
            return Err("Provide both scroll coordinates or neither".into());
        }
        for key in match operation {
            "scroll" if parameters.contains_key("x") => &["x", "y"][..],
            "tap" | "long_press" => &["x", "y"][..],
            "swipe" => &["start_x", "start_y", "end_x", "end_y"][..],
            _ => &[],
        } {
            let number = text(
                parameters
                    .get(*key)
                    .ok_or_else(|| format!("{key} is required"))?,
            )
            .parse::<f64>()
            .map_err(|_| format!("UI_INVALID_COORDINATES: Invalid coordinate: {key}"))?;
            if !number.is_finite() || number < i32::MIN as f64 || number > i32::MAX as f64 {
                return Err(format!("UI_INVALID_COORDINATES: Coordinate out of range: {key}"));
            }
            parameters.insert((*key).into(), Value::from(number));
        }
        if operation == "swipe" {
            let duration = parameters
                .get("duration")
                .map(|v| text(v).parse::<u64>())
                .transpose()
                .map_err(|_| "duration must be an integer in milliseconds")?
                .unwrap_or(300);
            if !(1..=60_000).contains(&duration) {
                return Err("duration must be between 1 and 60000 ms".into());
            }
            parameters.insert("duration".into(), Value::from(duration));
        }
        if operation == "set_input_text" && !parameters.contains_key("text") {
            return Err("text is required".into());
        }
        if operation == "press_key" && !parameters.contains_key("key_code") {
            return Err("keyCode is required".into());
        }
        if operation == "focus_window" && parameters.get("window_id").is_some_and(|value| text(value).trim().is_empty()) {
            return Err("window_id must not be empty; omit it to return to the main screen".into());
        }
        if operation == "focus_window" {
            if let Some(value) = parameters.get("close_windows") {
                let close = text(value).parse::<bool>().map_err(|_| "close_windows must be boolean")?;
                if close && parameters.contains_key("window_id") {
                    return Err("close_windows requires clearing selection; omit window_id".into());
                }
                parameters.insert("close_windows".into(), Value::Bool(close));
            }
        }
        let coordinates = parameters
            .get("x")
            .and_then(Value::as_f64)
            .zip(parameters.get("y").and_then(Value::as_f64));
        let action: UiAction = serde_json::from_value(serde_json::json!({
            "operation": operation, "parameters": parameters,
        }))
        .map_err(|error| format!("Invalid UI action: {error}"))?;
        host.perform_action_on(target.as_deref(), &action).await
            .map_err(|error| host_failure(&tool.name, error))?;
        Ok(ToolResultData::UIActionResultData(UIActionResultData {
            effect_verified: false,
            action_type: tool.name.clone(),
            action_description: if operation == "focus_window" {
                "Window selection updated".into()
            } else {
                format!("{} dispatched, application effect unverified", tool.name)
            },
            coordinates,
            element_id: None,
        }))
    }
}

/// Moves a host node into its public plugin representation without a JSON round trip.
fn plugin_node(node: UiNode) -> SimplifiedUINode {
    SimplifiedUINode {
        class_name: node.class_name,
        text: node.text,
        content_desc: node.content_desc,
        resource_id: node.resource_id,
        bounds: node.bounds,
        is_clickable: node.is_clickable,
        properties: node.properties,
        children: node.children.into_iter().map(plugin_node).collect(),
    }
}

/// Samples native frames locally and registers only images that the planner will consume.
fn frame_result(frame: operit_host_api::UiAutomation::UiSurfaceFrame, include_image: bool) -> Result<ToolResultData, String> {
    use operit_util::{ImagePoolManager::ImagePoolManager, MediaLinkBuilder::MediaLinkBuilder};
    let image = image::load_from_memory(&frame.bytes).map_err(|error| error.to_string())?;
    if (image.width(), image.height()) != (frame.width, frame.height) || frame.source_width == 0 || frame.source_height == 0 {
        return Err("Invalid surface frame dimensions".into());
    }
    let luma = image.thumbnail_exact(32, 24).into_luma8().into_raw();
    let mut result = operit_plugin_sdk::js_sdk::ui::UIFrame {
        width: image.width(), height: image.height(), sourceWidth: frame.source_width, sourceHeight: frame.source_height,
        luma, imageLink: None,
    };
    if include_image {
        drop(image);
        let (id, width, height) = ImagePoolManager::add_surface_frame_with_size(&frame)?;
        result.width = width;
        result.height = height;
        result.imageLink = Some(MediaLinkBuilder::image(&id));
    }
    let value = serde_json::to_value(result).map_err(|e| e.to_string())?;
    Ok(ToolResultData::JsonResultData(JsonResultData { value }))
}

impl AsyncToolExecutor for UiToolExecutor {
    /// Performs semantic validation before any input is sent to the host.
    fn validateParameters(&self, _tool: &AITool) -> ToolValidationResult {
        ToolValidationResult {
            valid: true,
            errorMessage: String::new(),
        }
    }
    /// Marks inspection as read access and every input action as write access.
    fn accessSpec(&self, tool: &AITool) -> Result<ToolAccessSpec, String> {
        Ok(ToolAccessSpec {
            effect: if matches!(tool.name.as_str(), "get_page_info" | "list_windows" | "capture_ui_frame") {
                ToolEffect::READ
            } else {
                ToolEffect::WRITE
            },
            boundary: ToolBoundary::None,
        })
    }
    /// Returns a typed result or an explicit provider error through the ordinary pipeline.
    fn invokeAndStreamAsync<'a>(&'a self, tool: &'a AITool, _: &'a ToolInvocationContext) -> ToolInvocationFuture<'a> {
        Box::pin(async move { vec![match self.execute(tool).await {
            Ok(result) => ToolResult {
                toolName: tool.name.clone(),
                success: true,
                result,
                error: None,
            },
            Err(error) => ui_failure(&tool.name, error),
        }] })
    }
}

/// Only consume explicit protocol tags at the start of a provider diagnostic. Never
/// search application names, selectors, user text or OS messages for keywords.
fn tagged_code(message: &str) -> Option<UIErrorCode> {
    let (code, _) = message.split_once(": ")?;
    serde_json::from_value(Value::String(code.to_owned())).ok()
}

pub(super) fn host_failure(operation: &str, error: operit_host_api::HostError) -> String {
    use operit_host_api::HostErrorKind;
    let mut diagnostic = error.message.as_str();
    // Android's owner transport nests Java exceptions inside a Flutter PlatformException.
    for prefix in ["PlatformException(OWNER_SYSTEM_OPERATION_ERROR, ", "ui_automation failed: ",
        "Failed to start Windows application: ",
        "start_app failed: ", "list_installed_apps failed: ", "capture_screenshot failed: "] {
        diagnostic = diagnostic.strip_prefix(prefix).unwrap_or(diagnostic);
    }
    while let Some(rest) = diagnostic.strip_prefix("java.lang.IllegalStateException: ")
        .or_else(|| diagnostic.strip_prefix("java.lang.IllegalArgumentException: ")) {
        diagnostic = rest;
    }
    if tagged_code(diagnostic).is_some() { return diagnostic.to_owned(); }
    let code = match error.kind {
        HostErrorKind::Timeout => "UI_TIMEOUT",
        HostErrorKind::PermissionDenied => "UI_PERMISSION_DENIED",
        _ if diagnostic.starts_with("java.lang.SecurityException: ") => "UI_PERMISSION_DENIED",
        _ => match operation {
            "list_installed_apps" => "UI_APP_LIST_FAILED",
            "start_app" => "UI_LAUNCH_FAILED",
            "capture_screenshot" | "capture_ui_frame" => "UI_CAPTURE_FAILED",
            "get_page_info" | "list_windows" => "UI_READ_FAILED",
            "focus_window" => "UI_SELECTION_FAILED",
            "tap" | "click_element" | "swipe" | "long_press" | "press_key" | "scroll" | "set_input_text" => "UI_INPUT_FAILED",
            _ => "UI_INTERNAL_ERROR",
        },
    };
    format!("{code}: {}", error.message)
}

/// Untagged errors here are argument checks made before any provider call.
pub(super) fn ui_failure(operation: &str, message: String) -> ToolResult {
    let code = tagged_code(&message).unwrap_or(UIErrorCode::InvalidArgument);
    let retryable = matches!(operation, "get_page_info" | "list_windows" | "capture_screenshot" | "capture_ui_frame" | "list_installed_apps")
        && matches!(code, UIErrorCode::UiNotReady | UIErrorCode::UiTimeout);
    ToolResult {
        toolName: operation.to_owned(), success: false,
        result: ToolResultData::JsonResultData(JsonResultData {
            value: serde_json::json!({"code":code,"message":message,"retryable":retryable}),
        }),
        error: Some(message),
    }
}

/// Reads a scalar without guessing whether a string contains serialized data.
fn text(value: &Value) -> String {
    match value {
        Value::String(value) => value.clone(),
        value => value.to_string(),
    }
}

/// Parses a nonnegative match index without truncating fractional input.
fn parse_index(value: &Value) -> Result<usize, String> {
    text(value)
        .parse()
        .map_err(|_| "index must be a nonnegative integer".into())
}

/// Normalizes the documented click overloads into one exact selector object.
fn click_criteria(parameters: &Map<String, Value>) -> Result<Map<String, Value>, String> {
    let mut criteria = parameters.clone();
    if let Some(param1) = criteria.remove("param1") {
        let first = text(&param1);
        let second = criteria.remove("param2");
        let third = criteria.remove("param3");
        match first.as_str() {
            "resourceId" | "className" | "bounds" => {
                criteria.insert(first, second.ok_or("Typed selector requires a value")?);
                if let Some(index) = third {
                    criteria.insert("index".into(), index);
                }
            }
            _ => {
                let key = if first.starts_with('[') {
                    bounds_center(&first)?;
                    "bounds"
                } else {
                    "resourceId"
                };
                criteria.insert(key.into(), Value::String(first));
                if let Some(index) = second {
                    criteria.insert("index".into(), index);
                }
            }
        }
    }
    if ![
        "resourceId",
        "className",
        "text",
        "contentDesc",
        "bounds",
        "isClickable",
    ]
    .iter()
    .any(|key| criteria.contains_key(*key))
    {
        return Err("An element selector is required".into());
    }
    for key in criteria.keys() {
        if ![
            "resourceId",
            "className",
            "text",
            "contentDesc",
            "bounds",
            "isClickable",
            "partialMatch",
            "index",
        ]
        .contains(&key.as_str())
        {
            return Err(format!("Unknown element selector: {key}"));
        }
    }
    Ok(criteria)
}

/// Collects matches in stable tree order with explicit exact or partial string matching.
fn collect_matches<'a>(
    node: &'a UiNode,
    criteria: &Map<String, Value>,
    output: &mut Vec<&'a UiNode>,
) -> Result<(), String> {
    let partial = criteria
        .get("partialMatch")
        .map(|v| text(v).parse::<bool>())
        .transpose()
        .map_err(|_| "partialMatch must be boolean")?
        .unwrap_or(false);
    let mut matched = true;
    for (key, expected) in criteria {
        let actual = match key.as_str() {
            "className" => node.class_name.as_deref(),
            "text" => node.text.as_deref(),
            "contentDesc" => node.content_desc.as_deref(),
            "resourceId" => node.resource_id.as_deref(),
            "bounds" => node.bounds.as_deref(),
            "isClickable" => {
                matched &= node.is_clickable
                    == text(expected)
                        .parse::<bool>()
                        .map_err(|_| "isClickable must be boolean")?;
                continue;
            }
            "index" | "partialMatch" => continue,
            _ => return Err(format!("Unknown selector: {key}")),
        };
        let expected = text(expected);
        matched &= actual.is_some_and(|actual| {
            if partial && key != "bounds" {
                actual.contains(&expected)
            } else {
                actual == expected
            }
        });
    }
    if matched {
        output.push(node);
    }
    for child in &node.children {
        collect_matches(child, criteria, output)?;
    }
    Ok(())
}

/// Rejects unavailable native elements before resolving their input coordinates.
fn click_position(node: &UiNode) -> Result<(f64, f64), String> {
    if node.properties.get("isVisible").and_then(Value::as_bool) == Some(false)
        || node.properties.get("isOffscreen").and_then(Value::as_bool) == Some(true)
    {
        return Err("Selected element is not visible; scroll it into view and read a fresh tree".into());
    }
    if node.properties.get("isEnabled").and_then(Value::as_bool) == Some(false) {
        return Err("Selected element is disabled".into());
    }
    bounds_center(node.bounds.as_deref().ok_or("Selected element has no bounds")?)
}

/// Parses canonical bounds and rejects inverted, empty or one-pixel clipped rectangles.
fn bounds_center(bounds: &str) -> Result<(f64, f64), String> {
    let pattern = regex::Regex::new(r"^\[(-?\d+),(-?\d+)\]\[(-?\d+),(-?\d+)\]$")
        .expect("static bounds regex");
    let captures = pattern
        .captures(bounds)
        .ok_or("Invalid bounds; expected [x1,y1][x2,y2]")?;
    let values = (1..=4)
        .map(|index| {
            captures[index]
                .parse::<i32>()
                .map_err(|_| "Bounds coordinate out of range".to_string())
        })
        .collect::<Result<Vec<_>, _>>()?;
    if values[2] <= values[0] || values[3] <= values[1] {
        return Err("Element has empty or inverted bounds".into());
    }
    if i64::from(values[2]) - i64::from(values[0]) <= 1 || i64::from(values[3]) - i64::from(values[1]) <= 1 {
        return Err("Selected element has only a clipped edge visible; scroll it into view and read a fresh tree".into());
    }
    Ok((
        (values[0] as f64 + values[2] as f64) / 2.0,
        (values[1] as f64 + values[3] as f64) / 2.0,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_host_api::{
        HostResult,
        UiAutomation::{UiPage, UiScope},
    };
    use operit_tools::ToolExecutionManager::ToolParameter;
    use std::sync::Mutex;

    struct FakeHost {
        actions: Mutex<Vec<(String, Value)>>,
    }

    /// Sample-only captures preserve source coordinates and never produce a model link.
    #[test]
    fn sampled_frame_preserves_input_scale() {
        let image = image::GrayImage::from_pixel(64, 48, image::Luma([80]));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let frame = operit_host_api::UiAutomation::UiSurfaceFrame {
            bytes: bytes.into_inner(), width: 64, height: 48, source_width: 128, source_height: 96,
        };
        let ToolResultData::JsonResultData(result) = frame_result(frame, false).unwrap() else { panic!("Expected frame") };
        assert_eq!(result.value["width"], 64);
        assert_eq!(result.value["sourceWidth"], 128);
        assert_eq!(result.value["luma"], serde_json::json!(vec![80; 32 * 24]));
        assert!(result.value["imageLink"].is_null());
    }
    #[operit_host_api::async_trait]
    impl UiAutomationHost for FakeHost {
        /// Rejects screenshots in tests that exercise only tree and input operations.
        async fn capture_screenshot(&self) -> HostResult<Vec<u8>> {
            Err(operit_host_api::HostError::new("Unexpected screenshot"))
        }
        /// Supplies a stable native window identity for discovery tests.
        async fn list_windows(&self) -> HostResult<Vec<operit_host_api::UiAutomation::UiWindow>> {
            Ok(vec![operit_host_api::UiAutomation::UiWindow {
                window_id: "editor:1".into(), title: "editor".into(), package_name: "test".into(),
                bounds: Some("[0,0][400,400]".into()), input_bounds: None, is_active: true, is_focused: true, is_minimized: false,
            }])
        }
        /// Supplies a real nested canonical snapshot to the common executor.
        async fn get_page_info(&self, window_id: Option<&str>) -> HostResult<UiPage> {
            if window_id.is_some_and(|id| id != "editor:1") {
                return Err(operit_host_api::HostError::new("Window no longer exists"));
            }
            let node = |text: &str, bounds: &str| UiNode {
                class_name: Some("Button".into()),
                text: Some(text.into()),
                content_desc: None,
                resource_id: Some("save".into()),
                bounds: Some(bounds.into()),
                is_clickable: true,
                properties: std::collections::BTreeMap::from([("role".into(), Value::String("button".into()))]),
                children: vec![],
            };
            let mut root = node("Window", "[0,0][400,400]");
            root.children = vec![
                node("Save", "[10,20][30,40]"),
                node("Save copy", "[-20,40][0,60]"),
            ];
            Ok(UiPage {
                window_id: "editor:1".into(),
                package_name: "test".into(),
                activity_name: "editor".into(),
                ui_elements: root,
                scope: UiScope::Desktop,
                truncated: false,
            })
        }
        /// Records input without touching the user's desktop.
        async fn perform_action(&self, action: &UiAction) -> HostResult<()> {
            self.perform_action_on(None, action).await
        }
        async fn perform_action_on(&self, target: Option<&str>, action: &UiAction) -> HostResult<()> {
            let mut envelope = serde_json::to_value(action).unwrap();
            if let Some(id) = target { envelope["parameters"]["window_id"] = id.into(); }
            self.actions.lock().unwrap().push((
                envelope["operation"].as_str().unwrap().into(),
                envelope["parameters"].clone(),
            ));
            Ok(())
        }
    }

    /// Builds a legacy invocation exactly as the ordinary tool pipeline does.
    fn call(name: &str, parameters: &[(&str, &str)]) -> AITool {
        AITool {
            name: name.into(),
            parameters: parameters
                .iter()
                .map(|(name, value)| ToolParameter {
                    name: (*name).into(),
                    value: (*value).into(),
                })
                .collect(),
        }
    }

    #[test]
    fn ui_failure_codes_ignore_dynamic_text_and_inputs_never_retry() {
        for (tool, reason, code, retryable) in [
            ("get_page_info", "PlatformException(OWNER_SYSTEM_OPERATION_ERROR, ui_automation failed: java.lang.IllegalStateException: UI_NOT_READY: no tree, null, null)", "UI_NOT_READY", true),
            ("get_page_info", "UI_NOT_READY: No drawable frame", "UI_NOT_READY", true),
            ("tap", "UI_TIMEOUT: input timed out", "UI_TIMEOUT", false),
            ("click_element", "UI_INPUT_REJECTED: target=Permission", "UI_INPUT_REJECTED", false),
            ("start_app", "UI_APP_DISABLED: com.example.permission", "UI_APP_DISABLED", false),
            ("start_app", "com.example.permission.timeout", "UI_LAUNCH_FAILED", false),
            ("press_key", "UI_UNSUPPORTED_KEY: Permission", "UI_UNSUPPORTED_KEY", false),
        ] {
            let message = host_failure(tool, operit_host_api::HostError::new(reason));
            let result = ui_failure(tool, message.clone());
            assert!(!result.success);
            assert_eq!(result.result.toBusinessValue(), serde_json::json!({"code":code,"message":message,"retryable":retryable}));
        }
    }

    #[tokio::test]
    async fn unavailable_system_provider_is_an_explicit_error() {
        let executor = UiToolExecutor { host: None };
        assert!(executor.execute(&call("focus_window", &[("close_windows", "true")])).await.is_ok());
        for name in [
            "list_windows",
            "focus_window",
            "get_page_info",
            "tap",
            "long_press",
            "scroll",
            "swipe",
            "click_element",
            "set_input_text",
            "press_key",
        ] {
            assert_eq!(
                executor.execute(&call(name, &[])).await.err().as_deref(),
                Some("UI_UNSUPPORTED: This host does not support whole-device UI automation"),
            );
        }
    }

    /// Verifies scope metadata and recursive fields survive the host-to-plugin conversion.
    #[tokio::test]
    async fn snapshot_keeps_scope_and_hierarchy() {
        let host = Arc::new(FakeHost {
            actions: Mutex::new(vec![]),
        });
        let executor = UiToolExecutor { host: Some(host) };
        let ToolResultData::UIPageResultData(page) =
            executor.execute(&call("get_page_info", &[])).await.unwrap()
        else {
            panic!("page result")
        };
        assert_eq!(page.scope, "desktop");
        assert!(!page.truncated);
        assert_eq!(page.ui_elements.children.len(), 2);
        assert_eq!(page.ui_elements.children[0].text.as_deref(), Some("Save"));
        assert_eq!(page.ui_elements.children[0].properties["role"], "button");
        assert_eq!(page.window_id, "editor:1");
    }

    #[tokio::test]
    async fn explicit_input_keeps_its_target_without_a_focus_action() {
        let host = Arc::new(FakeHost { actions: Mutex::new(vec![]) });
        let executor = UiToolExecutor { host: Some(host.clone()) };
        executor.execute(&call("tap", &[("window_id","a"),("x","1"),("y","2")])).await.unwrap();
        executor.execute(&call("click_element", &[("window_id","editor:1"),("text","Save")])).await.unwrap();
        assert!(executor.execute(&call("click_element", &[("window_id","gone"),("text","Save")])).await.is_err());
        let actions = host.actions.lock().unwrap();
        assert_eq!(actions.len(), 2);
        assert_eq!(actions[0].1["window_id"], "a");
        assert_eq!(actions[1].1["window_id"], "editor:1");
        assert!(actions.iter().all(|(op, _)| op == "tap"));
    }

    /// Keeps discovery read-only, forwards focus and rejects stale explicit targets.
    #[tokio::test]
    async fn windows_are_discoverable_focusable_and_explicitly_addressable() {
        let host = Arc::new(FakeHost { actions: Mutex::new(vec![]) });
        let executor = UiToolExecutor { host: Some(host.clone()) };
        let ToolResultData::JsonResultData(list) = executor.execute(&call("list_windows", &[])).await.unwrap() else {
            panic!("window list")
        };
        assert_eq!(list.value["windows"][0]["windowId"], "editor:1");
        assert_eq!(executor.accessSpec(&call("list_windows", &[])).unwrap().effect, ToolEffect::READ);
        executor.execute(&call("focus_window", &[("window_id", "editor:1")])).await.unwrap();
        assert_eq!(host.actions.lock().unwrap()[0], ("focus_window".into(), serde_json::json!({"window_id": "editor:1"})));
        assert!(executor.execute(&call("get_page_info", &[("window_id", "editor:1")])).await.is_ok());
        assert!(executor.execute(&call("get_page_info", &[("window_id", "closed")])).await.is_err());
        assert!(executor.execute(&call("focus_window", &[("window_id", "")])).await.is_err());
        assert!(executor.execute(&call("get_page_info", &[("window_id", "")])).await.is_err());
        assert!(executor.execute(&call("list_windows", &[("window_id", "editor:1")])).await.is_err());
        executor.execute(&call("focus_window", &[])).await.unwrap();
        assert_eq!(host.actions.lock().unwrap().last().unwrap(), &("focus_window".into(), serde_json::json!({})));
        executor.execute(&call("focus_window", &[("close_windows", "true")])).await.unwrap();
        assert_eq!(host.actions.lock().unwrap().last().unwrap(), &("focus_window".into(), serde_json::json!({"close_windows": true})));
        assert!(executor.execute(&call("focus_window", &[("window_id", "editor:1"), ("close_windows", "true")])).await.is_err());
        assert!(executor.execute(&call("focus_window", &[("close_windows", "invalid")])).await.is_err());
    }

    /// Exercises exact selection, partial matching, indexes and negative monitor coordinates.
    #[tokio::test]
    async fn click_selects_the_requested_match() {
        let host = Arc::new(FakeHost {
            actions: Mutex::new(vec![]),
        });
        let executor = UiToolExecutor {
            host: Some(host.clone()),
        };
        executor
            .execute(&call("click_element", &[("text", "Save")])).await
            .unwrap();
        executor
            .execute(&call(
                "click_element",
                &[("text", "Save"), ("partialMatch", "true"), ("index", "1")],
            )).await
            .unwrap();
        let actions = host.actions.lock().unwrap();
        assert_eq!(
            actions[0],
            ("tap".into(), serde_json::json!({"x":20.0,"y":30.0}))
        );
        assert_eq!(
            actions[1],
            ("tap".into(), serde_json::json!({"x":-10.0,"y":50.0}))
        );
    }

    #[tokio::test]
    async fn scroll_is_a_distinct_action_with_an_optional_point() {
        let host = Arc::new(FakeHost { actions: Mutex::new(vec![]) });
        let executor = UiToolExecutor { host: Some(host.clone()) };
        executor.execute(&call("scroll", &[("direction","down")])).await.unwrap();
        executor.execute(&call("scroll", &[("direction","left"),("x","20"),("y","30")])).await.unwrap();
        for params in [vec![], vec![("direction","next")], vec![("direction","up"),("x","3")],
                       vec![("direction","right"),("x","NaN"),("y","0")]] {
            assert!(executor.execute(&call("scroll", &params)).await.is_err());
        }
        assert_eq!(*host.actions.lock().unwrap(), vec![
            ("scroll".into(), serde_json::json!({"direction":"down"})),
            ("scroll".into(), serde_json::json!({"direction":"left","x":20.0,"y":30.0})),
        ]);
    }

    /// Invalid input and unsupported display targets must never dispatch an action.
    #[tokio::test]
    async fn invalid_actions_do_not_reach_the_provider() {
        let host = Arc::new(FakeHost {
            actions: Mutex::new(vec![]),
        });
        let executor = UiToolExecutor {
            host: Some(host.clone()),
        };
        for tool in [
            call("tap", &[("x", "NaN"), ("y", "2")]),
            call("click_element", &[("text", "missing")]),
            call("click_element", &[("resourceId", "save"), ("index", "0.5")]),
            call("tap", &[("x", "1"), ("y", "2"), ("display", "7")]),
        ] {
            assert!(executor.execute(&tool).await.is_err());
        }
        assert!(host.actions.lock().unwrap().is_empty());
    }

    /// Rejects a one-pixel viewport remnant instead of tapping a clipped scrolling item.
    #[test]
    fn clipped_edges_are_not_click_targets() {
        assert!(bounds_center("[252,1907][419,1908]").unwrap_err().contains("scroll"));
        assert!(bounds_center("[10,20][11,50]").is_err());
        assert_eq!(bounds_center("[-20,40][0,60]").unwrap(), (-10.0, 50.0));
    }

    /// Uses native visibility and enabled flags without discarding nodes from inspection.
    #[test]
    fn unavailable_nodes_are_not_click_targets() {
        let mut node: UiNode = serde_json::from_value(serde_json::json!({
            "bounds": "[10,20][30,40]", "isClickable": true, "children": [],
        })).unwrap();
        assert_eq!(click_position(&node).unwrap(), (20.0, 30.0));
        for (key, value) in [("isVisible", false), ("isEnabled", false), ("isOffscreen", true)] {
            node.properties.clear();
            node.properties.insert(key.into(), Value::Bool(value));
            assert!(click_position(&node).is_err(), "{key}");
        }
    }

    /// Empty input remains a valid request to clear the selected text field.
    #[tokio::test]
    async fn text_can_be_cleared() {
        let host = Arc::new(FakeHost {
            actions: Mutex::new(vec![]),
        });
        let executor = UiToolExecutor {
            host: Some(host.clone()),
        };
        executor
            .execute(&call("set_input_text", &[("text", "")])).await
            .unwrap();
        assert_eq!(host.actions.lock().unwrap()[0].1["text"], "");
    }
}
