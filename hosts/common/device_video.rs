//! Binary subprocess responses keep compressed video out of JSON and base64.
use operit_host_api::UiAutomation::{UiVideoBatch, UiVideoPacket, UiVideoFeedback, UiVideoSink};
use operit_host_api::{HostError, HostResult};
use std::io::{BufReader, Read, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{sync_channel, Receiver};
use std::time::Duration;

const MAX_VIDEO_BYTES: usize = 8 * 1024 * 1024;
const MAX_PACKETS: usize = 120;
const BATCH_HEADER_BYTES: usize = 24;
const PACKET_HEADER_BYTES: usize = 24;
const MAX_CONTROL_BYTES: usize = 64 * 1024;

/// Separates small control responses from directly owned compressed access units.
enum Response {
    Control(serde_json::Value),
    Video(UiVideoBatch),
}

/// Retains one exact helper lifetime and its bounded binary response reader.
pub(super) struct VideoWorker {
    child: Child,
    input: ChildStdin,
    responses: Option<Receiver<HostResult<Response>>>,
    failed: bool,
}

impl VideoWorker {
    /// Starts a video-only pipe and decodes payload bytes directly into packet allocations.
    pub(super) fn spawn(mut command: Command) -> HostResult<Self> {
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
        let input = child.stdin.take().expect("piped video input");
        let output = child.stdout.take().expect("piped video output");
        let (send, responses) = sync_channel(1);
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
            input,
            responses: Some(responses),
            failed: false,
        };
        worker.write_request("video_worker", serde_json::json!({}))?;
        Ok(worker)
    }

    /// Observes the helper without replacing a failed capture session.
    pub(super) fn is_running(&mut self) -> bool {
        !self.failed && matches!(self.child.try_wait(), Ok(None))
    }

    /// Sends only small session and feedback metadata through the command pipe.
    fn write_request(&mut self, operation: &str, parameters: serde_json::Value) -> HostResult<()> {
        writeln!(
            self.input,
            "{}",
            serde_json::json!({"operation": operation, "parameters": parameters})
        )
        .and_then(|_| self.input.flush())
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
        std::thread::spawn(move || {
            while let Ok(response) = responses.recv() {
                let result = match response {
                    Ok(Response::Video(batch)) => Ok(batch),
                    Ok(Response::Control(value)) => Err(HostError::new(value["error"].as_str().unwrap_or("Unexpected video control response"))),
                    Err(error) => Err(error),
                };
                let failed = result.is_err();
                if !sink(result) || failed { break; }
            }
        });
        Ok(())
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

/// Reads a fixed-size little-endian protocol field without allocating a staging buffer.
fn read_bytes<const N: usize>(input: &mut impl Read) -> HostResult<[u8; N]> {
    let mut bytes = [0; N];
    input.read_exact(&mut bytes).map_err(io_error)?;
    Ok(bytes)
}

/// Decodes one versioned response with strict limits before allocating compressed storage.
fn read_response(input: &mut impl Read) -> HostResult<Response> {
    if read_bytes::<4>(input)? != *b"ODV2" {
        return Err(HostError::new("Invalid native video pipe version"));
    }
    let kind = u32::from_le_bytes(read_bytes(input)?);
    let length = u32::from_le_bytes(read_bytes(input)?) as usize;
    match kind {
        0 if length <= MAX_CONTROL_BYTES => {
            let mut bytes = vec![0; length];
            input.read_exact(&mut bytes).map_err(io_error)?;
            serde_json::from_slice(&bytes)
                .map(Response::Control)
                .map_err(|error| HostError::new(format!("Invalid video control response: {error}")))
        }
        1 if (BATCH_HEADER_BYTES
            ..=MAX_VIDEO_BYTES + BATCH_HEADER_BYTES + MAX_PACKETS * PACKET_HEADER_BYTES)
            .contains(&length) =>
        {
            let source_width = u32::from_le_bytes(read_bytes(input)?);
            let source_height = u32::from_le_bytes(read_bytes(input)?);
            let epoch = u64::from_le_bytes(read_bytes(input)?);
            let thermal_status = u32::from_le_bytes(read_bytes(input)?);
            let count = u32::from_le_bytes(read_bytes(input)?) as usize;
            let mut remaining = length - BATCH_HEADER_BYTES;
            if count > MAX_PACKETS || count * PACKET_HEADER_BYTES > remaining {
                return Err(HostError::new("Invalid native video packet count"));
            }
            let mut packets = Vec::with_capacity(count);
            let mut total = 0;
            for _ in 0..count {
                if remaining < PACKET_HEADER_BYTES {
                    return Err(HostError::new("Truncated native video packet header"));
                }
                let sequence = u64::from_le_bytes(read_bytes(input)?);
                let pts_us = u64::from_le_bytes(read_bytes(input)?);
                let flags = u32::from_le_bytes(read_bytes(input)?);
                let size = u32::from_le_bytes(read_bytes(input)?) as usize;
                remaining -= PACKET_HEADER_BYTES;
                if flags > 1 || size == 0 || size > remaining || size > MAX_VIDEO_BYTES - total {
                    return Err(HostError::new("Invalid native video packet size or flags"));
                }
                let mut data = vec![0; size];
                input.read_exact(&mut data).map_err(io_error)?;
                total += size;
                remaining -= size;
                packets.push(UiVideoPacket {
                    data,
                    pts_us,
                    sequence,
                    key_frame: flags == 1,
                });
            }
            if remaining != 0 {
                return Err(HostError::new(
                    "Unexpected native video batch trailing bytes",
                ));
            }
            Ok(Response::Video(UiVideoBatch {
                packets,
                source_width,
                source_height,
                epoch,
                thermal_status,
            }))
        }
        _ => Err(HostError::new("Invalid native video response kind or size")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    /// Builds one externally framed response for boundary and truncation checks.
    fn frame(kind: u32, body: &[u8]) -> Vec<u8> {
        let mut bytes = b"ODV2".to_vec();
        bytes.extend(kind.to_le_bytes());
        bytes.extend((body.len() as u32).to_le_bytes());
        bytes.extend(body);
        bytes
    }

    /// Builds a batch containing binary delimiters and timestamps that JSON numbers cannot retain.
    fn batch() -> Vec<u8> {
        let mut body = Vec::new();
        body.extend(1920u32.to_le_bytes());
        body.extend(1080u32.to_le_bytes());
        body.extend((u64::MAX - 1).to_le_bytes());
        body.extend(3u32.to_le_bytes());
        body.extend(1u32.to_le_bytes());
        body.extend(u64::MAX.to_le_bytes());
        body.extend((1u64 << 60).to_le_bytes());
        body.extend(1u32.to_le_bytes());
        body.extend(8u32.to_le_bytes());
        body.extend([0, 0, 0, 1, 10, 13, 255, 26]);
        frame(1, &body)
    }

    /// Simulates fragmented OS pipe reads without relying on native capture hardware.
    struct Fragmented(Cursor<Vec<u8>>);
    impl Read for Fragmented {
        /// Returns at most three bytes to require read_exact across every header boundary.
        fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
            let size = bytes.len().min(3);
            self.0.read(&mut bytes[..size])
        }
    }

    /// Preserves payload bytes and complete integer precision across fragmented reads.
    #[test]
    fn binary_batch_retains_bytes_and_u64_metadata() {
        let Response::Video(batch) = read_response(&mut Fragmented(Cursor::new(batch()))).unwrap()
        else {
            panic!("expected binary batch");
        };
        assert_eq!(
            (
                batch.source_width,
                batch.source_height,
                batch.thermal_status
            ),
            (1920, 1080, 3)
        );
        assert_eq!(batch.epoch, u64::MAX - 1);
        let packet = &batch.packets[0];
        assert_eq!(packet.data, [0, 0, 0, 1, 10, 13, 255, 26]);
        assert_eq!(
            (packet.sequence, packet.pts_us, packet.key_frame),
            (u64::MAX, 1 << 60, true)
        );
    }

    /// Keeps mixed control/video response boundaries intact on the same pipe.
    #[test]
    fn successive_responses_do_not_consume_each_other() {
        let mut bytes = frame(0, br#"{"result":{"sessionId":"native"}}"#);
        bytes.extend(batch());
        bytes.extend(frame(0, br#"{"error":"encoder stopped"}"#));
        let mut input = Cursor::new(bytes);
        let Response::Control(open) = read_response(&mut input).unwrap() else {
            panic!("expected open");
        };
        assert_eq!(open["result"]["sessionId"], "native");
        assert!(matches!(
            read_response(&mut input).unwrap(),
            Response::Video(_)
        ));
        let Response::Control(error) = read_response(&mut input).unwrap() else {
            panic!("expected error");
        };
        assert_eq!(error["error"], "encoder stopped");
    }

    /// Rejects every truncated header and payload instead of exposing partial access units.
    #[test]
    fn truncated_responses_fail() {
        let bytes = batch();
        for size in 0..bytes.len() {
            assert!(
                read_response(&mut Cursor::new(&bytes[..size])).is_err(),
                "prefix {size}"
            );
        }
    }

    /// Rejects unsupported versions, excessive allocations, invalid flags and trailing payloads.
    #[test]
    fn malformed_responses_fail_before_delivery() {
        let mut wrong_version = batch();
        wrong_version[3] = b'1';
        let mut oversized = frame(1, &[]);
        oversized[8..12].copy_from_slice(&u32::MAX.to_le_bytes());
        let mut too_many = batch();
        too_many[32..36].copy_from_slice(&121u32.to_le_bytes());
        let mut flags = batch();
        flags[52..56].copy_from_slice(&2u32.to_le_bytes());
        let mut payload_size = batch();
        payload_size[56..60].copy_from_slice(&9u32.to_le_bytes());
        let mut trailing = batch();
        trailing.push(0);
        trailing[8..12].copy_from_slice(&57u32.to_le_bytes());
        for bytes in [
            wrong_version,
            oversized,
            too_many,
            flags,
            payload_size,
            trailing,
            frame(9, &[]),
        ] {
            assert!(read_response(&mut Cursor::new(bytes)).is_err());
        }
    }
}
