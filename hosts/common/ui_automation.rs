//! Bounded subprocess transport for platform-owned accessibility providers.
use operit_host_api::UiAutomation::{UiAction, UiAutomationHost, UiPage, UiWindow, UiSurfaceFrame, UiSurfaceInput, decode_surface_frame, UiVideoConfig, UiVideoSession, UiVideoFeedback};
#[path = "device_video.rs"]
mod device_video;
use device_video::VideoWorker;
use operit_host_api::{HostError, HostResult};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use std::sync::Arc;
use tokio::sync::Mutex as AsyncMutex;

type ProviderCommand = Arc<dyn Fn() -> HostResult<Command> + Send + Sync>;

/// Keeps the native lifetime pipe together with its exact automation source.
struct NativeWindowPreview {
    child: Child,
    window_id: String,
    ready: bool,
    starting_stream: bool,
    responses: Option<std::sync::mpsc::Receiver<std::io::Result<String>>>,
    frames: Option<Arc<std::sync::Mutex<Option<PreviewFrames>>>>,
}

struct PreviewFrames {
    input: std::process::ChildStdin,
    replies: std::sync::mpsc::Receiver<std::io::Result<String>>,
}

impl PreviewFrames {
    fn read(port: &std::sync::Mutex<Option<Self>>, operation: &str, parameters: serde_json::Value) -> HostResult<serde_json::Value> {
        let mut guard = port.lock().map_err(|_| HostError::new("Preview pipe poisoned"))?;
        // Discard both ends on transport failure. A late frame must never
        // become the next request's response, even after cancellation.
        let mut pipe = guard.take().ok_or_else(|| HostError::new("Preview pipe closed"))?;
        let request = serde_json::json!({"operation":operation,"parameters":parameters});
        writeln!(pipe.input, "{request}").map_err(|e| HostError::new(e.to_string()))?;
        let line = pipe.replies.recv_timeout(Duration::from_secs(2)).map_err(|e| match e {
            std::sync::mpsc::RecvTimeoutError::Timeout => HostError::timeout("Preview frame timed out"),
            _ => HostError::new("Preview stream ended"),
        })?.map_err(|e| HostError::new(e.to_string()))?;
        let mut response: serde_json::Value = operit_host_api::UiAutomation::decode_ui_json(line.as_bytes())?;
        *guard = Some(pipe);
        if let Some(error) = response["error"].as_str() { return Err(HostError::new(error)); }
        response.get_mut("result").map(serde_json::Value::take).ok_or_else(|| HostError::new("Missing preview frame"))
    }
}

/// Reads bounded line replies on a dedicated thread so the owner can time out.
fn provider_lines(output: std::process::ChildStdout) -> std::sync::mpsc::Receiver<std::io::Result<String>> {
    let (send, responses) = std::sync::mpsc::sync_channel(1);
    std::thread::spawn(move || {
        let mut reader = BufReader::new(output);
        loop {
            let mut line = String::new();
            let result = (&mut reader).take(32 * 1024 * 1024).read_line(&mut line);
            match result {
                Ok(0) => break,
                Ok(_) if line.ends_with('\n') => { if send.send(Ok(line)).is_err() { break; } }
                Ok(_) => { let _ = send.send(Err(std::io::Error::other("Surface response exceeds limit"))); break; }
                Err(error) => { let _ = send.send(Err(error)); break; }
            }
        }
    });
    responses
}

/// Reuses initialized native capture/input libraries for the lifetime of the Host.
struct SurfaceWorker {
    child: Child,
    input: Option<std::process::ChildStdin>,
    responses: std::sync::mpsc::Receiver<std::io::Result<String>>,
    errors: Option<std::thread::JoinHandle<Vec<u8>>>,
}

impl SurfaceWorker {
    /// Collects the provider's exit status and bounded diagnostic output after its response pipe closes.
    fn stopped_error(&mut self) -> HostError {
        let _ = self.child.kill();
        let status = self.child.wait();
        let errors = self.errors.take().and_then(|reader| reader.join().ok()).unwrap_or_default();
        let diagnostic = String::from_utf8_lossy(&errors);
        HostError::new(format!("Surface provider exited ({status:?}): {}", diagnostic.trim()))
    }
}

