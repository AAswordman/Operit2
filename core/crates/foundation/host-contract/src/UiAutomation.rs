//! Platform-neutral accessibility snapshots and input commands.
use crate::HostResult;
use serde::{Deserialize, Serialize};

/// Decodes complete native trees without imposing serde_json's generic 128-level limit.
pub fn decode_ui_json<T: serde::de::DeserializeOwned>(bytes: &[u8]) -> HostResult<T> {
    let mut deserializer = serde_json::Deserializer::from_slice(bytes);
    deserializer.disable_recursion_limit();
    let value = T::deserialize(&mut deserializer)
        .map_err(|error| crate::HostError::new(format!("Invalid UI response: {error}")))?;
    deserializer.end().map_err(|error| crate::HostError::new(error.to_string()))?;
    Ok(value)
}

/// Identifies a system accessibility snapshot of the active device surface.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UiScope {
    Desktop,
    Window,
}

/// Preserves the plugin node wire format across accessibility backends.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UiNode {
    pub class_name: Option<String>,
    pub text: Option<String>,
    pub content_desc: Option<String>,
    pub resource_id: Option<String>,
    pub bounds: Option<String>,
    pub is_clickable: bool,
    #[serde(default)]
    pub properties: std::collections::BTreeMap<String, serde_json::Value>,
    pub children: Vec<UiNode>,
}

/// Identifies one native window without depending on its title or list position.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UiWindow {
    pub window_id: String,
    pub title: String,
    pub package_name: String,
    pub bounds: Option<String>,
    /// Window-local input rectangle displayed inside the preview bounds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input_bounds: Option<String>,
    pub is_active: bool,
    pub is_focused: bool,
    pub is_minimized: bool,
}

/// Keeps virtual display state and windows from the same host observation.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiWindowInventory {
    pub windows: Vec<UiWindow>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub virtual_display: Option<String>,
}

/// Identifies one attached display in its native capture coordinate space.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UiDisplay {
    pub display_id: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub is_primary: bool,
}

/// Captures one bounded snapshot without embedding platform transport details.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UiPage {
    pub window_id: String,
    pub package_name: String,
    pub activity_name: String,
    pub ui_elements: UiNode,
    pub scope: UiScope,
    pub truncated: bool,
}

/// Direction in which the viewport moves, independent of gesture polarity.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum ScrollDirection { Up, Down, Left, Right }

/// Describes one validated input action without string-based platform dispatch.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(
    tag = "operation",
    content = "parameters",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum UiAction {
    FocusWindow {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        window_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        close_windows: Option<bool>,
    },
    Tap {
        x: f64,
        y: f64,
    },
    LongPress {
        x: f64,
        y: f64,
    },
    Scroll {
        direction: ScrollDirection,
        #[serde(skip_serializing_if = "Option::is_none")]
        x: Option<f64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        y: Option<f64>,
    },
    Swipe {
        start_x: f64,
        start_y: f64,
        end_x: f64,
        end_y: f64,
        duration: u64,
    },
    SetInputText {
        text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        resource_id: Option<String>,
    },
    PressKey {
        key_code: String,
    },
}

