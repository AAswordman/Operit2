//! Device desktop/window artifacts use the existing target route and native UI Host.
use operit_host_api::HostManager::HostManager;
use operit_host_api::{
    HostRuntimeTaskSchedulerHost,
    UiAutomation::{UiAutomationHost, UiSurfaceInput, UiVideoConfig, UiVideoFeedback},
};
use operit_util::AppLogger::AppLogger;
use operit_util::stream::ReverseStream::ReverseStream;
use operit_plugin_sdk::javascript::JsToolCallResultData;
use operit_tools::tools::MossBrowserTool::{
    MAX_BROWSER_FRAME_BYTES, MossBrowserCommand, MossBrowserKey, MossBrowserStep,
};
use serde_json::json;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Weak, atomic::{AtomicBool, Ordering}};
use std::collections::{HashMap, VecDeque};
use operit_util::stream::Stream::{CollectFuture, Stream};
#[path = "DeviceVideoRate.rs"]
mod video_rate;
use video_rate::VideoRate;
#[path = "AgentSurface.rs"]
pub(crate) mod agent_surface;

/// The router supplies the authenticated peer before opening a Codex frame or input stream.
pub fn codexWindowAllowsPeer(key: &str, peer: &str) -> bool {
    agent_surface::allows_peer(key, peer)
}

/// Identifies a native window or display:<native display ID>; absence denotes the primary screen.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuntimeDeviceSurface {
    pub windowId: Option<String>,
    pub title: String,
    pub packageName: String,
    pub active: bool,
}

/// Carries compressed pixels and the exact coordinate space used by native input.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuntimeDeviceFrame {
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub sourceWidth: u32,
    pub sourceHeight: u32,
}

/// Describes an opened native H.264 video stream and its exact input geometry.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuntimeDeviceVideoSession {
    pub sessionId: String,
    pub codec: String,
    pub encoder: String,
    pub cursorMode: String,
    pub width: u32,
    pub height: u32,
    pub sourceWidth: u32,
    pub sourceHeight: u32,
}

/// Keeps one compressed access unit and its dependency/timing metadata together.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuntimeDeviceVideoPacket {
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
    pub ptsUs: u64,
    pub sequence: u64,
    pub keyFrame: bool,
}

/// Carries one subscription notification; compressed packets remain binary Link values.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuntimeDeviceVideoEvent {
    pub kind: String,
    pub session: Option<RuntimeDeviceVideoSession>,
    pub feedbackToken: Option<String>,
    pub packet: Option<RuntimeDeviceVideoPacket>,
    pub cursor: Option<RuntimeDeviceVideoCursor>,
    pub sourceWidth: u32,
    pub sourceHeight: u32,
    pub epoch: u64,
    pub thermalStatus: u32,
    pub error: Option<String>,
}

/// Shares cursor state independently of video prediction chains and input ownership.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuntimeDeviceVideoCursor {
    pub revision: u64,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub hotspotX: u32,
    pub hotspotY: u32,
    pub visible: bool,
    #[serde(with = "serde_bytes")]
    pub rgba: Vec<u8>,
    #[serde(with = "serde_bytes")]
    pub invert: Vec<u8>,
}

/// Reports native input retirement and viewer ceilings; the source adapts encoder bitrate.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuntimeDeviceVideoFeedback {
    pub ready: bool,
    pub retiredSequence: u64,
    pub decodedOutputs: u64,
    pub submittedOutputs: u64,
    pub coalescedOutputs: u64,
    pub decoderResets: u64,
    pub discardedOutputs: u64,
    pub decoderQueueMs: u32,
    pub requestKeyFrame: bool,
    pub fps: u32,
    pub bitrateKbps: u32,
}

/// Exposes native capture limits and keyboard behavior to every viewing platform.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RuntimeDeviceSurfaceCapabilities {
    pub maxFps: u32,
    pub physicalKeyboard: bool,
    pub systemKeys: Vec<String>,
    pub textMode: String,
}

/// Resolves native capabilities only on the device selected by the route annotation.
#[derive(Clone)]
pub struct RuntimeDeviceSurfaceService {
    browser: Option<Arc<dyn operit_host_api::BrowserAutomationHost>>,
    host: Option<Arc<dyn UiAutomationHost>>,
    scheduler: Option<Arc<dyn HostRuntimeTaskSchedulerHost>>,
}

/// Releases native input even when a routed invocation is cancelled while awaiting a batch.
struct ManualControlGuard {
    host: Arc<dyn UiAutomationHost>,
    scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
    control_id: Option<String>,
}

impl ManualControlGuard {
    /// Returns the active lease ID for native dispatch.
    fn id(&self) -> &str {
        self.control_id.as_deref().expect("active device control lease")
    }

    /// Ends the lease on the Host worker and disarms cancellation cleanup.
    async fn release(mut self) -> Result<(), String> {
        let id = self.control_id.take().expect("active device control lease");
        self.host.end_surface_control(&id).await.map_err(|error| error.message)
    }
}

impl Drop for ManualControlGuard {
    /// Schedules cleanup outside the coordination executor when the stream loses its owner.
    fn drop(&mut self) {
        let Some(control_id) = self.control_id.take() else { return };
        let host = self.host.clone();
        let _ = self.scheduler.scheduleHostRuntimeBlockingAsyncTask(
            "device-control-release",
            Box::new(move || Box::pin(async move {
                let _ = host.end_surface_control(&control_id).await;
            })),
        );
    }
}

const VIDEO_WINDOW_PACKETS: usize = 32;
const VIDEO_WINDOW_BYTES: usize = 4 * 1024 * 1024;

/// Retains only admitted access units, including those already queued in reliable Link transport.
struct VideoWindow {
    ready: bool,
    fps: u32,
    rate: VideoRate,
    last_sent: u64,
    retired: u64,
    bytes: usize,
    outstanding: VecDeque<(u64, usize)>,
    decoder_resets: u64,
    discarded_outputs: u64,
}

impl VideoWindow {
    /// Keeps bitrate adaptation in the source session alongside its existing credit window.
    fn new(bitrate_kbps: u32, now_ms: u64) -> Self {
        Self { ready: false, fps: 0, rate: VideoRate::new(bitrate_kbps, now_ms),
            last_sent: 0, retired: 0, bytes: 0, outstanding: VecDeque::new(), decoder_resets: 0, discarded_outputs: 0 }
    }

    /// Releases credits exactly once and rejects progress for packets that were never admitted.
    fn retire(&mut self, sequence: u64, now_ms: u64) -> Result<(), String> {
        if sequence <= self.retired { self.rate.tick(now_ms); return Ok(()); }
        if !self.outstanding.iter().any(|(sent, _)| *sent == sequence) {
            return Err("Video feedback acknowledges an unsent packet".into());
        }
        while self.outstanding.front().is_some_and(|(sent, _)| *sent <= sequence) {
            self.bytes -= self.outstanding.pop_front().expect("front exists").1;
        }
        self.retired = sequence;
        self.rate.acknowledged(sequence, now_ms);
        Ok(())
    }

    /// Keeps enough credits for the settled path while refusing to absorb a growing queue.
    fn full(&self) -> bool {
        self.outstanding.len() >= self.rate.window_packets(self.fps).min(VIDEO_WINDOW_PACKETS)
            || self.bytes >= VIDEO_WINDOW_BYTES
    }