impl Drop for SurfaceWorker {
    /// Stops a provider before its owning Host releases capture and pressed input state.
    fn drop(&mut self) {
        // EOF lets native input workers release held keys/buttons before exiting.
        drop(self.input.take());
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if matches!(self.child.try_wait(), Ok(Some(_))) { return; }
            if Instant::now() >= deadline { break; }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill(); let _ = self.child.wait();
    }
}

/// Owns the selected window, preview and accessibility process as a single ordered channel.
struct Automation {
    provider_command: ProviderCommand,
    preview_command: Option<(ProviderCommand, bool)>,
    selection: Option<String>,
    preview: Option<NativeWindowPreview>,
    worker: Option<SurfaceWorker>,
}

/// Read-only inventory must never retain the selection lock during native IO.
#[derive(Default)]
struct WindowInventory {
    worker: Option<SurfaceWorker>,
    scan: Option<(Instant, Vec<UiWindow>)>,
}

/// Runs accessibility, continuous capture and manual input on independent channels.
pub struct ScriptUiAutomationHost {
    automation: Arc<AsyncMutex<Automation>>,
    inventory: Arc<AsyncMutex<WindowInventory>>,
    capture_command: ProviderCommand,
    input_command: ProviderCommand,
    surface_capture: Arc<AsyncMutex<Option<SurfaceWorker>>>,
    surface_input: std::sync::Mutex<Option<SurfaceWorker>>,
    manual_control: std::sync::Mutex<Option<String>>,
    video_command: Option<Arc<dyn Fn(usize) -> HostResult<Command> + Send + Sync>>,
    video_slots: [Arc<AsyncMutex<()>>; 4],
    videos: std::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<std::sync::Mutex<VideoWorker>>>>,
}

impl ScriptUiAutomationHost {
    /// Creates a provider whose native assets are materialized by its owning host.
    pub fn from_command(command: ProviderCommand) -> Self {
        Self {
            capture_command: command.clone(),
            input_command: command.clone(),
            automation: Arc::new(AsyncMutex::new(Automation {
                provider_command: command,
                preview_command: None,
                selection: None,
                preview: None,
                worker: None,
            })),
            inventory: Arc::default(),
            surface_capture: Arc::new(AsyncMutex::new(None)),
            surface_input: std::sync::Mutex::new(None),
            manual_control: std::sync::Mutex::new(None),
            video_command: None,
            video_slots: std::array::from_fn(|_| Arc::new(AsyncMutex::new(()))),
            videos: std::sync::Mutex::new(std::collections::HashMap::new()),
        }
    }

    /// Assigns the owning platform's continuous capture/encoder helper.
    pub fn with_surface_video(mut self, command: Arc<dyn Fn(usize) -> HostResult<Command> + Send + Sync>) -> Self {
        self.video_command = Some(command);
        self
    }

    /// Selects the platform's native streaming capture process independently of input automation.
    pub fn with_surface_capture(mut self, command: ProviderCommand) -> Self {
        self.capture_command = command;
        self
    }

    /// Uses a native input worker independently of legacy accessibility scripting.
    pub fn with_surface_input(mut self, command: ProviderCommand) -> Self {
        self.input_command = command;
        self
    }

    /// Enables a native preview process whose stdin lifetime owns its capture resources.
    pub fn with_window_previews(mut self, command: ProviderCommand) -> Self {
        Arc::get_mut(&mut self.automation).expect("unshared host builder").get_mut().preview_command = Some((command, false));
        self
    }

    /// The bundled renderer is the capture provider from spawn. Waiting for
    /// its first stdout line to discover this races macOS executable validation.
    #[cfg(target_os = "macos")]
    pub fn with_shared_window_previews(mut self, command: ProviderCommand) -> Self {
        Arc::get_mut(&mut self.automation).expect("unshared host builder").get_mut().preview_command = Some((command, true));
        self
    }