/// Owns accessibility collection and input within the platform boundary.
#[crate::async_trait]
pub trait UiAutomationHost: Send + Sync {
    /// Lists displays independently of application windows; explicit targets use display:<display_id>.
    async fn list_displays(&self) -> HostResult<Vec<UiDisplay>> {
        Err(crate::HostError::new("This host does not provide display discovery"))
    }
    /// Opens native video for a window or display:<native ID>, or the primary screen when absent.
    async fn open_surface_video(&self, _window_id: Option<&str>, _config: &UiVideoConfig) -> HostResult<UiVideoSession> {
        Err(crate::HostError::new("This host does not provide hardware device video"))
    }
    /// Starts unsolicited output on a dedicated Host worker; a false sink result ends delivery.
    async fn start_surface_video(&self, _session_id: &str, _sink: UiVideoSink) -> HostResult<()> {
        Err(crate::HostError::new("This host does not provide hardware device video"))
    }
    /// Updates encoder controls independently of output delivery and receiver credits.
    async fn update_surface_video(&self, _session_id: &str, _feedback: &UiVideoFeedback) -> HostResult<()> {
        Err(crate::HostError::new("This host does not provide hardware device video"))
    }
    /// Stops capture and encoding and releases the session's native surfaces.
    async fn close_surface_video(&self, _session_id: &str) -> HostResult<()> {
        Err(crate::HostError::new("This host does not provide hardware device video"))
    }
    /// Enumerates native windows, including windows outside Operit.
    async fn list_windows(&self) -> HostResult<Vec<UiWindow>>;
    /// Native window providers without hosted displays report their window list alone.
    async fn window_inventory(&self) -> HostResult<UiWindowInventory> {
        Ok(UiWindowInventory { windows: self.list_windows().await?, virtual_display: None })
    }
    /// Lists only windows this capture backend can expose as explicit remote surface targets.
    async fn list_surface_windows(&self) -> HostResult<Vec<UiWindow>> {
        self.list_windows().await
    }
    /// Reads the complete native subtree of the selected or active window.
    async fn get_page_info(&self, window_id: Option<&str>) -> HostResult<UiPage>;
    /// Captures the selected window, or the desktop when selection is cleared, as PNG bytes.
    async fn capture_screenshot(&self) -> HostResult<Vec<u8>>;
    /// Executes one validated input operation using the platform provider.
    async fn perform_action(&self, action: &UiAction) -> HostResult<()>;
    /// An explicit target must never fall back to a mutable selection.
    async fn perform_action_on(&self, window_id: Option<&str>, action: &UiAction) -> HostResult<()> {
        if window_id.is_some() { return Err(crate::HostError::new("UI_UNSUPPORTED: Window-local input unavailable")); }
        self.perform_action(action).await
    }
    async fn capture_screenshot_on(&self, window_id: Option<&str>) -> HostResult<Vec<u8>> {
        if window_id.is_some() { return Err(crate::HostError::new("UI_UNSUPPORTED: Window capture unavailable")); }
        self.capture_screenshot().await
    }
    fn supports_window_targeting(&self) -> bool { false }
    /// Captures an explicit window/display or the primary screen independently of automation selection.
    async fn capture_surface(&self, _window_id: Option<&str>, _max_width: u32, _quality: u8) -> HostResult<UiSurfaceFrame> {
        Err(crate::HostError::new("This host does not provide remote device surfaces"))
    }
    /// Delivers input relative to an explicit window/display or the primary screen without changing selection.
    async fn interact_surface(&self, _control_id: &str, _window_id: Option<&str>, _inputs: &[UiSurfaceInput]) -> HostResult<()> {
        Err(crate::HostError::new("This host does not provide remote device input"))
    }
    /// Acquires exclusive manual control so automation cannot interleave physical input.
    async fn begin_surface_control(&self) -> HostResult<String> {
        Err(crate::HostError::new("This host does not provide manual device control"))
    }
    /// Releases manual control and every key/button held by its input channel.
    async fn end_surface_control(&self, _control_id: &str) -> HostResult<()> {
        Err(crate::HostError::new("This host does not provide manual device control"))
    }
    /// Reports native capture and input limits without viewer-side platform detection.
    async fn surface_capabilities(&self) -> HostResult<UiSurfaceCapabilities> {
        Err(crate::HostError::new("This host does not provide remote device surfaces"))
    }
}

/// Configures a native encoder without prescribing its platform implementation.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiVideoConfig {
    pub max_width: u32,
    pub fps: u32,
    pub bitrate_kbps: u32,
}

/// Reports the actual encoder and geometry selected by the native capture owner.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiVideoSession {
    pub session_id: String,
    pub codec: String,
    pub encoder: String,
    pub cursor_mode: String,
    pub width: u32,
    pub height: u32,
    pub source_width: u32,
    pub source_height: u32,
}

/// Carries receiver progress and a user-selected operating budget to the native encoder.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiVideoFeedback {
    pub acknowledged_sequence: u64,
    pub request_key_frame: bool,
    pub discard_pending: bool,
    /// Stops raw conversion and encoder submission while downstream admission is full.
    pub paused: bool,
    pub fps: u32,
    pub bitrate_kbps: u32,
}

/// Retains encoded access-unit boundaries and timestamps across the existing binary Link.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiVideoPacket {
    pub data: Vec<u8>,
    pub pts_us: u64,
    pub sequence: u64,
    pub key_frame: bool,
}

/// Carries independent source cursor state in capture coordinates; pixels are straight RGBA.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiVideoCursor {
    pub revision: u64,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub hotspot_x: u32,
    pub hotspot_y: u32,
    pub visible: bool,
    pub rgba: Vec<u8>,
    /// White alpha pixels invert the destination after painting the color plane.
    pub invert: Vec<u8>,
}

/// Bounds native output instead of accumulating a frame event queue on the receiver.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiVideoBatch {
    pub cursor: Option<UiVideoCursor>,
    pub packets: Vec<UiVideoPacket>,
    pub source_width: u32,
    pub source_height: u32,
    pub epoch: u64,
    pub thermal_status: u32,
}