    /// Reserves both frame and byte credits before a packet enters any Link queue.
    fn admit(&mut self, sequence: u64, bytes: usize, now_ms: u64) -> Result<bool, String> {
        if bytes == 0 || bytes > VIDEO_WINDOW_BYTES || sequence <= self.last_sent {
            return Err("Invalid or oversized native video packet".into());
        }
        if !self.ready || self.full() || self.bytes + bytes > VIDEO_WINDOW_BYTES { return Ok(false); }
        self.outstanding.push_back((sequence, bytes));
        self.last_sent = sequence;
        self.bytes += bytes;
        self.rate.sent(sequence, now_ms);
        Ok(true)
    }
}

/// Shares bounded feedback state across separately constructed route facades.
struct VideoSubscriptionState {
    host: Weak<dyn UiAutomationHost>,
    token: String,
    window: tokio::sync::Mutex<VideoWindow>,
    controls: tokio::sync::Mutex<()>,
    writer: AtomicBool,
    closed: AtomicBool,
    changed: tokio::sync::Notify,
    ended: tokio::sync::Notify,
}

static VIDEO_SESSIONS: arc_swap::ArcSwapOption<HashMap<String, Arc<VideoSubscriptionState>>> =
    arc_swap::ArcSwapOption::const_empty();

/// Couples native ownership to cancellation, including cancellation during a scheduled open.
struct VideoSubscriptionGuard {
    service: RuntimeDeviceSurfaceService,
    session: RuntimeDeviceVideoSession,
    state: Arc<VideoSubscriptionState>,
}

impl Drop for VideoSubscriptionGuard {
    /// Removes feedback authority synchronously and releases the native lifetime on Host capacity.
    fn drop(&mut self) {
        self.state.closed.store(true, Ordering::Release);
        self.state.changed.notify_waiters();
        self.state.ended.notify_one();
        VIDEO_SESSIONS.rcu(|current| {
            let Some(registry) = current else { return None; };
            if !registry.get(&self.session.sessionId).is_some_and(|state| Arc::ptr_eq(state, &self.state)) {
                return current.clone();
            }
            let mut updated = (**registry).clone();
            updated.remove(&self.session.sessionId);
            Some(Arc::new(updated))
        });
        let (Some(host), Some(scheduler)) = (self.service.host.clone(), self.service.scheduler.clone()) else { return };
        let id = self.session.sessionId.clone();
        let _ = scheduler.scheduleHostRuntimeBlockingAsyncTask("device-video-close", Box::new(move || Box::pin(async move { let _ = host.close_surface_video(&id).await; })));
    }
}

/// Ends video when the independent feedback input closes or is cancelled.
struct VideoFeedbackGuard(Arc<VideoSubscriptionState>);
impl Drop for VideoFeedbackGuard {
    /// Wakes credit waits so disconnected viewers cannot retain a stalled session.
    fn drop(&mut self) {
        self.0.closed.store(true, Ordering::Release);
        self.0.changed.notify_one();
    }
}

/// Opens a separate native session for each collection through the existing Watch route.
pub struct RuntimeDeviceVideoStream {
    service: RuntimeDeviceSurfaceService,
    window_id: Option<String>,
    config: UiVideoConfig,
}

impl RuntimeDeviceVideoEvent {
    /// Constructs bounded metadata without embedding empty packet allocations.
    fn metadata(kind: &str) -> Self {
        Self { kind: kind.into(), session: None, feedbackToken: None, packet: None, cursor: None,
            sourceWidth: 0, sourceHeight: 0, epoch: 0, thermalStatus: 0, error: None }
    }
}

impl RuntimeDeviceVideoStream {
    /// Waits for decoder readiness and enforces admission before every access-unit emission.
    async fn collect_video(&self, collector: &mut dyn FnMut(RuntimeDeviceVideoEvent)) -> Result<(), String> {
        validate_video_budget(self.config.max_width, self.config.fps, self.config.bitrate_kbps)?;
        let service = self.service.clone();
        let config = self.config.clone();
        let window_id = self.window_id.clone();
        let owner = self.service.clone();
        let scheduler = self.service.scheduler.as_ref().ok_or("This device has no Host task scheduler")?;
        let opened_ms = scheduler.monotonicTimeMillis().map_err(|error| error.message)?;
        let guard = service.execute(move |host| async move {
            let session = host.open_surface_video(window_id.as_deref(), &config).await.map_err(|error| error.message)?;
            let state = Arc::new(VideoSubscriptionState {
                host: Arc::downgrade(&host), token: uuid::Uuid::new_v4().to_string(),
                window: tokio::sync::Mutex::new(VideoWindow::new(config.bitrate_kbps, opened_ms)), controls: tokio::sync::Mutex::new(()), writer: AtomicBool::new(false),
                closed: AtomicBool::new(false), changed: tokio::sync::Notify::new(), ended: tokio::sync::Notify::new(),
            });
            let guard = VideoSubscriptionGuard { service: owner, session: RuntimeDeviceVideoSession {
                sessionId: session.session_id, codec: session.codec, encoder: session.encoder, cursorMode: session.cursor_mode,
                width: session.width, height: session.height, sourceWidth: session.source_width, sourceHeight: session.source_height,
            }, state };
            VIDEO_SESSIONS.rcu(|current| {
                let mut registry = current.as_deref().cloned().unwrap_or_default();
                registry.insert(guard.session.sessionId.clone(), guard.state.clone());
                Some(Arc::new(registry))
            });
            Ok(guard)
        }).await?;
        let mut opened = RuntimeDeviceVideoEvent::metadata("opened");
        opened.session = Some(guard.session.clone());
        opened.feedbackToken = Some(guard.state.token.clone());
        collector(opened);
        loop {
            let changed = guard.state.changed.notified();
            if guard.state.closed.load(Ordering::Acquire) { return Ok(()); }
            if guard.state.window.lock().await.ready { break; }
            tokio::select! {
                _ = changed => {},
                _ = scheduler.waitForHostRuntimeDelay(10000) => return Err("Video decoder readiness timed out".into()),
            }
        }
        let (send, mut output) = tokio::sync::mpsc::channel(1);
        let id = guard.session.sessionId.clone();
        self.service.execute(move |host| async move {
            host.start_surface_video(&id, Arc::new(move |batch| {
                let send = send.clone();
                Box::pin(async move { send.send(batch).await.is_ok() })
            })).await.map_err(|error| error.message)
        }).await?;
        let mut reset_after_epoch = None;
        loop {
            let changed = guard.state.changed.notified();
            if guard.state.closed.load(Ordering::Acquire) { return Ok(()); }
            let batch = tokio::select! {
                _ = changed => continue,
                result = output.recv() => result.ok_or("Native video output closed")?.map_err(|error| error.message)?,
            };
            if let Some(cursor) = batch.cursor {
                let mut event = RuntimeDeviceVideoEvent::metadata("cursor");
                event.cursor = Some(RuntimeDeviceVideoCursor { revision: cursor.revision, x: cursor.x, y: cursor.y,
                    width: cursor.width, height: cursor.height, hotspotX: cursor.hotspot_x, hotspotY: cursor.hotspot_y,
                    visible: cursor.visible, rgba: cursor.rgba, invert: cursor.invert });
                collector(event);
            }
            if let Some(epoch) = reset_after_epoch {
                if batch.epoch <= epoch { continue; }
                reset_after_epoch = None;
            }
            for packet in batch.packets {
                let waiting_since = scheduler.monotonicTimeMillis().map_err(|error| error.message)?;
                let mut stale = false;
                loop {
                    let changed = guard.state.changed.notified();
                    if guard.state.closed.load(Ordering::Acquire) { return Ok(()); }
                    let now_ms = scheduler.monotonicTimeMillis().map_err(|error| error.message)?;
                    if guard.state.window.lock().await.admit(packet.sequence, packet.data.len(), now_ms)? { break; }
                    let elapsed = now_ms.saturating_sub(waiting_since);
                    if elapsed >= 200 { stale = true; break; }
                    tokio::select! {
                        _ = changed => {},
                        result = scheduler.waitForHostRuntimeDelay(200 - elapsed) => { result.map_err(|error| error.message)?; },
                    }
                }
                if stale {
                    // Discard only unsent work; already admitted reliable bytes retain their credits.
                    self.service.update_video_encoder(&guard.state, &guard.session.sessionId, true, true).await?;
                    reset_after_epoch = Some(batch.epoch);
                    break;
                }
                let mut event = RuntimeDeviceVideoEvent::metadata("packet");
                event.packet = Some(RuntimeDeviceVideoPacket { data: packet.data, ptsUs: packet.pts_us, sequence: packet.sequence, keyFrame: packet.key_frame });
                event.sourceWidth = batch.source_width; event.sourceHeight = batch.source_height;
                event.epoch = batch.epoch; event.thermalStatus = batch.thermal_status;
                collector(event);
                let full = guard.state.window.lock().await.full();
                if full { self.service.update_video_encoder(&guard.state, &guard.session.sessionId, false, false).await?; }
            }
        }
    }
}

