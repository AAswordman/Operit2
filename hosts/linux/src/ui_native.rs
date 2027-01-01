//! One native desktop owner multiplexes authorization, input and bounded video output.
use operit_host_api::UiAutomation::*;
use operit_host_api::{HostError, HostResult, HostRuntimeTaskSchedulerHost};
use std::{
    collections::HashMap,
    io::{BufReader, Read, Write},
    path::PathBuf,
    process::{Child, ChildStdin, Stdio},
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};
type Reply = Result<serde_json::Value, String>;
type VideoOutput = Result<Vec<u8>, String>;

#[derive(Default)]
struct Dispatch {
    requests: HashMap<u64, mpsc::SyncSender<Reply>>,
    videos: HashMap<u64, flume::Sender<VideoOutput>>,
    failure: Option<String>,
}
impl Dispatch {
    /// Wakes every waiter when this exact provider lifetime ends.
    fn fail(&mut self, error: String) {
        self.failure = Some(error.clone());
        for (_, reply) in self.requests.drain() {
            let _ = reply.send(Err(error.clone()));
        }
        for (_, video) in self.videos.drain() {
            let _ = video.try_send(Err(error.clone()));
        }
    }
}
struct Worker {
    child: Child,
    input: Option<ChildStdin>,
    dispatch: Arc<Mutex<Dispatch>>,
    next_request: u64,
}
impl Worker {
    /// Launches the bundled runtime with media plugin discovery isolated from user installations.
    fn spawn(storage: &std::path::Path) -> HostResult<Self> {
        let mut child = super::ui_provider::command(storage)?
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| {
                HostError::new(format!(
                    "Could not start bundled Linux desktop provider: {e}"
                ))
            })?;
        let input = child.stdin.take().expect("piped native input");
        let output = child.stdout.take().expect("piped native output");
        let dispatch = Arc::new(Mutex::new(Dispatch::default()));
        let reader_dispatch = dispatch.clone();
        std::thread::spawn(move || {
            let error = read_outputs(&mut BufReader::new(output), &reader_dispatch).unwrap_err();
            if let Ok(mut dispatch) = reader_dispatch.lock() {
                dispatch.fail(error);
            }
        });
        Ok(Self {
            child,
            input: Some(input),
            dispatch,
            next_request: 0,
        })
    }
    /// Registers the reply before submitting a structured command.
    fn request(
        &mut self,
        operation: &str,
        parameters: serde_json::Value,
    ) -> HostResult<serde_json::Value> {
        self.next_request += 1;
        let id = self.next_request;
        let (send, receive) = mpsc::sync_channel(1);
        {
            let mut dispatch = self
                .dispatch
                .lock()
                .map_err(|_| HostError::new("Linux provider dispatch is poisoned"))?;
            if let Some(error) = &dispatch.failure {
                return Err(HostError::new(error));
            }
            dispatch.requests.insert(id, send);
        }
        let mut received = false;
        let result = (|| {
            let input = self
                .input
                .as_mut()
                .ok_or_else(|| HostError::new("The native provider input has closed"))?;
            writeln!(
                input,
                "{}",
                serde_json::json!({"id":id,"operation":operation,"parameters":parameters})
            )
            .and_then(|_| input.flush())
            .map_err(|e| HostError::new(e.to_string()))?;
            let reply = receive
                .recv_timeout(Duration::from_secs(120))
                .map_err(|e| HostError::new(format!("Linux desktop operation {operation}: {e}")))?;
            received = true;
            reply.map_err(HostError::new)
        })();
        if let Ok(mut dispatch) = self.dispatch.lock() {
            dispatch.requests.remove(&id);
            if !received {
                if let Err(error) = &result {
                    dispatch.fail(error.message.clone());
                }
            }
        }
        result
    }
}
impl Drop for Worker {
    /// Ends the owner so its capture resources and portal authorization are released together.
    fn drop(&mut self) {
        drop(self.input.take());
        let deadline = std::time::Instant::now() + Duration::from_secs(3);
        while matches!(self.child.try_wait(), Ok(None)) && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
/// Routes bounded frames without blocking native command replies behind video consumers.
fn read_outputs(output: &mut impl Read, dispatch: &Mutex<Dispatch>) -> Result<(), String> {
    loop {
        let mut header = [0u8; 20];
        output
            .read_exact(&mut header)
            .map_err(|e| format!("Linux desktop provider output: {e}"))?;
        if &header[..4] != b"OLU1" {
            return Err("Invalid Linux provider protocol".into());
        }
        let kind = u32::from_le_bytes(header[4..8].try_into().unwrap());
        let id = u64::from_le_bytes(header[8..16].try_into().unwrap());
        let size = u32::from_le_bytes(header[16..20].try_into().unwrap()) as usize;
        if size > 16 * 1024 * 1024 || kind > 1 {
            return Err("Invalid Linux provider response size or type".into());
        }
        let mut bytes = vec![0; size];
        output.read_exact(&mut bytes).map_err(|e| e.to_string())?;
        let mut dispatch = dispatch
            .lock()
            .map_err(|_| "Linux provider dispatch is poisoned")?;
        if kind == 0 {
            let value: serde_json::Value =
                operit_host_api::UiAutomation::decode_ui_json(&bytes).map_err(|e| e.message)?;
            let reply = match value.get("error").and_then(serde_json::Value::as_str) {
                Some(error) => Err(error.to_owned()),
                None => value
                    .get("result")
                    .cloned()
                    .ok_or_else(|| "Native response has no result".into()),
            };
            if let Some(send) = dispatch.requests.remove(&id) {
                let _ = send.send(reply);
            }
        } else if let Some(send) = dispatch.videos.get(&id) {
            if send.try_send(Ok(bytes)).is_err() {
                return Err("Native video exceeded its receiver credit window".into());
            }
        }
    }
}
pub struct LinuxUiAutomationHost {
    storage: PathBuf,
    worker: Mutex<Option<Worker>>,
    selection: Mutex<Option<String>>,
    control: Mutex<Option<String>>,
}
impl LinuxUiAutomationHost {
    /// Defers native desktop initialization until the first requested operation.
    pub fn new(storage: PathBuf) -> Self {
        Self {
            storage,
            worker: Mutex::new(None),
            selection: Mutex::new(None),
            control: Mutex::new(None),
        }
    }
    /// Serializes native commands independently of video output delivery.
    fn invoke(
        &self,
        operation: &str,
        parameters: serde_json::Value,
    ) -> HostResult<serde_json::Value> {
        let mut slot = self
            .worker
            .lock()
            .map_err(|_| HostError::new("Linux provider lock is poisoned"))?;
        if slot.is_none() {
            *slot = Some(Worker::spawn(&self.storage)?);
        }
        let worker = slot.as_mut().expect("initialized Linux provider");
        let result = worker.request(operation, parameters);
        let failed = worker
            .dispatch
            .lock()
            .map(|d| d.failure.is_some())
            .unwrap_or(true);
        if failed {
            *slot = None;
        }
        result
    }
}
#[operit_host_api::async_trait]
impl UiAutomationHost for LinuxUiAutomationHost {
    /// Reads limits without initializing accessibility or capture authorization.
    async fn surface_capabilities(&self) -> HostResult<UiSurfaceCapabilities> {
        serde_json::from_value(self.invoke("surface_capabilities", serde_json::json!({}))?)
            .map_err(|e| HostError::new(e.to_string()))
    }
    /// Lists native displays or the desktop-portal-selected source.
    async fn list_displays(&self) -> HostResult<Vec<UiDisplay>> {
        serde_json::from_value(self.invoke("list_displays", serde_json::json!({}))?)
            .map_err(|e| HostError::new(e.to_string()))
    }
    /// Enumerates native accessible windows.
    async fn list_windows(&self) -> HostResult<Vec<UiWindow>> {
        serde_json::from_value(self.invoke("list_windows", serde_json::json!({}))?)
            .map_err(|e| HostError::new(e.to_string()))
    }
    /// Exposes only capture targets supported by the active native desktop backend.
    async fn list_surface_windows(&self) -> HostResult<Vec<UiWindow>> {
        serde_json::from_value(self.invoke("list_surface_windows", serde_json::json!({}))?)
            .map_err(|e| HostError::new(e.to_string()))
    }
    /// Retains the exact accessible selection for subsequent automated actions.
    async fn get_page_info(&self, window_id: Option<&str>) -> HostResult<UiPage> {
        let mut selection = self
            .selection
            .lock()
            .map_err(|_| HostError::new("Linux selection lock is poisoned"))?;
        if window_id.is_none() && selection.is_some() {
            self.invoke(
                "check_selection",
                serde_json::json!({"window_id":*selection}),
            )?;
        }
        let value = self.invoke(
            "get_page_info",
            serde_json::json!({"window_id":window_id.or(selection.as_deref())}),
        )?;
        let page = serde_json::from_value(value).map_err(|e| HostError::new(e.to_string()))?;
        if let Some(id) = window_id {
            *selection = Some(id.to_owned());
        }
        Ok(page)
    }
    /// Captures the automation selection as native PNG bytes.
    async fn capture_screenshot(&self) -> HostResult<Vec<u8>> {
        self.capture_screenshot_on(None).await
    }
    fn supports_window_targeting(&self) -> bool { true }
    async fn capture_screenshot_on(&self, window_id: Option<&str>) -> HostResult<Vec<u8>> {
        let selection = self
            .selection
            .lock()
            .map_err(|_| HostError::new("Linux selection lock is poisoned"))?;
        if window_id.is_none() && selection.is_some() {
            self.invoke(
                "check_selection",
                serde_json::json!({"window_id":*selection}),
            )?;
        }
        operit_host_api::UiAutomation::decode_ui_screenshot(&self.invoke(
            "capture_screenshot",
            serde_json::json!({"window_id":window_id.or(selection.as_deref())}),
        )?)
    }
    /// Excludes automated input while a manual control lease is active.
    async fn perform_action(&self, action: &UiAction) -> HostResult<()> {
        self.perform_action_on(None, action).await
    }
    async fn perform_action_on(&self, window_id: Option<&str>, action: &UiAction) -> HostResult<()> {
        let mut selection = self
            .selection
            .lock()
            .map_err(|_| HostError::new("Linux selection lock is poisoned"))?;
        let control = self
            .control
            .lock()
            .map_err(|_| HostError::new("Linux input lock is poisoned"))?;
        if control.is_some() {
            return Err(HostError::new(
                "UI_BUSY: Release manual control before UI automation continues",
            ));
        }
        if let UiAction::FocusWindow { window_id, .. } = action {
            self.invoke("focus_window", serde_json::json!({"window_id":window_id}))?;
            *selection = window_id.clone();
            return Ok(());
        }
        if window_id.is_none() && selection.is_some() {
            self.invoke(
                "check_selection",
                serde_json::json!({"window_id":*selection}),
            )?;
        }
        let mut request =
            serde_json::to_value(action).map_err(|e| HostError::new(e.to_string()))?;
        request["parameters"]["window_id"] = serde_json::json!(window_id.or(selection.as_deref()));
        self.invoke(
            request["operation"].as_str().expect("action operation"),
            request["parameters"].clone(),
        )
        .map(|_| ())
    }
    /// Grants exclusive manual ownership after releasing stale native transitions.
    async fn begin_surface_control(&self) -> HostResult<String> {
        let _selection = self
            .selection
            .lock()
            .map_err(|_| HostError::new("Linux selection lock is poisoned"))?;
        let mut control = self
            .control
            .lock()
            .map_err(|_| HostError::new("Linux input lock is poisoned"))?;
        if control.is_some() {
            return Err(HostError::new("UI_BUSY: Another page already controls this device"));
        }
        self.invoke("begin_surface_control", serde_json::json!({}))?;
        let id = uuid::Uuid::new_v4().to_string();
        *control = Some(id.clone());
        Ok(id)
    }
    /// Releases held input before returning ownership to automation.
    async fn end_surface_control(&self, control_id: &str) -> HostResult<()> {
        let mut control = self
            .control
            .lock()
            .map_err(|_| HostError::new("Linux input lock is poisoned"))?;
        if control.as_deref() != Some(control_id) {
            return Ok(());
        }
        let result = self
            .invoke(
                "interact_surface",
                serde_json::json!({"target_window_id":null,"inputs":[{"type":"release"}]}),
            )
            .map(|_| ());
        *control = None;
        result
    }
    /// Validates the viewer's exact lease before sending source-local input.
    async fn interact_surface(
        &self,
        control_id: &str,
        window_id: Option<&str>,
        inputs: &[UiSurfaceInput],
    ) -> HostResult<()> {
        let control = self
            .control
            .lock()
            .map_err(|_| HostError::new("Linux input lock is poisoned"))?;
        if control.as_deref() != Some(control_id) {
            return Err(HostError::new("This manual control lease has ended"));
        }
        self.invoke(
            "interact_surface",
            serde_json::json!({"target_window_id":window_id,"inputs":inputs}),
        )
        .map(|_| ())
    }
    /// Reads compressed native pixels independently of automation selection.
    async fn capture_surface(
        &self,
        window_id: Option<&str>,
        max_width: u32,
        quality: u8,
    ) -> HostResult<UiSurfaceFrame> {
        decode_surface_frame(&self.invoke("capture_surface", serde_json::json!({"target_window_id":window_id,"max_width":max_width,"quality":quality}))?)
    }
    /// Opens one native encoder under the shared desktop authorization owner.
    async fn open_surface_video(
        &self,
        window_id: Option<&str>,
        config: &UiVideoConfig,
    ) -> HostResult<UiVideoSession> {
        serde_json::from_value(self.invoke(
            "open_surface_video",
            serde_json::json!({"target_window_id":window_id,"config":config}),
        )?)
        .map_err(|e| HostError::new(e.to_string()))
    }
    /// Registers bounded delivery before allowing the native encoder to push output.
    async fn start_surface_video(&self, session_id: &str, sink: UiVideoSink) -> HostResult<()> {
        let id: u64 = session_id
            .parse()
            .map_err(|_| HostError::new("Invalid native video session ID"))?;
        let (send, receive) = flume::bounded::<VideoOutput>(4);
        let dispatch = {
            let slot = self
                .worker
                .lock()
                .map_err(|_| HostError::new("Linux provider lock is poisoned"))?;
            slot.as_ref()
                .ok_or_else(|| HostError::new("Linux desktop provider has ended"))?
                .dispatch
                .clone()
        };
        {
            let mut state = dispatch
                .lock()
                .map_err(|_| HostError::new("Linux provider dispatch is poisoned"))?;
            if state.videos.contains_key(&id) {
                return Err(HostError::new("Video already has a subscriber"));
            }
            state.videos.insert(id, send);
        }
        if let Err(error) = self.invoke(
            "start_surface_video",
            serde_json::json!({"session_id":session_id}),
        ) {
            dispatch
                .lock()
                .map_err(|_| HostError::new("Linux provider dispatch is poisoned"))?
                .videos
                .remove(&id);
            return Err(error);
        }
        let video_dispatch = Arc::clone(&dispatch);
        let scheduled = operit_host_native_common::NativeHostRuntimeTaskSchedulerHost::new()
            .scheduleHostRuntimeAsyncTask("linux-video-output", Box::new(move || Box::pin(async move {
            loop {
                let output = match receive.recv_async().await {
                    Ok(output) => output,
                    Err(_) => {
                        let error = video_dispatch.lock().ok().and_then(|state| state.failure.clone());
                        if let Some(error) = error {
                            sink(Err(HostError::new(error))).await;
                        }
                        break;
                    }
                };
                let result = output.map_err(HostError::new).and_then(|bytes| {
                    match operit_host_api::UiVideoWire::read_response(&mut bytes.as_slice())? {
                        operit_host_api::UiVideoWire::Response::Video(batch) => Ok(batch),
                        operit_host_api::UiVideoWire::Response::Control(value) => {
                            Err(HostError::new(
                                value["error"]
                                    .as_str()
                                    .unwrap_or("Unexpected native video control"),
                            ))
                        }
                    }
                });
                let failed = result.is_err();
                if !sink(result).await || failed {
                    break;
                }
            }
            if let Ok(mut state) = video_dispatch.lock() {
                state.videos.remove(&id);
            }
        })));
        if scheduled.is_err() {
            dispatch.lock().map_err(|_| HostError::new("Linux provider dispatch is poisoned"))?
                .videos.remove(&id);
        }
        scheduled
    }
    /// Applies encoder feedback independently of receiver output delivery.
    async fn update_surface_video(&self, session_id: &str, feedback: &UiVideoFeedback) -> HostResult<()> {
        self.invoke(
            "update_surface_video",
            serde_json::json!({"session_id":session_id,"feedback":feedback}),
        )
        .map(|_| ())
    }
    /// Joins the native encoder before removing its delivery registration.
    async fn close_surface_video(&self, session_id: &str) -> HostResult<()> {
        self.invoke(
            "close_surface_video",
            serde_json::json!({"session_id":session_id}),
        )?;
        if let Ok(slot) = self.worker.lock() {
            if let Some(worker) = slot.as_ref() {
                if let (Ok(id), Ok(mut state)) = (session_id.parse::<u64>(), worker.dispatch.lock())
                {
                    state.videos.remove(&id);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Constructs a native envelope with exact 64-bit request or subscription identity.
    fn frame(kind: u32, id: u64, payload: &[u8]) -> Vec<u8> {
        let mut bytes = b"OLU1".to_vec();
        bytes.extend(kind.to_le_bytes());
        bytes.extend(id.to_le_bytes());
        bytes.extend((payload.len() as u32).to_le_bytes());
        bytes.extend(payload);
        bytes
    }

    /// A full viewer queue must not prevent a following command reply from being dispatched.
    #[test]
    fn replies_remain_independent_of_video_consumption() {
        let video_id = u64::MAX;
        let request_id = 1u64 << 60;
        let (video_send, video_receive) = mpsc::sync_channel(4);
        let (reply_send, reply_receive) = mpsc::sync_channel(1);
        let mut state = Dispatch::default();
        state.videos.insert(video_id, video_send);
        state.requests.insert(request_id, reply_send);
        let state = Mutex::new(state);
        let mut bytes = Vec::new();
        for n in 0..4u8 {
            bytes.extend(frame(1, video_id, &[n]));
        }
        bytes.extend(frame(0, request_id, br#"{"result":{"ok":true}}"#));
        assert!(read_outputs(&mut bytes.as_slice(), &state).is_err());
        assert_eq!(reply_receive.recv().unwrap().unwrap()["ok"], true);
        for n in 0..4u8 {
            assert_eq!(video_receive.recv().unwrap().unwrap(), vec![n]);
        }
    }

    /// Native accessibility trees deeper than serde's generic limit retain their complete contents.
    #[test]
    fn complete_native_trees_and_errors_survive_dispatch() {
        let (send, receive) = mpsc::sync_channel(1);
        let mut state = Dispatch::default();
        state.requests.insert(1, send);
        let payload = format!("{{\"result\":{}1{}}}", "[".repeat(150), "]".repeat(150));
        let bytes = frame(0, 1, payload.as_bytes());
        assert!(read_outputs(&mut bytes.as_slice(), &Mutex::new(state)).is_err());
        let mut value = receive.recv().unwrap().unwrap();
        for _ in 0..150 {
            value = value[0].take();
        }
        assert_eq!(value, 1);
        let (send, receive) = mpsc::sync_channel(1);
        let mut state = Dispatch::default();
        state.requests.insert(2, send);
        let bytes = frame(0, 2, br#"{"error":"native capture denied"}"#);
        assert!(read_outputs(&mut bytes.as_slice(), &Mutex::new(state)).is_err());
        assert_eq!(
            receive.recv().unwrap().unwrap_err(),
            "native capture denied"
        );
    }

    /// Invalid native envelopes are rejected before allocating their declared payload size.
    #[test]
    fn rejects_invalid_and_truncated_envelopes() {
        let mut bytes = frame(0, 1, &[]);
        bytes[16..20].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(
            read_outputs(&mut bytes.as_slice(), &Mutex::new(Dispatch::default()))
                .unwrap_err()
                .contains("size")
        );
        let mut bytes = frame(3, 1, &[]);
        assert!(read_outputs(&mut bytes.as_slice(), &Mutex::new(Dispatch::default())).is_err());
        bytes = frame(0, 1, br#"{"result":true}"#);
        bytes.pop();
        assert!(read_outputs(&mut bytes.as_slice(), &Mutex::new(Dispatch::default())).is_err());
    }
}