/// Delivers bounded native output outside the coordination executor and native encoder callbacks.
pub type UiVideoSink = std::sync::Arc<
    dyn Fn(HostResult<UiVideoBatch>) -> std::pin::Pin<Box<dyn std::future::Future<Output = bool> + Send>>
        + Send
        + Sync,
>;

/// Describes the actual native provider instead of inferring abilities from an OS label.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UiSurfaceCapabilities {
    pub max_fps: u32,
    pub physical_keyboard: bool,
    pub system_keys: Vec<String>,
    pub text_mode: String,
}

/// Encodes a frame together with its original, unscaled input coordinate space.
pub struct UiSurfaceFrame {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub source_width: u32,
    pub source_height: u32,
}

/// Uses physical USB HID usages for keys and source-local coordinates for pointers.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum UiSurfaceInput {
    Pointer { x: f64, y: f64, phase: String, button: u8 },
    Key { usage: u32, down: bool },
    Scroll { x: f64, y: f64, dx: f64, dy: f64 },
    Text { text: String },
    Action { action: UiAction },
    Release,
}

/// Validates frame metadata and decodes only the explicitly negotiated JPEG format.
pub fn decode_surface_frame(value: &serde_json::Value) -> HostResult<UiSurfaceFrame> {
    use base64::Engine;
    let dimension = |key: &str| -> HostResult<u32> {
        value[key].as_u64().filter(|v| *v > 0 && *v <= 32768)
            .map(|v| v as u32).ok_or_else(|| crate::HostError::new(format!("Invalid surface dimension: {key}")))
    };
    let encoded = value["jpegBase64"].as_str().ok_or_else(|| crate::HostError::new("Surface returned no JPEG"))?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded)
        .map_err(|e| crate::HostError::new(format!("Invalid surface JPEG: {e}")))?;
    if bytes.len() > 16 * 1024 * 1024 || !bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        return Err(crate::HostError::new("Surface returned an invalid or oversized JPEG"));
    }
    Ok(UiSurfaceFrame { bytes, width: dimension("width")?, height: dimension("height")?,
        source_width: dimension("sourceWidth")?, source_height: dimension("sourceHeight")? })
}

/// Adapts an application owner's UI transport without leaking it into runtime code.
pub struct OwnerUiAutomationHost {
    pub invoke: std::sync::Arc<
        dyn for<'a> Fn(&'a str, serde_json::Value) -> crate::HostOperationFuture<'a, serde_json::Value> + Send + Sync,
    >,
    pub start_video: std::sync::Arc<dyn Fn(String, UiVideoSink) -> HostResult<()> + Send + Sync>,
}

#[crate::async_trait]
impl UiAutomationHost for OwnerUiAutomationHost {
    /// Opens video in the application owner that holds the native capture authorization.
    async fn open_surface_video(&self, window_id: Option<&str>, config: &UiVideoConfig) -> HostResult<UiVideoSession> {
        serde_json::from_value((self.invoke)("open_surface_video", serde_json::json!({"target_window_id": window_id, "config": config})).await?)
            .map_err(|e| crate::HostError::new(e.to_string()))
    }
    /// Attaches continuous output through the application owner's native execution boundary.
    async fn start_surface_video(&self, session_id: &str, sink: UiVideoSink) -> HostResult<()> {
        (self.start_video)(session_id.to_owned(), sink)
    }
    /// Applies feedback without waiting for native output.
    async fn update_surface_video(&self, session_id: &str, feedback: &UiVideoFeedback) -> HostResult<()> {
        (self.invoke)("update_surface_video", serde_json::json!({"session_id": session_id, "feedback": feedback})).await.map(|_| ())
    }
    /// Releases the owner's capture session independently of the input lease.
    async fn close_surface_video(&self, session_id: &str) -> HostResult<()> {
        (self.invoke)("close_surface_video", serde_json::json!({"session_id": session_id})).await.map(|_| ())
    }
    /// Reads native limits from the same owner that captures and controls the surface.
    async fn surface_capabilities(&self) -> HostResult<UiSurfaceCapabilities> {
        serde_json::from_value((self.invoke)("surface_capabilities", serde_json::json!({})).await?)
            .map_err(|e| crate::HostError::new(e.to_string()))
    }
    /// Acquires the owner provider's manual control lease.
    async fn begin_surface_control(&self) -> HostResult<String> {
        (self.invoke)("begin_surface_control", serde_json::json!({})).await?["controlId"].as_str()
            .map(str::to_owned).ok_or_else(|| crate::HostError::new("Owner returned no manual control identity"))
    }
    /// Releases the owner provider's manual control lease and held input.
    async fn end_surface_control(&self, control_id: &str) -> HostResult<()> {
        (self.invoke)("end_surface_control", serde_json::json!({"control_id": control_id})).await.map(|_| ())
    }
    /// Requests an explicit owner surface without touching the owner's selected window.
    async fn capture_surface(&self, window_id: Option<&str>, max_width: u32, quality: u8) -> HostResult<UiSurfaceFrame> {
        decode_surface_frame(&(self.invoke)("capture_surface", serde_json::json!({
            "target_window_id": window_id, "max_width": max_width, "quality": quality,
        })).await?)
    }