impl Stream for RuntimeDeviceVideoStream {
    type Item = RuntimeDeviceVideoEvent;
    /// Collects the cold subscription until cancellation, native failure, or feedback completion.
    fn collect<'a>(&'a mut self, collector: &'a mut dyn FnMut(Self::Item)) -> CollectFuture<'a> {
        Box::pin(async move {
            if let Err(error) = self.collect_video(collector).await {
                let mut event = RuntimeDeviceVideoEvent::metadata("failed"); event.error = Some(error); collector(event);
            }
        })
    }
}

impl RuntimeDeviceSurfaceService {
    /// Serializes Host controls and computes pause state after acquiring ownership to avoid stale resumes.
    async fn update_video_encoder(&self, state: &VideoSubscriptionState, session_id: &str, discard_pending: bool, request_key_frame: bool) -> Result<(), String> {
        let _control = state.controls.lock().await;
        let feedback = {
            let mut window = state.window.lock().await;
            let now = self.scheduler.as_ref().ok_or("Host scheduler is not installed")?.monotonicTimeMillis().map_err(|error| error.message)?;
            window.rate.tick(now);
            UiVideoFeedback { acknowledged_sequence: window.retired, request_key_frame, discard_pending,
                paused: !window.ready || window.full(), fps: window.fps, bitrate_kbps: window.rate.bitrate() }
        };
        let id = session_id.to_owned();
        self.execute(move |host| async move { host.update_surface_video(&id, &feedback).await.map_err(|error| error.message) }).await
    }

    /// Creates a cold owner-routed subscription; native capture belongs to its collection lifetime.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute", stream)]
    pub fn watchDeviceVideo(&self, windowId: Option<String>, maxWidth: u32, fps: u32, bitrateKbps: u32, targetNodeId: Option<String>) -> RuntimeDeviceVideoStream {
        let _ = targetNodeId;
        RuntimeDeviceVideoStream { service: self.clone(), window_id: windowId, config: UiVideoConfig { max_width: maxWidth, fps, bitrate_kbps: bitrateKbps } }
    }