    /// Keeps native pipe IO off the async executor and holds the selection until the reply is consumed.
    async fn automate<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut Automation) -> HostResult<T> + Send + 'static,
    ) -> HostResult<T> {
        let mut channel = self.automation.clone().lock_owned().await;
        operit_host_native_common::runNativeBlockingOperation("ui-automation", move || operation(&mut channel)).await
    }
}

impl Automation {
    /// Release ownership immediately. Never wait for a renderer on the input channel.
    fn stop_preview(&mut self) {
        if let Some(mut state) = self.preview.take() {
            drop(state.frames.take());
            drop(state.child.stdin.take());
            std::thread::spawn(move || {
                for _ in 0..50 {
                    if matches!(state.child.try_wait(), Ok(Some(_))) { return; }
                    std::thread::sleep(Duration::from_millis(20));
                }
                let _ = state.child.kill();
                let _ = state.child.wait();
            });
        }
    }

    /// A successful native selection is authoritative. Rendering is optional.
    fn select(&mut self, window_id: &str) {
        self.selection = Some(window_id.to_owned());
        if self.preview.as_ref().is_some_and(|p| p.window_id == window_id)
            && self.check_preview().is_ok() && self.preview.is_some() { return; }
        self.stop_preview();
        if let Err(error) = self.start_preview(window_id) {
            eprintln!("Window preview unavailable: {error}");
            self.stop_preview();
        }
    }

    fn start_preview(&mut self, window_id: &str) -> HostResult<()> {
        let Some((make_command, owns_frames)) = self.preview_command.clone() else { return Ok(()); };
        let mut command = make_command()?;
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command.spawn().map_err(|error| HostError::new(format!("Could not start native window preview: {error}")))?;
        let mut input = serde_json::json!({"operation": "preview_window", "parameters": {"window_id": window_id}});
        if cfg!(target_os = "macos") { input["parameters"]["share_frames"] = true.into(); }
        let written = writeln!(child.stdin.as_mut().expect("piped preview input"), "{input}");
        let stdout = child.stdout.take().expect("piped preview output");
        let replies = provider_lines(stdout);
        self.preview = Some(NativeWindowPreview {
            child, window_id: window_id.to_owned(), ready: false, starting_stream: owns_frames, responses: Some(replies), frames: None,
        });
        written.map_err(|e| HostError::new(e.to_string()))
    }

    /// A user closing a visible preview stops input. A renderer failure does not.
    fn check_preview(&mut self) -> HostResult<()> {
        let Some(state) = self.preview.as_mut() else { return Ok(()); };
        let status = state.child.try_wait().map_err(|e| HostError::new(e.to_string()))?;
        if !state.ready {
            if let Some(line) = state.responses.as_ref().and_then(|rx| rx.try_recv().ok()) {
                let response = line.ok().and_then(|line| serde_json::from_str::<serde_json::Value>(&line).ok());
                if response.as_ref().is_some_and(|v| v["startingStream"] == true) {
                    state.starting_stream = true;
                    return Ok(());
                }
                if !response.as_ref().is_some_and(|v| v["ready"] == true) {
                    let reason = response.as_ref().and_then(|v| v["error"].as_str()).unwrap_or("missing ready response");
                    eprintln!("Window preview failed to initialize: {reason}");
                    self.stop_preview();
                    return Ok(());
                }
                if response.is_some_and(|v| v["frames"] == true) {
                    let pipe = PreviewFrames {
                        input: state.child.stdin.take().expect("piped preview input"),
                        replies: state.responses.take().expect("preview replies"),
                    };
                    state.frames = Some(Arc::new(std::sync::Mutex::new(Some(pipe))));
                }
                state.ready = true;
            }
        }
        if let Some(status) = status {
            if state.ready && status.success() {
                return Err(HostError::new("UI_WINDOW_UNAVAILABLE: The window preview was closed; select a window again or clear selection"));
            }
            self.stop_preview();
        }
        Ok(())
    }