    /// Uses the same native provider as automation with an explicit input target.
    async fn interact_surface(&self, control_id: &str, window_id: Option<&str>, inputs: &[UiSurfaceInput]) -> HostResult<()> {
        (self.invoke)("interact_surface", serde_json::json!({"control_id": control_id, "target_window_id": window_id, "inputs": inputs})).await.map(|_| ())
    }
    /// Decodes attached displays exposed by the application owner.
    async fn list_displays(&self) -> HostResult<Vec<UiDisplay>> {
        serde_json::from_value((self.invoke)("list_displays", serde_json::json!({})).await?["displays"].clone())
            .map_err(|error| crate::HostError::new(format!("Invalid display list: {error}")))
    }
    /// Decodes the native windows exposed by the application owner.
    async fn list_windows(&self) -> HostResult<Vec<UiWindow>> {
        Ok(self.window_inventory().await?.windows)
    }
    /// Reads the owner's display selection alongside the native window list.
    async fn window_inventory(&self) -> HostResult<UiWindowInventory> {
        let result = (self.invoke)("list_windows", serde_json::json!({})).await?;
        serde_json::from_value(result)
            .map_err(|error| crate::HostError::new(format!("Invalid UI window list: {error}")))
    }
    /// Decodes the canonical snapshot returned by the owner.
    async fn get_page_info(&self, window_id: Option<&str>) -> HostResult<UiPage> {
        let parameters = match window_id {
            Some(id) => serde_json::json!({"window_id": id}),
            None => serde_json::json!({}),
        };
        serde_json::from_value((self.invoke)("get_page_info", parameters).await?)
            .map_err(|error| crate::HostError::new(format!("Invalid UI snapshot: {error}")))
    }

    /// Decodes the same owner surface used for accessibility and input.
    async fn capture_screenshot(&self) -> HostResult<Vec<u8>> {
        self.capture_screenshot_on(None).await
    }
    fn supports_window_targeting(&self) -> bool { true }
    async fn capture_screenshot_on(&self, window_id: Option<&str>) -> HostResult<Vec<u8>> {
        let mut parameters = serde_json::json!({});
        if let Some(id) = window_id { parameters["window_id"] = id.into(); }
        decode_ui_screenshot(&(self.invoke)("capture_screenshot", parameters).await?)
    }

    /// Forwards input to the same owner that supplied the snapshot.
    async fn perform_action(&self, action: &UiAction) -> HostResult<()> {
        self.perform_action_on(None, action).await
    }
    async fn perform_action_on(&self, window_id: Option<&str>, action: &UiAction) -> HostResult<()> {
        let mut envelope = serde_json::to_value(action)
            .map_err(|error| crate::HostError::new(error.to_string()))?;
        if let Some(id) = window_id { envelope["parameters"]["window_id"] = id.into(); }
        let operation = envelope["operation"]
            .as_str()
            .expect("UiAction operation is a string");
        (self.invoke)(operation, envelope["parameters"].clone()).await.map(|_| ())
    }
}

/// Decodes a provider PNG without accepting an empty or unrelated file as a screenshot.
pub fn decode_ui_screenshot(value: &serde_json::Value) -> HostResult<Vec<u8>> {
    use base64::Engine;
    let encoded = value["pngBase64"].as_str()
        .ok_or_else(|| crate::HostError::new("UI provider returned no screenshot"))?;
    let bytes = base64::engine::general_purpose::STANDARD.decode(encoded)
        .map_err(|error| crate::HostError::new(format!("Invalid UI screenshot: {error}")))?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err(crate::HostError::new("UI provider did not return a PNG screenshot"));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    /// Deep native trees must survive decoding instead of failing at the generic JSON limit.
    #[test]
    fn complete_ui_json_keeps_deep_descendants() {
        let json = format!("{}\"last-descendant\"{}", "{\"children\":[".repeat(80), "]}".repeat(80));
        let mut value: serde_json::Value = super::decode_ui_json(json.as_bytes()).unwrap();
        for _ in 0..80 { value = value["children"][0].take(); }
        assert_eq!(value, "last-descendant");
    }
}