    /// Binds one authenticated feedback writer to this viewer's subscription and native encoder.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn submitDeviceVideoFeedback(&self, sessionId: String, feedbackToken: String, mut feedback: ReverseStream<crate::services::RuntimeDeviceSurfaceService::RuntimeDeviceVideoFeedback>, targetNodeId: Option<String>) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let _ = targetNodeId;
        let service = self.clone();
        async move {
            let state = VIDEO_SESSIONS.load().as_ref().and_then(|registry| registry.get(&sessionId).cloned()).ok_or("Video subscription has ended")?;
            let host = service.host.as_ref().ok_or("This device has no system UI provider")?;
            if state.token != feedbackToken || !state.host.ptr_eq(&Arc::downgrade(host)) {
                return Err("Video feedback does not belong to this subscription".into());
            }
            state.writer.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).map_err(|_| "Video feedback already has a writer")?;
            let _writer = VideoFeedbackGuard(state.clone());
            loop {
                let ended = state.ended.notified();
                if state.closed.load(Ordering::Acquire) { return Ok(()); }
                let update = tokio::select! {
                    _ = ended => return Ok(()),
                    update = feedback.recv() => match update { Some(update) => update, None => return Ok(()) },
                };
                validate_video_budget(640, update.fps, update.bitrateKbps)?;
                let now_ms = service.scheduler.as_ref().ok_or("This device has no Host task scheduler")?
                    .monotonicTimeMillis().map_err(|error| error.message)?;
                let (previous_bitrate, bitrate_kbps) = {
                    let mut window = state.window.lock().await;
                    let previous = window.rate.bitrate();
                    window.rate.set_limit(update.bitrateKbps);
                    if update.decoderResets < window.decoder_resets || update.discardedOutputs < window.discarded_outputs {
                        return Err("Decoder health counters moved backwards".into());
                    }
                    if update.decoderResets > window.decoder_resets || update.discardedOutputs > window.discarded_outputs {
                        window.rate.decoder_overload(now_ms);
                    }
                    window.decoder_resets = update.decoderResets;
                    window.discarded_outputs = update.discardedOutputs;
                    window.retire(update.retiredSequence, now_ms)?;
                    window.ready |= update.ready;
                    window.fps = update.fps;
                    (previous, window.rate.bitrate())
                };
                if bitrate_kbps != previous_bitrate {
                    AppLogger::i("DeviceSurface", &format!("video.bitrate session={sessionId} targetKbps={bitrate_kbps} capKbps={}", update.bitrateKbps));
                }
                state.changed.notify_one();
                service.update_video_encoder(&state, &sessionId, false, update.requestKeyFrame).await?;
            }
        }
    }
    /// Reads native capabilities through the same target route as frames and input.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn deviceSurfaceCapabilities(
        &self,
        targetNodeId: Option<String>,
    ) -> impl std::future::Future<Output = Result<RuntimeDeviceSurfaceCapabilities, String>> + 'static
    {
        let _ = targetNodeId;
        let service = self.clone();
        async move {
            service
                .execute(|host| async move {
                    let caps = host.surface_capabilities().await.map_err(|e| e.message)?;
                    Ok(RuntimeDeviceSurfaceCapabilities {
                        maxFps: caps.max_fps,
                        physicalKeyboard: caps.physical_keyboard,
                        systemKeys: caps.system_keys,
                        textMode: caps.text_mode,
                    })
                })
                .await
        }
    }
    /// Constructs a facade without requiring the viewing device to own a UI provider.
    pub fn getInstance(context: &HostManager) -> Self {
        Self {
            browser: context.managedBrowserHost.clone(),
            host: context.uiAutomationHost.clone(),
            scheduler: context.hostRuntimeTaskSchedulerHost.clone(),
        }
    }

    /// Runs a bounded batch on one live Chrome window using the existing native input lease.
    pub(crate) async fn executeMossBrowserWindow(
        &self,
        command: MossBrowserCommand,
    ) -> Result<JsToolCallResultData, String> {
        command.validate()?;
        let scheduler = self.scheduler.clone().ok_or("This device has no Host scheduler")?;
        // Dropping the routed request stops the batch between native operations.
        let (_caller, mut cancelled) = tokio::sync::oneshot::channel::<()>();
        self.execute(move |host| async move {
            let windows = host.list_surface_windows().await.map_err(|error| error.message)?;
            let browsers = windows.into_iter().filter(|window| {
                !window.is_minimized && matches!(
                    window.package_name.trim().to_ascii_lowercase().as_str(),
                    "chrome" | "google-chrome" | "google-chrome-stable"
                        | "chromium" | "chromium-browser" | "chrome for testing"
                )
            });
            let browsers = browsers.collect::<Vec<_>>();
            let MossBrowserCommand::Run { window_id, steps, capture } = command else {
                let windows = browsers.iter().map(|window| json!({
                    "window_id": window.window_id,
                    "title": window.title,
                    "active": window.is_active,
                })).collect::<Vec<_>>();
                return Ok(JsToolCallResultData::Value(json!({"windows": windows})));
            };
            let window_id = match window_id {
                Some(window_id) => {
                    if !browsers.iter().any(|window| window.window_id == window_id) {
                        return Err("The selected Chrome or Chromium window is no longer available".into());
                    }
                    window_id
                }
                None => {
                    if browsers.is_empty() {
                        return Err("No Chrome or Chromium window is available on the device".into());
                    }
                    let active = browsers.iter().filter(|window| window.is_active).collect::<Vec<_>>();
                    if active.len() == 1 {
                        active[0].window_id.clone()
                    } else if browsers.len() == 1 {
                        browsers[0].window_id.clone()
                    } else {
                        return Err("Specify window_id because the device has multiple Chrome or Chromium windows".into());
                    }
                }
            };
            let lease = if steps.is_empty() {
                None
            } else {
                require_browser_caller(&mut cancelled)?;
                let control_id = host.begin_surface_control().await.map_err(|error| error.message)?;
                Some(ManualControlGuard {
                    host: host.clone(),
                    scheduler: scheduler.clone(),
                    control_id: Some(control_id),
                })
            };
            let execution = async {
                if let Some(lease) = &lease {
                    let geometry = if steps.iter().any(|step| matches!(step, MossBrowserStep::Click { .. })) {
                        let frame = host.capture_surface(Some(&window_id), 320, 20)
                            .await.map_err(|error| error.message)?;
                        if frame.source_width == 0 || frame.source_height == 0 {
                            return Err("The browser window has no usable input dimensions".into());
                        }
                        Some((frame.source_width, frame.source_height))
                    } else {
                        None
                    };
                    let mut index = 0;
                    while index < steps.len() {
                        require_browser_caller(&mut cancelled)?;
                        if let MossBrowserStep::Wait { ms } = &steps[index] {
                            let action = tokio::select! {
                                biased;
                                _ = &mut cancelled => Err("The browser request was cancelled".into()),
                                result = scheduler.waitForHostRuntimeDelay(u64::from(*ms)) => {
                                    result.map_err(|error| error.message)
                                }
                            };
                            action.map_err(|error| format!(
                                "Browser step {} failed after {} completed steps: {error}",
                                index + 1, index
                            ))?;
                            index += 1;
                            continue;
                        }
                        let start = index;
                        let mut inputs = Vec::new();
                        while index < steps.len() && !matches!(steps[index], MossBrowserStep::Wait { .. }) {
                            inputs.extend(browser_step_inputs(&steps[index], geometry)?);
                            index += 1;
                        }
                        host.interact_surface(lease.id(), Some(&window_id), &inputs)
                            .await
                            .map_err(|error| format!(
                                "Browser steps {}-{} failed after {} completed steps: {}",
                                start + 1, index, start, error.message
                            ))?;
                    }
                }
                require_browser_caller(&mut cancelled)?;
                if capture.is_some() {
                    let frame = host.capture_surface(Some(&window_id), 1280, 82)
                        .await.map_err(|error| format!(
                            "Browser screenshot failed after {} completed steps: {}", steps.len(), error.message
                        ))?;
                    if frame.bytes.len() > MAX_BROWSER_FRAME_BYTES {
                        return Err(format!("Browser screenshot exceeds 1 MiB after {} completed steps", steps.len()));
                    }
                    return Ok(JsToolCallResultData::Binary(frame.bytes));
                }
                Ok(JsToolCallResultData::Value(json!({"completedSteps": steps.len()})))
            }.await;
            if let Some(lease) = lease {
                let release = lease.release().await;
                return match execution {
                    Ok(output) => release.map(|()| output),
                    Err(error) => Err(error),
                };
            }
            execution
        }).await
    }

    /// Runs blocking native work on Host execution capacity, outside the Core chat lock.
    async fn execute<T: Send + 'static, F: std::future::Future<Output = Result<T, String>> + 'static>(
        &self,
        task: impl FnOnce(Arc<dyn UiAutomationHost>) -> F + Send + 'static,
    ) -> Result<T, String> {
        let host = self
            .host
            .clone()
            .ok_or("This device has no system UI provider")?;
        let scheduler = self
            .scheduler
            .as_ref()
            .ok_or("This device has no Host task scheduler")?;
        let (send, receive) = tokio::sync::oneshot::channel();
        scheduler
            .scheduleHostRuntimeBlockingAsyncTask(
                "device-surface",
                Box::new(move || Box::pin(async move {
                    let _ = send.send(task(host).await);
                })),
            )
            .map_err(|e| e.message)?;
        receive
            .await
            .map_err(|_| "Device surface task was interrupted".to_string())?
    }

    /// Discovers native targets without focusing windows or altering automation selection.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn listDeviceSurfaces(
        &self,
        targetNodeId: Option<String>,
    ) -> impl std::future::Future<Output = Result<Vec<RuntimeDeviceSurface>, String>> + 'static
    {
        let _ = targetNodeId;
        let service = self.clone();
        async move {
            service
                .execute(|host| async move {
                    let displays = host.list_displays().await.map_err(|e| e.message)?;
                    let windows = host.list_surface_windows().await.map_err(|e| e.message)?;
                    let mut displays = displays;
                    displays.sort_by_key(|display| !display.is_primary);
                    let mut result: Vec<_> = displays.into_iter().enumerate().map(|(index, display)| RuntimeDeviceSurface {
                        windowId: if display.is_primary { None } else { Some(format!("display:{}", display.display_id)) },
                        title: format!("{} · {} ({} × {})",
                            if display.is_primary { "主屏幕".to_string() } else { format!("屏幕 {}", index + 1) },
                            display.title, display.width, display.height),
                        packageName: String::new(),
                        active: false,
                    }).collect();
                    result.extend(windows.into_iter().map(|w| RuntimeDeviceSurface {
                        windowId: Some(w.window_id),
                        title: w.title,
                        packageName: w.package_name,
                        active: w.is_active,
                    }));
                    Ok(result)
                })
                .await
        }
    }

    /// Captures exactly one compressed frame; callers request another after decoding it.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn captureDeviceFrame(
        &self,
        windowId: Option<String>,
        maxWidth: u32,
        quality: u8,
        targetNodeId: Option<String>,
    ) -> impl std::future::Future<Output = Result<RuntimeDeviceFrame, String>> + 'static {
        let service = self.clone();
        async move {
            if !(320..=3840).contains(&maxWidth) || !(20..=95).contains(&quality) {
                return Err("Device frame width must be 320..3840 and JPEG quality 20..95".into());
            }
            if let Some(tab) = windowId.as_deref().and_then(|id| id.strip_prefix("moss-tab:")) {
                if tab.is_empty() || tab.len() > 128 || !tab.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
                    return Err("Invalid Moss browser target".into());
                }
                let host = service.browser.as_ref().ok_or("Chrome is unavailable on this device.")?;
                let reply = host.executeBrowserTool(operit_host_api::BrowserAutomationRequest {
                    requestId: uuid::Uuid::new_v4().to_string(),
                    toolName: "moss_browser".into(),
                    parametersJson: json!({"kind":"preview","window_id":tab,"steps":[]}).to_string(),
                }).await.map_err(|error| {
                    if error.kind == operit_host_api::HostErrorKind::NotFound {
                        // Existing generated callers receive String errors without Host kinds.
                        return "MOSS_BROWSER_TAB_CLOSED".into();
                    }
                    error.message
                })?;
                let value: serde_json::Value = serde_json::from_str(&reply.output).map_err(|e| e.to_string())?;
                if value["windowId"] != tab { return Err("Browser tab changed.".into()); }
                let data = operit_tools::tools::MossBrowserTool::decode_frame(
                    value["jpeg"].as_str().ok_or("Missing browser preview")?)?;
                let (width, height) = operit_tools::tools::MossBrowserTool::frame_size(&data)?;
                return Ok(RuntimeDeviceFrame { data, width, height, sourceWidth: width, sourceHeight: height });
            }
            let target = agent_surface::Target::resolve(windowId, service.host.as_ref())?;
            service
                .execute(move |host| async move {
                    let window_id = target.native_id()?;
                    let frame = host
                        .capture_surface(window_id.as_deref(), maxWidth, quality).await
                        .map_err(|error| {
                            AppLogger::e(
                                "DeviceSurface",
                                &format!("capture.failed target={targetNodeId:?} window={:?} error={}", target.label(), error.message),
                            );
                            error.message
                        })?;
                    target.ensure_live()?;
                    Ok(RuntimeDeviceFrame {
                        data: frame.bytes,
                        width: frame.width,
                        height: frame.height,
                        sourceWidth: frame.source_width,
                        sourceHeight: frame.source_height,
                    })
                })
                .await
        }
    }

    /// Consumes a caller-owned input stream and releases held input when it disconnects.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn submitDeviceInputs(
        &self,
        windowId: Option<String>,
        mut batches: ReverseStream<Vec<u8>>,
        targetNodeId: Option<String>,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let _ = targetNodeId;
        let service = self.clone();
        async move {
            let target = agent_surface::Target::resolve(windowId, service.host.as_ref())?;
            let windowId = target.label();
            AppLogger::i("DeviceSurface", &format!("input.open window={windowId:?}"));
            let scheduler = service
                .scheduler
                .clone()
                .ok_or("This device has no Host scheduler")?;
            let control_scheduler = scheduler.clone();
            let guard = service
                .execute(move |host| async move {
                    let control_id = host.begin_surface_control().await.map_err(|e| e.message)?;
                    Ok(ManualControlGuard {
                        host,
                        scheduler: control_scheduler,
                        control_id: Some(control_id),
                    })
                })
                .await
                .map_err(|error| {
                    AppLogger::e(
                        "DeviceSurface",
                        &format!("input.open_failed window={windowId:?} error={error}"),
                    );
                    error
                })?;
            AppLogger::i(
                "DeviceSurface",
                &format!("input.lease window={windowId:?} control={}", guard.id()),
            );
            let mut batch_number = 0u64;
            let mut motion_log = None;
            let result = async {
                let expired = target.expired();
                tokio::pin!(expired);
                loop {
                    let batch = tokio::select! {
                        batch = batches.recv() => match batch { Some(data) => data, None => break },
                        _ = &mut expired => return Err("Codex desktop access ended.".to_string()),
                    };
                    if batch.len() > 65536 {
                        return Err("Device input batch exceeds 64 KiB".to_string());
                    }
                    let mut inputs: Vec<UiSurfaceInput> =
                        rmp_serde::from_slice(&batch).map_err(|e| e.to_string())?;
                    let mut queued_batches = 1u64;
                    while let Ok(next_batch) = batches.try_recv() {
                        if next_batch.len() > 65536 {
                            return Err("Device input batch exceeds 64 KiB".to_string());
                        }
                        let next_inputs: Vec<UiSurfaceInput> =
                            rmp_serde::from_slice(&next_batch).map_err(|e| e.to_string())?;
                        if inputs.len() + next_inputs.len() > 128 {
                            return Err("Device input batch exceeds 128 events".to_string());
                        }
                        inputs.extend(next_inputs);
                        queued_batches += 1;
                    }
                    if inputs.is_empty() {
                        continue;
                    }
                    validate_inputs(&inputs)?;
                    if matches!(&target, agent_surface::Target::Agent(_))
                        && inputs.iter().any(|i| matches!(i, UiSurfaceInput::Action { .. })) {
                        return Err("Codex window input requires pointer, scroll, key or text events.".to_string());
                    }
                    batch_number += queued_batches;
                    let transitions = inputs.iter().any(|input| {
                        !matches!(input, UiSurfaceInput::Pointer { phase, .. } if phase == "move")
                    });
                    let started = scheduler.monotonicTimeMillis().map_err(|error| error.message)?;
                    let trace = transitions
                        || motion_log.is_none_or(|last| started.saturating_sub(last) >= 1000);
                    if trace {
                        AppLogger::i(
                            "DeviceSurface",
                            &format!("input.dispatch window={windowId:?} batch={batch_number} queued={queued_batches} events={}", inputs.len()),
                        );
                        motion_log = Some(started);
                    }
                    let target = target.clone();
                    let control_id = guard.id().to_owned();
                    service
                        .execute(move |host| async move {
                            let native = target.native_id()?;
                            host.interact_surface(&control_id, native.as_deref(), &inputs).await
                                .map_err(|e| e.message)
                        })
                        .await?;
                    if trace {
                        let elapsed = scheduler.monotonicTimeMillis()
                            .map_err(|error| error.message)?.saturating_sub(started);
                        AppLogger::i(
                            "DeviceSurface",
                            &format!("input.accepted window={windowId:?} batch={batch_number} elapsedMs={elapsed}"),
                        );
                    }
                }
                Ok(())
            }
            .await;
            if let Err(error) = &result {
                AppLogger::e(
                    "DeviceSurface",
                    &format!("input.failed window={windowId:?} batch={batch_number} error={error}"),
                );
            }
            let release = service.execute(move |_| guard.release()).await;
            AppLogger::i(
                "DeviceSurface",
                &format!("input.closed window={windowId:?} batches={batch_number} release={release:?}"),
            );
            result.and(release)
        }
    }
}

