//! Bounded subprocess transport for platform-owned accessibility providers.
use operit_host_api::UiAutomation::{UiAction, UiAutomationHost, UiPage, UiWindow, UiSurfaceFrame, UiSurfaceInput, decode_surface_frame, UiVideoConfig, UiVideoSession, UiVideoFeedback, UiVideoBatch};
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
    preview_command: Option<ProviderCommand>,
    selection: Option<String>,
    preview: Option<NativeWindowPreview>,
    worker: Option<SurfaceWorker>,
}

/// Runs accessibility, continuous capture and manual input on independent channels.
pub struct ScriptUiAutomationHost {
    automation: Arc<AsyncMutex<Automation>>,
    capture_command: ProviderCommand,
    input_command: ProviderCommand,
    surface_capture: std::sync::Mutex<Option<SurfaceWorker>>,
    surface_input: std::sync::Mutex<Option<SurfaceWorker>>,
    manual_control: std::sync::Mutex<Option<String>>,
    video_command: Option<ProviderCommand>,
    videos: std::sync::Mutex<std::collections::HashMap<String, std::sync::Arc<std::sync::Mutex<VideoWorker>>>>,
}

impl ScriptUiAutomationHost {
    /// Creates one serialized input channel for the platform's fixed provider.
    pub fn new(program: &'static str, arguments: &'static [&'static str]) -> Self {
        Self::from_command(std::sync::Arc::new(move || {
            let mut command = Command::new(program);
            command.args(arguments);
            Ok(command)
        }))
    }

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
            surface_capture: std::sync::Mutex::new(None),
            surface_input: std::sync::Mutex::new(None),
            manual_control: std::sync::Mutex::new(None),
            video_command: None,
            videos: std::sync::Mutex::new(std::collections::HashMap::new()),
        }
    }

    /// Assigns the owning platform's continuous capture/encoder helper.
    pub fn with_surface_video(mut self, command: ProviderCommand) -> Self {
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
        Arc::get_mut(&mut self.automation).expect("unshared host builder").get_mut().preview_command = Some(command);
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
    /// Closes the previous preview and releases its capture resources before switching.
    fn stop_preview(&mut self) -> HostResult<()> {
        let mut failed_exit = None;
        if let Some(state) = self.preview.as_mut() {
            let child = &mut state.child;
            drop(child.stdin.take());
            let deadline = Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(status) = child.try_wait().map_err(|error| HostError::new(error.to_string()))? {
                    if !status.success() { failed_exit = Some(status); }
                    break;
                }
                if Instant::now() >= deadline { return Err(HostError::new("Native window preview did not release its resources before closing")); }
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        self.preview = None;
        match failed_exit {
            Some(status) => Err(HostError::new(format!("Native preview exited unsuccessfully: {status}"))),
            None => Ok(()),
        }
    }

    /// Starts the platform's live preview and waits for successful source capture before returning.
    fn start_preview(&mut self, window_id: &str) -> HostResult<()> {
        let Some(make_command) = self.preview_command.clone() else { return Ok(()); };
        self.stop_preview()?;
        let mut command = make_command()?;
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::inherit());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command.spawn().map_err(|error| HostError::new(format!("Could not start native window preview: {error}")))?;
        let input = serde_json::json!({"operation": "preview_window", "parameters": {"window_id": window_id}});
        let written = writeln!(child.stdin.as_mut().expect("piped preview input"), "{input}");
        let stdout = child.stdout.take().expect("piped preview output");
        let (send, receive) = std::sync::mpsc::sync_channel(1);
        std::thread::spawn(move || {
            let mut line = String::new();
            let result = BufReader::new(stdout).read_line(&mut line).map(|_| line);
            let _ = send.send(result);
        });
        self.preview = Some(NativeWindowPreview { child, window_id: window_id.to_owned() });
        let startup = (|| {
            written.map_err(|error| HostError::new(error.to_string()))?;
            let ready = receive.recv_timeout(Duration::from_secs(12))
                .map_err(|error| HostError::new(format!("Native preview startup failed: {error}")))?
                .map_err(|error| HostError::new(error.to_string()))?;
            let result: serde_json::Value = serde_json::from_str(&ready)
                .map_err(|error| HostError::new(format!("Invalid native preview response: {error}")))?;
            if result["ready"] != true {
                return Err(HostError::new(format!("Native preview could not capture the selected window: {}", result["error"])));
            }
            Ok(())
        })();
        if startup.is_err() { self.stop_preview()?; }
        startup
    }

    /// Observes whether the explicitly selected native preview remains alive.
    fn preview_running(&mut self) -> HostResult<bool> {
        if self.preview_command.is_none() { return Ok(true); }
        match self.preview.as_mut() {
            Some(state) => Ok(state.child.try_wait().map_err(|error| HostError::new(error.to_string()))?.is_none()),
            None => Ok(false),
        }
    }

    /// Rejects input after the user closed its preview instead of sending it to another surface.
    fn check_preview(&mut self) -> HostResult<()> {
        if !self.preview_running()? {
            return Err(HostError::new("The window preview was closed; select a window again or clear selection"));
        }
        Ok(())
    }

    /// Sends fresh selection metadata on every request without caching UI elements or input targets.
    fn invoke(&mut self, operation: &str, mut parameters: serde_json::Value) -> HostResult<serde_json::Value> {
        if self.preview_command.is_some() && parameters.get("window_id").is_some() {
            parameters["hosted_window"] = true.into();
        }
        if let Some(state) = self.preview.as_ref() {
            parameters["preview_process_id"] = state.child.id().into();
            parameters["preview_window_id"] = state.window_id.clone().into();
        }
        SurfaceWorker::request(&mut self.worker, &self.provider_command, operation, parameters, 75)
    }
}