    /// Copy the preview identity before handing a read to a separate worker.
    fn attach_preview(&self, parameters: &mut serde_json::Value) {
        if let Some(state) = self.preview.as_ref() {
            parameters["preview_process_id"] = state.child.id().into();
            parameters["preview_window_id"] = state.window_id.clone().into();
        }
    }

    /// Sends fresh selection metadata on every request without caching UI elements or input targets.
    fn invoke(&mut self, operation: &str, mut parameters: serde_json::Value) -> HostResult<serde_json::Value> {
        if self.preview_command.is_some() && parameters.get("window_id").is_some() {
            parameters["hosted_window"] = true.into();
        }
        self.attach_preview(&mut parameters);
        SurfaceWorker::request(&mut self.worker, &self.provider_command, operation, parameters, 75, cfg!(target_os = "macos"))
    }
}

#[operit_host_api::async_trait]
impl UiAutomationHost for ScriptUiAutomationHost {
    /// Opens an independent native hardware encoder and retains its exact lifetime pipe.
    async fn open_surface_video(&self, window_id: Option<&str>, config: &UiVideoConfig) -> HostResult<UiVideoSession> {
        let mut sessions = self.videos.lock().map_err(|_| HostError::new("Video registry is poisoned"))?;
        sessions.retain(|_, slot| slot.lock().ok().is_some_and(|mut worker| worker.is_running()));
        drop(sessions);
        let command = self.video_command.as_ref().ok_or_else(|| HostError::new("This provider has no native hardware video encoder"))?;
        // Reserve before spawning so concurrent opens cannot share an encoder
        // identity. The guard is released only after the child has exited.
        let (index, lease) = self.video_slots.iter().enumerate()
            .find_map(|(i, slot)| slot.clone().try_lock_owned().ok().map(|lease| (i, lease)))
            .ok_or_else(|| HostError::new("This device already has four live video viewers"))?;
        let mut worker = VideoWorker::spawn(command(index)?, lease)?;
        let result = worker.control("open_surface_video", serde_json::json!({"target_window_id": window_id, "config": config}))?;
        let session: UiVideoSession = serde_json::from_value(result).map_err(|e| HostError::new(e.to_string()))?;
        let slot = std::sync::Arc::new(std::sync::Mutex::new(worker));
        self.videos.lock().map_err(|_| HostError::new("Video registry is poisoned"))?.insert(session.session_id.clone(), slot);
        Ok(session)
    }
    /// Attaches one bounded output consumer while leaving the command pipe independently usable.
    async fn start_surface_video(&self, session_id: &str, sink: operit_host_api::UiAutomation::UiVideoSink) -> HostResult<()> {
        let slot = self.videos.lock().map_err(|_| HostError::new("Video registry is poisoned"))?.get(session_id).cloned()
            .ok_or_else(|| HostError::new("This video session has ended"))?;
        let result = slot.lock().map_err(|_| HostError::new("Video worker lock is poisoned"))?.start(session_id, sink);
        result
    }
    /// Applies feedback without waiting for output or acquiring a video-consumer lock.
    async fn update_surface_video(&self, session_id: &str, feedback: &UiVideoFeedback) -> HostResult<()> {
        let slot = self.videos.lock().map_err(|_| HostError::new("Video registry is poisoned"))?.get(session_id).cloned()
            .ok_or_else(|| HostError::new("This video session has ended"))?;
        let result = slot.lock().map_err(|_| HostError::new("Video worker lock is poisoned"))?.update(session_id, feedback);
        result
    }
    /// Drops the exact helper lifetime pipe, including when output is blocked by backpressure.
    async fn close_surface_video(&self, session_id: &str) -> HostResult<()> {
        let worker = self.videos.lock().map_err(|_| HostError::new("Video registry is poisoned"))?.remove(session_id);
        #[cfg(target_os = "macos")]
        if let Some(worker) = worker {
            return operit_host_native_common::runNativeBlockingOperation("video-shutdown", move || {
                worker.lock().map_err(|_| HostError::new("Video worker lock is poisoned"))?.shutdown();
                Ok(())
            }).await;
        }
        #[cfg(not(target_os = "macos"))]
        drop(worker);
        Ok(())
    }
    /// Reads provider capabilities through the persistent native transport.
    async fn surface_capabilities(&self) -> HostResult<operit_host_api::UiAutomation::UiSurfaceCapabilities> {
        serde_json::from_value(self.capture_request("surface_capabilities", serde_json::json!({})).await?)
            .map_err(|e| HostError::new(e.to_string()))
    }
    /// Serializes takeover against automation commands before granting exclusive manual input.
    async fn begin_surface_control(&self) -> HostResult<String> {
        let _selection = self.automation.lock().await;
        let mut control = self.manual_control.lock().map_err(|_| HostError::new("Manual control lock is poisoned"))?;
        if control.is_some() { return Err(HostError::new("UI_BUSY: Another page already controls this device")); }
        static NEXT_CONTROL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let id = NEXT_CONTROL.fetch_add(1, std::sync::atomic::Ordering::Relaxed).to_string();
        self.invoke_surface(&self.surface_input, &self.input_command, "interact_surface", serde_json::json!({
            "target_window_id": null, "inputs": [UiSurfaceInput::Release], "check_permissions": true,
        }))?;
        *control = Some(id.clone());
        Ok(id)
    }