fn require_browser_caller(cancelled: &mut tokio::sync::oneshot::Receiver<()>) -> Result<(), String> {
    match cancelled.try_recv() {
        Err(tokio::sync::oneshot::error::TryRecvError::Empty) => Ok(()),
        _ => Err("The browser request was cancelled".into()),
    }
}

fn browser_step_inputs(
    step: &MossBrowserStep,
    geometry: Option<(u32, u32)>,
) -> Result<Vec<UiSurfaceInput>, String> {
    Ok(match step {
        MossBrowserStep::Click { x, y } => {
            let (width, height) = geometry.ok_or("Missing browser window input dimensions")?;
            ["down", "up"].into_iter().map(|phase| UiSurfaceInput::Pointer {
                x: (*x * f64::from(width)).floor(),
                y: (*y * f64::from(height)).floor(),
                phase: phase.into(),
                button: 0,
            }).collect()
        }
        MossBrowserStep::Type { text } => vec![UiSurfaceInput::Text { text: text.clone() }],
        MossBrowserStep::Navigate { url } => {
            let address_bar = browser_step_inputs(
                &MossBrowserStep::Key { key: MossBrowserKey::AddressBar },
                geometry,
            )?;
            let select_all = browser_step_inputs(
                &MossBrowserStep::Key { key: MossBrowserKey::SelectAll },
                geometry,
            )?;
            let enter = browser_step_inputs(
                &MossBrowserStep::Key { key: MossBrowserKey::Enter },
                geometry,
            )?;
            address_bar
                .into_iter()
                .chain(select_all)
                .chain([UiSurfaceInput::Text { text: url.clone() }])
                .chain(enter)
                .collect()
        }
        MossBrowserStep::Key { key } => {
            let (usage, modifier) = match key {
                MossBrowserKey::Enter => (40, None),
                MossBrowserKey::Tab => (43, None),
                MossBrowserKey::Escape => (41, None),
                MossBrowserKey::Backspace => (42, None),
                MossBrowserKey::AddressBar => (15, Some(224)),
                MossBrowserKey::SelectAll => (4, Some(224)),
            };
            modifier.into_iter().chain([usage]).map(|usage| UiSurfaceInput::Key { usage, down: true })
                .chain([usage].into_iter().chain(modifier).map(|usage| UiSurfaceInput::Key { usage, down: false }))
                .collect()
        }
        MossBrowserStep::Open | MossBrowserStep::Snapshot => return Err("This action requires a managed browser".into()),
        MossBrowserStep::Wait { .. } => return Err("A wait has no native input".into()),
    })
}

