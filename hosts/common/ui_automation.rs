//! Bounded subprocess transport for platform-owned accessibility providers.
use operit_host_api::UiAutomation::{UiAction, UiAutomationHost, UiPage, UiWindow, UiSurfaceFrame, UiSurfaceInput, decode_surface_frame, UiVideoConfig, UiVideoSession, UiVideoFeedback, UiVideoBatch};
#[path = "device_video.rs"]
mod device_video;
use device_video::VideoWorker;
use operit_host_api::{HostError, HostResult};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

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

/// Runs one fixed provider script with structured input on stdin.
pub struct ScriptUiAutomationHost {
    provider_command: std::sync::Arc<dyn Fn() -> HostResult<Command> + Send + Sync>,
    capture_command: std::sync::Arc<dyn Fn() -> HostResult<Command> + Send + Sync>,
    input_command: std::sync::Arc<dyn Fn() -> HostResult<Command> + Send + Sync>,
    selection: std::sync::Mutex<Option<String>>,
    preview_command: Option<std::sync::Arc<dyn Fn() -> HostResult<Command> + Send + Sync>>,
    preview: std::sync::Mutex<Option<NativeWindowPreview>>,
    surface_capture: std::sync::Mutex<Option<SurfaceWorker>>,
    surface_input: std::sync::Mutex<Option<SurfaceWorker>>,
    manual_control: std::sync::Mutex<Option<String>>,
    video_command: Option<std::sync::Arc<dyn Fn() -> HostResult<Command> + Send + Sync>>,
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
    pub fn from_command(command: std::sync::Arc<dyn Fn() -> HostResult<Command> + Send + Sync>) -> Self {
        Self {
            capture_command: command.clone(),
            input_command: command.clone(),
            provider_command: command,
            selection: std::sync::Mutex::new(None),
            preview_command: None,
            preview: std::sync::Mutex::new(None),
            surface_capture: std::sync::Mutex::new(None),
            surface_input: std::sync::Mutex::new(None),
            manual_control: std::sync::Mutex::new(None),
            video_command: None,
            videos: std::sync::Mutex::new(std::collections::HashMap::new()),
        }
    }

    /// Assigns the owning platform's continuous capture/encoder helper.
    pub fn with_surface_video(mut self, command: std::sync::Arc<dyn Fn() -> HostResult<Command> + Send + Sync>) -> Self {
        self.video_command = Some(command);
        self
    }

    /// Selects the platform's native streaming capture process independently of input automation.
    pub fn with_surface_capture(mut self, command: std::sync::Arc<dyn Fn() -> HostResult<Command> + Send + Sync>) -> Self {
        self.capture_command = command;
        self
    }

    /// Uses a native input worker independently of legacy accessibility scripting.
    pub fn with_surface_input(mut self, command: std::sync::Arc<dyn Fn() -> HostResult<Command> + Send + Sync>) -> Self {
        self.input_command = command;
        self
    }

    /// Enables a native preview process whose stdin lifetime owns its capture resources.
    pub fn with_window_previews(mut self, command: std::sync::Arc<dyn Fn() -> HostResult<Command> + Send + Sync>) -> Self {
        self.preview_command = Some(command);
        self
    }