    /// Releases held input before automation is allowed to resume.
    async fn end_surface_control(&self, control_id: &str) -> HostResult<()> {
        self.release_control(control_id)
    }
    /// Reuse the matching window stream when the provider supports it.
    async fn capture_surface(&self, window_id: Option<&str>, max_width: u32, quality: u8) -> HostResult<UiSurfaceFrame> {
        decode_surface_frame(&self.capture_request("capture_surface", serde_json::json!({
            "target_window_id": window_id, "max_width": max_width, "quality": quality,
        })).await?)
    }

    /// Sends explicit-target input on a separate channel so capture never queues input behind it.
    async fn interact_surface(&self, control_id: &str, window_id: Option<&str>, inputs: &[UiSurfaceInput]) -> HostResult<()> {
        let control = self.manual_control.lock().map_err(|_| HostError::new("Manual control lock is poisoned"))?;
        if control.as_deref() != Some(control_id) { return Err(HostError::new("This manual control lease has ended")); }
        self.invoke_surface(&self.surface_input, &self.input_command, "interact_surface", serde_json::json!({
            "target_window_id": window_id, "inputs": inputs,
        })).map(|_| ())
    }
    /// Lists attached displays through the native capture provider.
    async fn list_displays(&self) -> HostResult<Vec<operit_host_api::UiAutomation::UiDisplay>> {
        serde_json::from_value(self.capture_request("list_displays", serde_json::json!({})).await?["displays"].clone())
            .map_err(|e| HostError::new(format!("Invalid display list: {e}")))
    }
    /// macOS discovers viewable windows natively without sending Apple Events.
    #[cfg(target_os = "macos")]
    async fn list_surface_windows(&self) -> HostResult<Vec<UiWindow>> {
        serde_json::from_value(self.capture_request("list_surface_windows", serde_json::json!({})).await?)
            .map_err(|error| HostError::new(format!("Invalid native surface window list: {error}")))
    }
    /// Lists native windows without changing foreground focus.
    async fn list_windows(&self) -> HostResult<Vec<UiWindow>> {
        // Share a scan only with readers already queued before it began.
        // A sequential poll, including a launch check, always reads the host again.
        let requested = Instant::now();
        let mut inventory = self.inventory.clone().lock_owned().await;
        if let Some((started, windows)) = &inventory.scan {
            if requested < *started {
                return Ok(windows.clone());
            }
        }
        let mut parameters = serde_json::json!({});
        let (command, started) = {
            let channel = self.automation.lock().await;
            channel.attach_preview(&mut parameters);
            (channel.provider_command.clone(), Instant::now())
        };
        operit_host_native_common::runNativeBlockingOperation("ui-inventory", move || {
            let result = SurfaceWorker::request(
                &mut inventory.worker, &command, "list_windows", parameters, 5, false,
            )?;
            let windows: Vec<UiWindow> = serde_json::from_value(result)
                .map_err(|e| HostError::new(e.to_string()))?;
            inventory.scan = Some((started, windows.clone()));
            Ok(windows)
        }).await
    }