#[operit_host_api::async_trait]
impl UiAutomationHost for ScriptUiAutomationHost {
    /// Opens an independent native hardware encoder and retains its exact lifetime pipe.
    async fn open_surface_video(&self, window_id: Option<&str>, config: &UiVideoConfig) -> HostResult<UiVideoSession> {
        let mut sessions = self.videos.lock().map_err(|_| HostError::new("Video registry is poisoned"))?;
        sessions.retain(|_, slot| slot.lock().ok().is_some_and(|mut worker| worker.is_running()));
        if sessions.len() >= 4 {
            return Err(HostError::new("This device already has four live video viewers"));
        }
        drop(sessions);
        let command = self.video_command.as_ref().ok_or_else(|| HostError::new("This provider has no native hardware video encoder"))?;
        let mut worker = VideoWorker::spawn(command()?)?;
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
        self.videos.lock().map_err(|_| HostError::new("Video registry is poisoned"))?.remove(session_id);
        Ok(())
    }
    /// Reads provider capabilities through the persistent native transport.
    async fn surface_capabilities(&self) -> HostResult<operit_host_api::UiAutomation::UiSurfaceCapabilities> {
        serde_json::from_value(self.invoke_surface(&self.surface_capture, &self.capture_command, "surface_capabilities", serde_json::json!({}))?)
            .map_err(|e| HostError::new(e.to_string()))
    }
    /// Serializes takeover against automation commands before granting exclusive manual input.
    async fn begin_surface_control(&self) -> HostResult<String> {
        let _selection = self.automation.lock().await;
        let mut control = self.manual_control.lock().map_err(|_| HostError::new("Manual control lock is poisoned"))?;
        if control.is_some() { return Err(HostError::new("Another page already controls this device")); }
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
    /// Captures compressed native pixels independently of automation selection and preview.
    async fn capture_surface(&self, window_id: Option<&str>, max_width: u32, quality: u8) -> HostResult<UiSurfaceFrame> {
        decode_surface_frame(&self.invoke_surface(&self.surface_capture, &self.capture_command, "capture_surface", serde_json::json!({
            "target_window_id": window_id, "max_width": max_width, "quality": quality,
        }))?)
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
        serde_json::from_value(self.invoke_surface(&self.surface_capture, &self.capture_command, "list_displays", serde_json::json!({}))?["displays"].clone())
            .map_err(|e| HostError::new(format!("Invalid display list: {e}")))
    }
    /// macOS discovers viewable windows natively without sending Apple Events.
    #[cfg(target_os = "macos")]
    async fn list_surface_windows(&self) -> HostResult<Vec<UiWindow>> {
        serde_json::from_value(self.invoke_surface(&self.surface_capture, &self.capture_command, "list_surface_windows", serde_json::json!({}))?)
            .map_err(|error| HostError::new(format!("Invalid native surface window list: {error}")))
    }
    /// Lists native windows without changing foreground focus.
    async fn list_windows(&self) -> HostResult<Vec<UiWindow>> {
        self.automate(|channel| {
            serde_json::from_value(channel.invoke("list_windows", serde_json::json!({}))?)
                .map_err(|e| HostError::new(e.to_string()))
        }).await
    }

    /// Reads the tree in the same order as selection changes and input.
    async fn get_page_info(&self, window_id: Option<&str>) -> HostResult<UiPage> {
        let window_id = window_id.map(str::to_owned);
        self.automate(move |channel| channel.get_page_info(window_id.as_deref())).await
    }

    /// Captures the selected window independently of continuous video.
    async fn capture_screenshot(&self) -> HostResult<Vec<u8>> {
        self.automate(Automation::capture_screenshot).await
    }

    /// Serializes an action against manual takeover before dispatching it once.
    async fn perform_action(&self, action: &UiAction) -> HostResult<()> {
        let mut channel = self.automation.clone().lock_owned().await;
        if self.manual_control.lock().map_err(|_| HostError::new("Manual control lock is poisoned"))?.is_some() {
            return Err(HostError::new("A user is controlling this device; release manual control before UI automation continues"));
        }
        let action = action.clone();
        operit_host_native_common::runNativeBlockingOperation("ui-input", move || channel.perform_action(&action)).await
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
            let already_running = self.selection.as_deref() == Some(id) && self.preview_running()?;
            self.selection = Some(id.to_owned());
            if !already_running { self.start_preview(id)?; }
        } else if self.selection.is_some() { self.check_preview()?; }
        Ok(page)
    }
    /// Captures through the provider while holding the same selection used by input.
    fn capture_screenshot(&mut self) -> HostResult<Vec<u8>> {
        if self.selection.is_some() { self.check_preview()?; }
        let parameters = match self.selection.as_deref() {
            Some(id) => serde_json::json!({"window_id": id}),
            None => serde_json::json!({}),
        };
        operit_host_api::UiAutomation::decode_ui_screenshot(&self.invoke("capture_screenshot", parameters)?)
    }
    /// Sends one input command to the same platform provider.
    fn perform_action(&mut self, action: &UiAction) -> HostResult<()> {
        if matches!(action, UiAction::FocusWindow { window_id: None, .. }) {
            self.stop_preview()?;
            self.selection = None;
            return Ok(());
        }
        let envelope =
            serde_json::to_value(action).map_err(|error| HostError::new(error.to_string()))?;
        let operation = envelope["operation"]
            .as_str()
            .expect("UiAction operation is a string");
        let mut parameters = envelope["parameters"].clone();
        if operation != "focus_window" && self.selection.is_some() { self.check_preview()?; }
        if let Some(id) = self.selection.as_deref() {
            if operation != "focus_window" { parameters["window_id"] = id.into(); }
        }
        self.invoke(operation, parameters)?;
        if let UiAction::FocusWindow { window_id, .. } = action {
            self.selection = window_id.clone();
            if let Some(id) = window_id { self.start_preview(id)?; }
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

    /// Exchanges bounded lines with one persistent native provider; failures end this worker.
    fn invoke_surface(&self, slot: &std::sync::Mutex<Option<SurfaceWorker>>, command: &ProviderCommand, operation: &str, parameters: serde_json::Value) -> HostResult<serde_json::Value> {
        let mut slot = slot.lock().map_err(|_| HostError::new("Surface worker lock is poisoned"))?;
        let timeout = if operation == "interact_surface" { 75 } else { 20 };
        SurfaceWorker::request(&mut slot, command, operation, parameters, timeout)
    }
}

impl SurfaceWorker {
    /// Creates a provider lazily and consumes exactly one complete response per request.
    fn request(slot: &mut Option<Self>, command: &ProviderCommand, operation: &str, parameters: serde_json::Value, timeout: u64) -> HostResult<serde_json::Value> {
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
            *slot = Some(SurfaceWorker { child, input: Some(input), responses, errors: Some(errors) });
        }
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
                    std::sync::mpsc::RecvTimeoutError::Timeout => HostError::new("Surface provider response timed out"),
                })?
                .map_err(|e| HostError::new(e.to_string()))?;
            let mut response: serde_json::Value = operit_host_api::UiAutomation::decode_ui_json(line.as_bytes())?;
            if let Some(error) = response["error"].as_str() { return Err(HostError::new(error)); }
            response.get_mut("result").map(serde_json::Value::take)
                .ok_or_else(|| HostError::new("Missing native UI result"))
        })();
        if result.is_err() { *slot = None; }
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
        if let Err(error) = self.stop_preview() { eprintln!("Could not close native window preview: {error}"); }
    }
}