    /// Closes the previous preview and releases its capture resources before switching.
    fn stop_preview(&self) -> HostResult<()> {
        let mut preview = self.preview.lock().map_err(|_| HostError::new("UI preview lock is poisoned"))?;
        let mut failed_exit = None;
        if let Some(state) = preview.as_mut() {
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
        *preview = None;
        match failed_exit {
            Some(status) => Err(HostError::new(format!("Native preview exited unsuccessfully: {status}"))),
            None => Ok(()),
        }
    }

    /// Starts the platform's live preview and waits for successful source capture before returning.
    fn start_preview(&self, window_id: &str) -> HostResult<()> {
        let Some(make_command) = self.preview_command.as_ref() else { return Ok(()); };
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
        *self.preview.lock().map_err(|_| HostError::new("UI preview lock is poisoned"))? = Some(NativeWindowPreview { child, window_id: window_id.to_owned() });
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
    fn preview_running(&self) -> HostResult<bool> {
        if self.preview_command.is_none() { return Ok(true); }
        let mut preview = self.preview.lock().map_err(|_| HostError::new("UI preview lock is poisoned"))?;
        match preview.as_mut() {
            Some(state) => Ok(state.child.try_wait().map_err(|error| HostError::new(error.to_string()))?.is_none()),
            None => Ok(false),
        }
    }

    /// Rejects input after the user closed its preview instead of sending it to another surface.
    fn check_preview(&self) -> HostResult<()> {
        if !self.preview_running()? {
            return Err(HostError::new("The window preview was closed; select a window again or clear selection"));
        }
        Ok(())
    }

    /// Executes the provider with a deadline and drains both pipes concurrently.
    fn invoke(
        &self,
        operation: &str,
        parameters: &serde_json::Value,
    ) -> HostResult<serde_json::Value> {
        let mut command = (self.provider_command)()?;
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command.spawn().map_err(|e| {
            HostError::new(format!("UI provider could not start: {e}"))
        })?;
        let mut stdout = child.stdout.take().expect("piped stdout");
        let mut stderr = child.stderr.take().expect("piped stderr");
        let output = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            stdout
                .take(32 * 1024 * 1024)
                .read_to_end(&mut bytes)
                .map(|_| bytes)
        });
        let errors = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            stderr.read_to_end(&mut bytes).map(|_| bytes)
        });
        let mut parameters = parameters.clone();
        if self.preview_command.is_some() && parameters.get("window_id").is_some() {
            parameters["hosted_window"] = true.into();
        }
        if let Some(state) = self.preview.lock().map_err(|_| HostError::new("UI preview lock is poisoned"))?.as_ref() {
            parameters["preview_process_id"] = state.child.id().into();
            parameters["preview_window_id"] = state.window_id.clone().into();
        }
        let input = serde_json::json!({ "operation": operation, "parameters": parameters }).to_string();
        if let Err(error) = child
            .stdin
            .take()
            .expect("piped stdin")
            .write_all(input.as_bytes())
        {
            let _ = child.kill();
            let _ = child.wait();
            return Err(HostError::new(format!("UI provider input failed: {error}")));
        }
        let deadline = Instant::now() + Duration::from_secs(75);
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20))
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(HostError::new(
                        "UI provider exceeded its deadline or could not be observed",
                    ));
                }
            }
        };
        let stdout = output
            .join()
            .map_err(|_| HostError::new("UI output reader panicked"))?
            .map_err(|e| HostError::new(e.to_string()))?;
        let stderr = errors
            .join()
            .map_err(|_| HostError::new("UI error reader panicked"))?
            .map_err(|e| HostError::new(e.to_string()))?;
        if !status.success() {
            return Err(HostError::new(format!(
                "UI provider failed: {}",
                String::from_utf8_lossy(&stderr)
            )));
        }
        operit_host_api::UiAutomation::decode_ui_json(&stdout)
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
        let _selection = self.selection.lock().map_err(|_| HostError::new("UI selection lock is poisoned"))?;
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
        let _selection = self.selection.lock().map_err(|_| HostError::new("UI selection lock is poisoned"))?;
        serde_json::from_value(self.invoke("list_windows", &serde_json::json!({}))?)
            .map_err(|e| HostError::new(e.to_string()))
    }
    /// Decodes the canonical accessibility snapshot produced by this platform.
    async fn get_page_info(&self, window_id: Option<&str>) -> HostResult<UiPage> {
        let mut selection = self.selection.lock().map_err(|_| HostError::new("UI selection lock is poisoned"))?;
        let parameters = match window_id.or(selection.as_deref()) {
            Some(id) => serde_json::json!({"window_id": id}),
            None => serde_json::json!({}),
        };
        let page = serde_json::from_value(self.invoke("get_page_info", &parameters)?)
            .map_err(|e| HostError::new(e.to_string()))?;
        if let Some(id) = window_id {
            let already_running = selection.as_deref() == Some(id) && self.preview_running()?;
            *selection = Some(id.to_owned());
            if !already_running { self.start_preview(id)?; }
        } else if selection.is_some() { self.check_preview()?; }
        Ok(page)
    }
    /// Captures through the provider while holding the same selection used by input.
    async fn capture_screenshot(&self) -> HostResult<Vec<u8>> {
        let selection = self.selection.lock().map_err(|_| HostError::new("UI selection lock is poisoned"))?;
        if selection.is_some() { self.check_preview()?; }
        let parameters = match selection.as_deref() {
            Some(id) => serde_json::json!({"window_id": id}),
            None => serde_json::json!({}),
        };
        operit_host_api::UiAutomation::decode_ui_screenshot(&self.invoke("capture_screenshot", &parameters)?)
    }
    /// Sends one input command to the same platform provider.
    async fn perform_action(&self, action: &UiAction) -> HostResult<()> {
        let mut selection = self.selection.lock().map_err(|_| HostError::new("UI selection lock is poisoned"))?;
        if self.manual_control.lock().map_err(|_| HostError::new("Manual control lock is poisoned"))?.is_some() {
            return Err(HostError::new("A user is controlling this device; release manual control before UI automation continues"));
        }
        if matches!(action, UiAction::FocusWindow { window_id: None, .. }) {
            self.stop_preview()?;
            *selection = None;
            return Ok(());
        }
        let envelope =
            serde_json::to_value(action).map_err(|error| HostError::new(error.to_string()))?;
        let operation = envelope["operation"]
            .as_str()
            .expect("UiAction operation is a string");
        let mut parameters = envelope["parameters"].clone();
        if operation != "focus_window" && selection.is_some() { self.check_preview()?; }
        if let Some(id) = selection.as_deref() {
            if operation != "focus_window" { parameters["window_id"] = id.into(); }
        }
        self.invoke(operation, &parameters)?;
        if let UiAction::FocusWindow { window_id, .. } = action {
            *selection = window_id.clone();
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
    fn invoke_surface(&self, slot: &std::sync::Mutex<Option<SurfaceWorker>>, command: &std::sync::Arc<dyn Fn() -> HostResult<Command> + Send + Sync>, operation: &str, parameters: serde_json::Value) -> HostResult<serde_json::Value> {
        let mut slot = slot.lock().map_err(|_| HostError::new("Surface worker lock is poisoned"))?;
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
                    let result = (&mut reader).take(24 * 1024 * 1024).read_line(&mut line);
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
            let timeout = if operation == "interact_surface" { 75 } else { 20 };
            let line = worker.responses.recv_timeout(Duration::from_secs(timeout))
                .map_err(|e| match e {
                    std::sync::mpsc::RecvTimeoutError::Disconnected => worker.stopped_error(),
                    std::sync::mpsc::RecvTimeoutError::Timeout => HostError::new("Surface provider response timed out"),
                })?
                .map_err(|e| HostError::new(e.to_string()))?;
            let response: serde_json::Value = serde_json::from_str(&line).map_err(|e| HostError::new(e.to_string()))?;
            if let Some(error) = response["error"].as_str() { return Err(HostError::new(error)); }
            Ok(response["result"].clone())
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
        if let Err(error) = self.stop_preview() { eprintln!("Could not close native window preview: {error}"); }
    }
}