    /// Reads the tree in the same order as selection changes and input.
    async fn get_page_info(&self, window_id: Option<&str>) -> HostResult<UiPage> {
        let window_id = window_id.map(str::to_owned);
        self.automate(move |channel| channel.get_page_info(window_id.as_deref())).await
    }

    /// Captures the selected window independently of continuous video.
    async fn capture_screenshot(&self) -> HostResult<Vec<u8>> {
        self.capture_screenshot_on(None).await
    }
    fn supports_window_targeting(&self) -> bool { true }
    async fn capture_screenshot_on(&self, window_id: Option<&str>) -> HostResult<Vec<u8>> {
        let parameters = {
            let mut channel = self.automation.lock().await;
            if window_id.is_none() { channel.check_preview()?; }
            match window_id.or(channel.selection.as_deref()) {
                Some(id) => serde_json::json!({"window_id": id}),
                None => serde_json::json!({}),
            }
        };
        let result = self.capture_request("capture_screenshot", parameters).await?;
        operit_host_api::UiAutomation::decode_ui_screenshot(&result)
    }

    /// Serializes an action against manual takeover before dispatching it once.
    async fn perform_action(&self, action: &UiAction) -> HostResult<()> {
        self.perform_action_on(None, action).await
    }
    async fn perform_action_on(&self, window_id: Option<&str>, action: &UiAction) -> HostResult<()> {
        let mut channel = self.automation.clone().lock_owned().await;
        // Releasing selection dispatches no input and needs no provider task.
        if matches!(action, UiAction::FocusWindow { window_id: None, .. }) {
            channel.stop_preview();
            channel.selection = None;
            return Ok(());
        }
        if self.manual_control.lock().map_err(|_| HostError::new("Manual control lock is poisoned"))?.is_some() {
            return Err(HostError::new("UI_BUSY: A user is controlling this device; release manual control before UI automation continues"));
        }
        let action = action.clone();
        let target = window_id.map(str::to_owned);
        operit_host_native_common::runNativeBlockingOperation("ui-input", move || channel.perform_action(target.as_deref(), &action)).await
    }
}

impl Automation {
    /// Decodes the canonical accessibility snapshot produced by this platform.
    fn get_page_info(&mut self, window_id: Option<&str>) -> HostResult<UiPage> {
        let parameters = match window_id.or(self.selection.as_deref()) {
            Some(id) => serde_json::json!({"window_id": id}),
            None => serde_json::json!({}),
        };
        let page = serde_json::from_value(self.invoke("get_page_info", parameters)?)
            .map_err(|e| HostError::new(e.to_string()))?;
        if let Some(id) = window_id {
            self.select(id);
        } else if self.selection.is_some() { self.check_preview()?; }
        Ok(page)
    }
    /// Sends one input command to the same platform provider.
    fn perform_action(&mut self, window_id: Option<&str>, action: &UiAction) -> HostResult<()> {
        let envelope =
            serde_json::to_value(action).map_err(|error| HostError::new(error.to_string()))?;
        let operation = envelope["operation"]
            .as_str()
            .expect("UiAction operation is a string");
        let mut parameters = envelope["parameters"].clone();
        if operation != "focus_window" && window_id.is_none() && self.selection.is_some() { self.check_preview()?; }
        if let Some(id) = window_id.or(self.selection.as_deref()) {
            if operation != "focus_window" { parameters["window_id"] = id.into(); }
        }
        self.invoke(operation, parameters)?;
        if let UiAction::FocusWindow { window_id, .. } = action {
            if let Some(id) = window_id { self.select(id); }
        }
        Ok(())
    }
}

