//! Binary subprocess responses keep compressed video out of JSON and base64.
use operit_host_api::UiAutomation::{UiVideoFeedback, UiVideoSink};
use operit_host_api::{HostError, HostResult, HostRuntimeTaskSchedulerHost};
use std::io::{BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use operit_host_api::UiVideoWire::{read_response, Response};

/// Retains one exact helper lifetime and its bounded binary response reader.
pub(super) struct VideoWorker {
    child: Child,
    responses: Option<flume::Receiver<HostResult<Response>>>,
    failed: bool,
    _slot: tokio::sync::OwnedMutexGuard<()>,
}

impl VideoWorker {
    /// Starts a video-only pipe and decodes payload bytes directly into packet allocations.
    pub(super) fn spawn(mut command: Command, slot: tokio::sync::OwnedMutexGuard<()>) -> HostResult<Self> {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command.spawn().map_err(io_error)?;
        let output = child.stdout.take().expect("piped video output");
        let (send, responses) = flume::bounded(1);
        std::thread::spawn(move || {
            let mut output = BufReader::new(output);
            loop {
                let response = read_response(&mut output);
                let failed = response.is_err();
                if send.send(response).is_err() || failed {
                    break;
                }
            }
        });
        let mut worker = Self {
            child,
            responses: Some(responses),
            failed: false,
            _slot: slot,
        };
        worker.write_request("video_worker", serde_json::json!({}))?;
        Ok(worker)
    }

    /// EOF lets ScreenCaptureKit stop its stream before the slot is reused.
    /// Drop still reaps a wedged encoder, including a blocked output pipe.
    #[cfg(target_os = "macos")]
    pub(super) fn shutdown(&mut self) {
        self.child.stdin.take();
        for _ in 0..50 {
            if matches!(self.child.try_wait(), Ok(Some(_))) { return; }
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Observes the helper without replacing a failed capture session.
    pub(super) fn is_running(&mut self) -> bool {
        !self.failed && matches!(self.child.try_wait(), Ok(None))
    }

    /// Sends only small session and feedback metadata through the command pipe.
    fn write_request(&mut self, operation: &str, parameters: serde_json::Value) -> HostResult<()> {
        let input = self.child.stdin.as_mut().ok_or_else(|| HostError::new("Video session closed"))?;
        writeln!(
            input,
            "{}",
            serde_json::json!({"operation": operation, "parameters": parameters})
        )
        .and_then(|_| input.flush())
        .map_err(io_error)
    }

    /// Requires a complete response and retires the helper on any protocol or native failure.
    fn invoke(&mut self, operation: &str, parameters: serde_json::Value) -> HostResult<Response> {
        if self.failed {
            return Err(HostError::new("The native video pipe has failed"));
        }
        let result = (|| {
            self.write_request(operation, parameters)?;
            let response = self
                .responses.as_ref().ok_or_else(|| HostError::new("Video output is already subscribed"))?
                .recv_timeout(Duration::from_secs(20))
                .map_err(|error| {
                    HostError::new(format!("Video provider stopped responding: {error}"))
                })??;
            if let Response::Control(value) = &response {
                if let Some(error) = value.get("error").and_then(serde_json::Value::as_str) {
                    return Err(HostError::new(error));
                }
            }
            Ok(response)
        })();
        if result.is_err() {
            self.failed = true;
            let _ = self.child.kill();
        }
        result
    }

    /// Extracts open/close metadata without ever deserializing compressed bytes as JSON.
    pub(super) fn control(
        &mut self,
        operation: &str,
        parameters: serde_json::Value,
    ) -> HostResult<serde_json::Value> {
        match self.invoke(operation, parameters)? {
            Response::Control(mut value) => value
                .get_mut("result")
                .map(serde_json::Value::take)
                .ok_or_else(|| HostError::new("Video control response has no result")),
            Response::Video(_) => Err(HostError::new("Expected a video control response")),
        }
    }

    /// Starts unsolicited binary output without retaining the command mutex during delivery.
    pub(super) fn start(&mut self, session_id: &str, sink: UiVideoSink) -> HostResult<()> {
        self.write_request("start_surface_video", serde_json::json!({"session_id":session_id}))?;
        let responses = self.responses.take().ok_or_else(|| HostError::new("Video output is already subscribed"))?;
        operit_host_native_common::NativeHostRuntimeTaskSchedulerHost::new()
            .scheduleHostRuntimeAsyncTask("native-video-output", Box::new(move || Box::pin(async move {
                while let Ok(response) = responses.recv_async().await {
                    let result = match response {
                        Ok(Response::Video(batch)) => Ok(batch),
                        Ok(Response::Control(value)) => Err(HostError::new(value["error"].as_str().unwrap_or("Unexpected video control response"))),
                        Err(error) => Err(error),
                    };
                    let failed = result.is_err();
                    if !sink(result).await || failed { break; }
                }
            })))
    }

    /// Sends independent controls without a per-frame response exchange.
    pub(super) fn update(&mut self, session_id: &str, feedback: &UiVideoFeedback) -> HostResult<()> {
        self.write_request("update_surface_video", serde_json::json!({"session_id":session_id,"feedback":feedback}))
    }

}

impl Drop for VideoWorker {
    /// Releases native capture and codec resources even when a pipe request is cancelled.
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Adds transport context to errors while preserving truncated-read diagnostics.
fn io_error(error: std::io::Error) -> HostError {
    HostError::new(format!("Native video pipe: {error}"))
}