/// Rejects budgets outside the native resource and bandwidth limits before allocation.
fn validate_video_budget(width: u32, fps: u32, bitrate: u32) -> Result<(), String> {
    if !(320..=3840).contains(&width) || !(1..=120).contains(&fps) || !(256..=50000).contains(&bitrate) {
        return Err("Video width must be 320..3840, FPS 1..120 and bitrate 256..50000 kbps".into());
    }
    Ok(())
}

/// Rejects malformed input before it crosses the platform provider boundary.
fn validate_inputs(inputs: &[UiSurfaceInput]) -> Result<(), String> {
    for input in inputs {
        match input {
            UiSurfaceInput::Pointer {
                x,
                y,
                phase,
                button,
            } => {
                if !x.is_finite()
                    || !y.is_finite()
                    || *x < 0.0
                    || *y < 0.0
                    || *x > 32768.0
                    || *y > 32768.0
                    || *button > 2
                    || !matches!(phase.as_str(), "move" | "down" | "up")
                {
                    return Err("Invalid device pointer input".into());
                }
            }
            UiSurfaceInput::Scroll { x, y, dx, dy } => {
                if [x, y, dx, dy]
                    .iter()
                    .any(|v| !v.is_finite() || v.abs() > 32768.0)
                {
                    return Err("Invalid device scroll input".into());
                }
            }
            UiSurfaceInput::Key { usage, .. } if !(4..=231).contains(usage) => {
                return Err("Invalid USB HID keyboard usage".into())
            }
            UiSurfaceInput::Text { text } if text.len() > 16384 => {
                return Err("Device text exceeds 16 KiB".into())
            }
            UiSurfaceInput::Action {
                action: operit_host_api::UiAutomation::UiAction::FocusWindow { .. },
            } => return Err("A device input stream cannot change its target".into()),
            UiSurfaceInput::Action { action } => {
                use operit_host_api::UiAutomation::UiAction;
                match action {
                    UiAction::Tap { x, y } | UiAction::LongPress { x, y } => {
                        if [x, y]
                            .iter()
                            .any(|v| !v.is_finite() || **v < 0.0 || **v > 32768.0)
                        {
                            return Err("Invalid device action coordinates".into());
                        }
                    }
                    UiAction::Scroll { x, y, .. } => {
                        if x.is_some() != y.is_some() || x.iter().chain(y.iter())
                            .any(|v| !v.is_finite() || !(0.0..=32768.0).contains(v)) {
                            return Err("Invalid device scroll coordinates".into());
                        }
                    }
                    UiAction::Swipe {
                        start_x,
                        start_y,
                        end_x,
                        end_y,
                        duration,
                    } => {
                        if !(1..=60000).contains(duration)
                            || [start_x, start_y, end_x, end_y]
                                .iter()
                                .any(|v| !v.is_finite() || **v < 0.0 || **v > 32768.0)
                        {
                            return Err("Invalid device swipe coordinates or duration".into());
                        }
                    }
                    UiAction::SetInputText { text, .. } if text.len() > 16384 => {
                        return Err("Device text exceeds 16 KiB".into())
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_host_api::{
        HostError, HostResult,
        UiAutomation::{UiAction, UiPage, UiWindow},
    };
    use operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    };

    #[derive(Default)]
    struct TestUiHost {
        controlled: AtomicBool,
        began: tokio::sync::Notify,
        ended: tokio::sync::Notify,
        targets: Mutex<Vec<Option<String>>>,
        video_sink: Mutex<Option<operit_host_api::UiAutomation::UiVideoSink>>,
        video_opened: AtomicBool,
        video_controls: Mutex<Vec<UiVideoFeedback>>,
        video_closed: tokio::sync::Notify,
        video_started: tokio::sync::Notify,
        video_open_started: tokio::sync::Notify,
        open_release: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    }

    #[operit_host_api::async_trait]
    impl UiAutomationHost for TestUiHost {
        /// Opens a synthetic encoder so subscription ownership can be tested without capture hardware.
        async fn open_surface_video(&self, _: Option<&str>, _: &UiVideoConfig) -> HostResult<operit_host_api::UiAutomation::UiVideoSession> {
            self.video_opened.store(true, Ordering::SeqCst);
            self.video_open_started.notify_one();
            if let Some(release) = self.open_release.lock().unwrap().take() { release.recv().unwrap(); }
            Ok(operit_host_api::UiAutomation::UiVideoSession { session_id: uuid::Uuid::new_v4().to_string(),
                codec: "h264".into(), encoder: "test".into(), cursor_mode: "embedded".into(), width: 640, height: 480, source_width: 640, source_height: 480 })
        }
        /// Retains the native notification endpoint independently of receiver feedback.
        async fn start_surface_video(&self, _: &str, sink: operit_host_api::UiAutomation::UiVideoSink) -> HostResult<()> {
            *self.video_sink.lock().unwrap() = Some(sink);
            self.video_started.notify_one();
            Ok(())
        }
        /// Accepts native controls without requiring a matching output event.
        async fn update_surface_video(&self, _: &str, feedback: &UiVideoFeedback) -> HostResult<()> { self.video_controls.lock().unwrap().push(feedback.clone()); Ok(()) }
        /// Publishes cancellation cleanup independently of the source's next frame.
        async fn close_surface_video(&self, _: &str) -> HostResult<()> {
            self.video_opened.store(false, Ordering::SeqCst);
            self.video_closed.notify_one();
            Ok(())
        }
        /// Rejects unrelated discovery in input lifecycle tests.
        async fn list_windows(&self) -> HostResult<Vec<UiWindow>> {
            Err(HostError::new("unexpected discovery"))
        }
        /// Rejects unrelated accessibility reads in input lifecycle tests.
        async fn get_page_info(&self, _: Option<&str>) -> HostResult<UiPage> {
            Err(HostError::new("unexpected tree"))
        }
        /// Rejects unrelated screenshot reads in input lifecycle tests.
        async fn capture_screenshot(&self) -> HostResult<Vec<u8>> {
            Err(HostError::new("unexpected screenshot"))
        }
        /// Rejects implicit-target input in explicit-target lifecycle tests.
        async fn perform_action(&self, _: &UiAction) -> HostResult<()> {
            Err(HostError::new("unexpected implicit input"))
        }
        /// Grants a single lease and publishes successful native acquisition.
        async fn begin_surface_control(&self) -> HostResult<String> {
            self.controlled
                .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
                .map_err(|_| HostError::new("already controlled"))?;
            self.began.notify_one();
            Ok("control-one".into())
        }
        /// Ignores duplicate cleanup for the already-released lease.
        async fn end_surface_control(&self, id: &str) -> HostResult<()> {
            assert_eq!(id, "control-one");
            if self.controlled.swap(false, Ordering::SeqCst) {
                self.ended.notify_one();
            }
            Ok(())
        }
        /// Records the explicit native target independently of any selected-window state.
        async fn interact_surface(
            &self,
            control_id: &str,
            window: Option<&str>,
            _: &[UiSurfaceInput],
        ) -> HostResult<()> {
            assert_eq!(control_id, "control-one");
            assert!(self.controlled.load(Ordering::SeqCst));
            self.targets.lock().unwrap().push(window.map(str::to_owned));
            Ok(())
        }
    }

    /// Bounds asynchronous cleanup verification using the same Host timer as production work.
    async fn await_notification(
        notify: &tokio::sync::Notify,
        scheduler: &dyn HostRuntimeTaskSchedulerHost,
    ) {
        tokio::select! {
            _ = notify.notified() => {},
            _ = scheduler.waitForHostRuntimeDelay(5000) => panic!("native control lifecycle did not complete"),
        }
    }

    /// Prevents duplicates, invalid progress and epoch changes from minting sender credits.
    #[test]
    fn video_window_bounds_frames_and_bytes_until_native_retirement() {
        let mut window = VideoWindow::new(4000, 0);
        assert!(!window.admit(1, 64, 0).unwrap());
        window.ready = true;
        window.fps = 120;
        let limit = window.rate.window_packets(window.fps) as u64;
        for sequence in 1..=limit { assert!(window.admit(sequence, 64, 0).unwrap()); }
        assert!(!window.admit(limit + 1, 64, 0).unwrap());
        assert!(window.retire(limit + 1, 0).is_err());
        window.retire(limit, 0).unwrap();
        window.retire(limit, 0).unwrap();
        window.retire(1, 0).unwrap();
        assert_eq!((window.outstanding.len(), window.bytes), (0, 0));
        assert!(window.admit(limit + 1, 64, 0).unwrap());
        assert!(window.admit(limit + 1, 64, 0).is_err());
        window.retire(limit + 1, 0).unwrap();
        assert!(window.admit(limit + 2, VIDEO_WINDOW_BYTES, 0).unwrap());
        assert!(!window.admit(limit + 3, 1, 0).unwrap());
        assert!(window.admit(limit + 3, VIDEO_WINDOW_BYTES + 1, 0).is_err());
    }

    /// Samples only admitted, authenticated progress and preserves credit bounds across rate cuts.
    #[test]
    fn video_window_adapts_from_retirement_without_minting_credits() {
        let mut window = VideoWindow::new(4000, 0);
        window.ready = true;
        window.fps = 120;
        assert!(window.admit(1, 100, 0).unwrap());
        window.retire(1, 30).unwrap();
        assert!(window.admit(2, 100, 1000).unwrap());
        window.retire(2, 1600).unwrap();
        assert_eq!(window.rate.bitrate(), 4000);
        // Invalid progress cannot contribute a second congestion sample.
        assert!(window.retire(3, 3600).is_err());
        assert_eq!(window.rate.bitrate(), 4000);
        assert!(window.admit(3, 100, 4000).unwrap());
        window.retire(3, 4600).unwrap();
        assert_eq!(window.rate.bitrate(), 3200);
        assert_eq!((window.bytes, window.outstanding.len()), (0, 0));
        window.rate.set_limit(4000);
        window.retire(3, 5000).unwrap();
        assert_eq!(window.rate.bitrate(), 3200);
        let limit = window.rate.window_packets(window.fps) as u64;
        for sequence in 4..4 + limit { assert!(window.admit(sequence, 100, 5000).unwrap()); }
        assert!(!window.admit(4 + limit, 100, 5000).unwrap());
        window.rate.set_limit(2000);
        assert_eq!(window.rate.bitrate(), 2000);
        assert_eq!((window.bytes, window.outstanding.len()), (limit as usize * 100, limit as usize));
    }

    /// Closes a native open that completes after its Watch was cancelled.
    #[tokio::test]
    async fn cancelled_video_open_releases_late_native_session() {
        tokio::task::LocalSet::new().run_until(async {
            let host = Arc::new(TestUiHost::default());
            let scheduler = Arc::new(NativeHostRuntimeTaskSchedulerHost::new());
            let (release, gate) = std::sync::mpsc::channel();
            *host.open_release.lock().unwrap() = Some(gate);
            let service = RuntimeDeviceSurfaceService { browser: None, host: Some(host.clone()), scheduler: Some(scheduler.clone()) };
            let mut stream = service.watchDeviceVideo(None, 640, 30, 2000, None);
            let task = tokio::task::spawn_local(async move { stream.collect(&mut |_| panic!("cancelled open emitted metadata")).await; });
            await_notification(&host.video_open_started, scheduler.as_ref()).await;
            task.abort();
            let _ = task.await;
            release.send(()).unwrap();
            await_notification(&host.video_closed, scheduler.as_ref()).await;
            assert!(!host.video_opened.load(Ordering::SeqCst));
        }).await;
    }

    /// Opens metadata before Ready, bounds a slow viewer, and releases both streams on cancellation.
    #[tokio::test]
    async fn video_subscription_ready_credits_and_cancellation() {
        tokio::task::LocalSet::new().run_until(async {
            use operit_host_api::UiAutomation::{UiVideoBatch, UiVideoPacket};
            use std::sync::atomic::AtomicUsize;
            let host = Arc::new(TestUiHost::default());
            let scheduler = Arc::new(NativeHostRuntimeTaskSchedulerHost::new());
            let service = RuntimeDeviceSurfaceService { browser: None, host: Some(host.clone()), scheduler: Some(scheduler.clone()) };
            let mut stream = service.watchDeviceVideo(None, 640, 30, 2000, None);
            assert!(!host.video_opened.load(Ordering::SeqCst));
            let (send, mut events) = tokio::sync::mpsc::unbounded_channel();
            let collection = tokio::task::spawn_local(async move { stream.collect(&mut |event| { let _ = send.send(event); }).await; });
            let opened = events.recv().await.unwrap();
            assert_eq!(opened.kind, "opened");
            assert!(host.video_sink.lock().unwrap().is_none());
            let session_id = opened.session.unwrap().sessionId;
            let (_wrong, updates) = ReverseStream::channel();
            assert!(service.submitDeviceVideoFeedback(session_id.clone(), "wrong-token".into(), updates, None).await.is_err());
            let token = opened.feedbackToken.unwrap();
            let (mut input, updates) = ReverseStream::channel();
            let feedback = tokio::task::spawn_local(service.submitDeviceVideoFeedback(session_id.clone(), token.clone(), updates, None));
            input.send(RuntimeDeviceVideoFeedback { decodedOutputs: 0, submittedOutputs: 0, coalescedOutputs: 0, decoderResets: 0, discardedOutputs: 0, decoderQueueMs: 0, ready: true, retiredSequence: 0, requestKeyFrame: true, fps: 30, bitrateKbps: 2000 }).await.unwrap();
            await_notification(&host.video_started, scheduler.as_ref()).await;
            let (_duplicate, updates) = ReverseStream::channel();
            assert!(service.submitDeviceVideoFeedback(session_id, token, updates, None).await.is_err());
            let sink = host.video_sink.lock().unwrap().clone().unwrap();
            let produced = Arc::new(AtomicUsize::new(0));
            let count = produced.clone();
            let producer = tokio::spawn(async move {
                for sequence in 1..=100 {
                    if !sink(Ok(UiVideoBatch { cursor: None, packets: vec![UiVideoPacket { data: vec![0, 0, 0, 1], pts_us: sequence * 33333, sequence, key_frame: sequence == 1 }],
                        source_width: 640, source_height: 480, epoch: 1, thermal_status: 0 })).await { break; }
                    count.fetch_add(1, Ordering::SeqCst);
                }
            });
            for sequence in 1..=6 { assert_eq!(events.recv().await.unwrap().packet.unwrap().sequence, sequence); }
            scheduler.waitForHostRuntimeDelay(20).await;
            assert!(events.try_recv().is_err());
            assert!(produced.load(Ordering::SeqCst) <= 8);
            assert!(host.video_controls.lock().unwrap().iter().any(|update| update.paused));
            input.send(RuntimeDeviceVideoFeedback { decodedOutputs: 0, submittedOutputs: 0, coalescedOutputs: 0, decoderResets: 0, discardedOutputs: 0, decoderQueueMs: 0, ready: true, retiredSequence: 6, requestKeyFrame: false, fps: 30, bitrateKbps: 2000 }).await.unwrap();
            for sequence in 7..=9 { assert_eq!(events.recv().await.unwrap().packet.unwrap().sequence, sequence); }
            assert!(host.video_controls.lock().unwrap().iter().filter(|update| !update.paused).count() >= 2);
            collection.abort();
            let _ = collection.await;
            await_notification(&host.video_closed, scheduler.as_ref()).await;
            feedback.await.unwrap().unwrap();
            producer.await.unwrap();
            assert!(!host.video_opened.load(Ordering::SeqCst));
        }).await;
    }

    /// Verifies both EOF cleanup and cancellation cleanup for caller-owned input streams.
    #[tokio::test]
    async fn explicit_target_and_cancelled_stream_release_manual_control() {
        tokio::task::LocalSet::new()
            .run_until(async {
                let host = Arc::new(TestUiHost::default());
                let scheduler = Arc::new(NativeHostRuntimeTaskSchedulerHost::new());
                let service = RuntimeDeviceSurfaceService {
                    browser: None,
                    host: Some(host.clone()),
                    scheduler: Some(scheduler.clone()),
                };
                let (mut sender, batches) = ReverseStream::channel();
                let task = tokio::task::spawn_local(service.submitDeviceInputs(
                    Some("window-a".into()),
                    batches,
                    None,
                ));
                await_notification(&host.began, scheduler.as_ref()).await;
                assert!(host.controlled.load(Ordering::SeqCst));
                sender
                    .send(rmp_serde::to_vec_named(&vec![UiSurfaceInput::Key { usage: 224, down: true }]).unwrap())
                    .await
                    .unwrap();
                sender.close();
                task.await.unwrap().unwrap();
                assert!(!host.controlled.load(Ordering::SeqCst));
                assert_eq!(
                    *host.targets.lock().unwrap(),
                    vec![Some("window-a".into()), Some("window-a".into())],
                );
                await_notification(&host.ended, scheduler.as_ref()).await;

                let (_sender, batches) = ReverseStream::channel();
                let task =
                    tokio::task::spawn_local(service.submitDeviceInputs(None, batches, None));
                await_notification(&host.began, scheduler.as_ref()).await;
                task.abort();
                let _ = task.await;
                await_notification(&host.ended, scheduler.as_ref()).await;
                assert!(!host.controlled.load(Ordering::SeqCst));
            })
            .await;
    }

    /// Rejects input that could escape the declared target or leave an unbounded native gesture.
    #[test]
    fn malformed_inputs_are_rejected_before_host_dispatch() {
        assert!(validate_inputs(&[UiSurfaceInput::Pointer {
            x: f64::NAN,
            y: 1.0,
            phase: "down".into(),
            button: 0
        }])
        .is_err());
        assert!(validate_inputs(&[UiSurfaceInput::Key {
            usage: 65535,
            down: true
        }])
        .is_err());
        assert!(validate_inputs(&[UiSurfaceInput::Action {
            action: UiAction::FocusWindow {
                window_id: Some("other-window".into()),
                close_windows: None
            }
        }])
        .is_err());
    }
}