impl ScriptUiAutomationHost {
    /// Releases held input, including when the provider is dropped.
    fn release_control(&self, control_id: &str) -> HostResult<()> {
        let mut control = self.manual_control.lock().map_err(|_| HostError::new("Manual control lock is poisoned"))?;
        if control.as_deref() != Some(control_id) { return Ok(()); }
        let result = self.invoke_surface(&self.surface_input, &self.input_command, "interact_surface", serde_json::json!({
            "target_window_id": null, "inputs": [UiSurfaceInput::Release],
        })).map(|_| ());
        *control = None;
        result
    }

    /// Never occupy a runtime thread or the selection lock waiting for pixels.
    async fn capture_request(&self, operation: &'static str, parameters: serde_json::Value) -> HostResult<serde_json::Value> {
        let mut slot = self.surface_capture.clone().lock_owned().await;
        // Never run a second macOS capture service against the same live
        // preview. Only the initial frame waits for startup, outside the input lock.
        #[cfg(target_os = "macos")]
        if let Some(id) = parameters["target_window_id"].as_str().or(parameters["window_id"].as_str()) {
            let start = Instant::now();
            loop {
                let mut channel = self.automation.lock().await;
                if channel.preview.as_ref().is_none_or(|p| p.window_id != id) { break; }
                channel.check_preview()?;
                let Some(state) = channel.preview.as_ref().filter(|p| p.window_id == id) else { break };
                if let Some(port) = state.frames.clone() {
                    drop(channel);
                    return operit_host_native_common::runNativeBlockingOperation("ui-preview-capture", move || {
                        PreviewFrames::read(&port, operation, parameters)
                    }).await;
                }
                if state.ready { break; }
                // A renderer that is opening ScreenCaptureKit already owns the
                // source. Do not race it with a separate still-image provider.
                let budget = if state.starting_stream { 2400 } else { 700 };
                if start.elapsed() >= Duration::from_millis(budget) {
                    let streaming = state.starting_stream;
                    channel.stop_preview();
                    if streaming { return Err(HostError::timeout("Window stream did not deliver its first frame")); }
                    break;
                }
                drop(channel);
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        }
        let command = self.capture_command.clone();
        operit_host_native_common::runNativeBlockingOperation("ui-capture", move || {
            // An explicit window read is idempotent. On a hung transport the
            // old worker is killed, so its late reply cannot satisfy a new read.
            // Keep the original total time budget. Never replay inputs, permission
            // errors, or a capture whose destination depends on current focus.
            let window_read = cfg!(target_os = "macos") && match operation {
                "capture_surface" => parameters["target_window_id"].as_str(),
                "capture_screenshot" => parameters["window_id"].as_str(),
                _ => None,
            }.is_some_and(|id| !id.is_empty() && !id.starts_with("display:"));
            if window_read {
                match SurfaceWorker::request(&mut slot, &command, operation, parameters.clone(), 1, false) {
                    Err(error) if matches!(error.kind, operit_host_api::HostErrorKind::Timeout) => {
                        eprintln!("Restarting unresponsive window capture worker during {operation}");
                        return SurfaceWorker::request(&mut slot, &command, operation, parameters, 2, false);
                    }
                    result => return result,
                }
            }
            let timeout = if cfg!(target_os = "macos") { 3 } else { 20 };
            SurfaceWorker::request(&mut slot, &command, operation, parameters, timeout, false)
        }).await
    }

    /// Exchanges bounded lines with one persistent native provider; failures end this worker.
    fn invoke_surface(&self, slot: &std::sync::Mutex<Option<SurfaceWorker>>, command: &ProviderCommand, operation: &str, parameters: serde_json::Value) -> HostResult<serde_json::Value> {
        let mut slot = slot.lock().map_err(|_| HostError::new("Surface worker lock is poisoned"))?;
        let timeout = if operation == "interact_surface" { 75 } else { 20 };
        SurfaceWorker::request(&mut slot, command, operation, parameters, timeout, false)
    }
}

impl SurfaceWorker {
    /// Creates a provider lazily and consumes exactly one complete response per request.
    fn request(slot: &mut Option<Self>, command: &ProviderCommand, operation: &str, parameters: serde_json::Value, timeout: u64, keep_on_rejection: bool) -> HostResult<serde_json::Value> {
        if slot.is_none() {
            let mut command = command()?;
            command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
            #[cfg(target_os = "windows")]
            { use std::os::windows::process::CommandExt; command.creation_flags(0x08000000); }
            let mut child = command.spawn().map_err(|e| HostError::new(e.to_string()))?;
            let mut input = child.stdin.take().expect("piped surface input");
            let output = child.stdout.take().expect("piped surface output");
            let mut stderr = child.stderr.take().expect("piped surface errors");
            let errors = std::thread::spawn(move || {
                let mut captured = Vec::new();
                let mut buffer = [0u8; 4096];
                while let Ok(count) = stderr.read(&mut buffer) {
                    if count == 0 { break; }
                    let remaining = (64 * 1024usize).saturating_sub(captured.len());
                    captured.extend_from_slice(&buffer[..count.min(remaining)]);
                }
                captured
            });
            writeln!(input, "{{\"operation\":\"surface_worker\",\"parameters\":{{}}}}")
                .map_err(|e| HostError::new(e.to_string()))?;
            let responses = provider_lines(output);
            *slot = Some(SurfaceWorker { child, input: Some(input), responses, errors: Some(errors) });
        }
        // macOS may disconnect a live preview when its sibling automation process exits.
        // A structured rejection leaves the pipe synchronized. Transport failures still
        // invalidate it and the failed action is never replayed.
        let mut rejected = false;
        let result = (|| {
            let worker = slot.as_mut().expect("initialized surface worker");
            let input = worker.input.as_mut().expect("active surface input");
            if let Err(error) = writeln!(input, "{}", serde_json::json!({"operation": operation, "parameters": parameters}))
                .and_then(|_| input.flush()) {
                let stopped = worker.stopped_error();
                return Err(HostError::new(format!("Surface provider input failed: {error}; {}", stopped.message)));
            }
            let line = worker.responses.recv_timeout(Duration::from_secs(timeout))
                .map_err(|e| match e {
                    std::sync::mpsc::RecvTimeoutError::Disconnected => worker.stopped_error(),
                    std::sync::mpsc::RecvTimeoutError::Timeout => {
                        if operation.starts_with("capture_") || operation == "list_windows" {
                            // Read-only workers hold no input that needs release.
                            let _ = worker.child.kill();
                        }
                        HostError::timeout(format!("Surface provider timed out during {operation}"))
                    },
                })?
                .map_err(|e| HostError::new(e.to_string()))?;
            let mut response: serde_json::Value = operit_host_api::UiAutomation::decode_ui_json(line.as_bytes())?;
            if let Some(error) = response["error"].as_str() {
                rejected = true;
                return Err(HostError::new(error));
            }
            response.get_mut("result").map(serde_json::Value::take)
                .ok_or_else(|| HostError::new("Missing native UI result"))
        })();
        if result.is_err() && !(keep_on_rejection && rejected) { *slot = None; }
        result
    }
}

impl Drop for ScriptUiAutomationHost {
    /// Releases the lifetime pipe and waits for capture resource cleanup on owner destruction.
    fn drop(&mut self) {
        let control_id = self.manual_control.lock().ok().and_then(|control| control.clone());
        if let Some(control_id) = control_id {
            if let Err(error) = self.release_control(&control_id) { eprintln!("Could not release manual input: {error}"); }
        }
    }
}

impl Drop for Automation {
    /// Releases the preview only after the final in-flight operation returns.
    fn drop(&mut self) {
        self.stop_preview();
    }
}
