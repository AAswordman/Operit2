//! Shared bounded binary framing for native video providers.
use crate::UiAutomation::{UiVideoBatch, UiVideoCursor, UiVideoPacket};
use crate::{HostError, HostResult};
use std::io::Read;

const MAX_VIDEO_BYTES: usize = 8 * 1024 * 1024;
const MAX_PACKETS: usize = 1;
const BATCH_HEADER_BYTES: usize = 24;
const PACKET_HEADER_BYTES: usize = 24;
const MAX_CONTROL_BYTES: usize = 64 * 1024;

/// Separates small control responses from directly owned compressed access units.
pub enum Response {
    Control(serde_json::Value),
    Video(UiVideoBatch),
}

/// Preserves I/O diagnostics at the provider boundary.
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
pub fn read_response(input: &mut impl Read) -> HostResult<Response> {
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
                cursor: None,
                source_width,
                source_height,
                epoch,
                thermal_status,
            }))
        }
        2 if (64..=64 + 256 * 256 * 8).contains(&length) => {
            let source_width = u32::from_le_bytes(read_bytes(input)?);
            let source_height = u32::from_le_bytes(read_bytes(input)?);
            let epoch = u64::from_le_bytes(read_bytes(input)?);
            let thermal_status = u32::from_le_bytes(read_bytes(input)?);
            let count = u32::from_le_bytes(read_bytes(input)?);
            let revision = u64::from_le_bytes(read_bytes(input)?);
            let x = i32::from_le_bytes(read_bytes(input)?);
            let y = i32::from_le_bytes(read_bytes(input)?);
            let width = u32::from_le_bytes(read_bytes(input)?);
            let height = u32::from_le_bytes(read_bytes(input)?);
            let hotspot_x = u32::from_le_bytes(read_bytes(input)?);
            let hotspot_y = u32::from_le_bytes(read_bytes(input)?);
            let visible = u32::from_le_bytes(read_bytes(input)?);
            let size = u32::from_le_bytes(read_bytes(input)?) as usize;
            if count != 0
                || visible > 1
                || width > 256
                || height > 256
                || size != length - 64
                || (size != 0 && size != width as usize * height as usize * 8)
                || (size != 0 && (hotspot_x >= width || hotspot_y >= height))
            {
                return Err(HostError::new("Invalid native cursor metadata"));
            }
            let mut rgba = vec![0; size];
            input.read_exact(&mut rgba).map_err(io_error)?;
            let invert = rgba.split_off(size / 2);
            Ok(Response::Video(UiVideoBatch {
                packets: vec![],
                source_width,
                source_height,
                epoch,
                thermal_status,
                cursor: Some(UiVideoCursor {
                    revision,
                    x,
                    y,
                    width,
                    height,
                    hotspot_x,
                    hotspot_y,
                    visible: visible != 0,
                    rgba,
                    invert,
                }),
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

    /// Preserves signed cursor positions and both planes, rejecting truncated or oversized shapes.
    #[test]
    fn cursor_planes_and_bounds() {
        let mut body = Vec::new();
        body.extend(1920u32.to_le_bytes());
        body.extend(1080u32.to_le_bytes());
        body.extend(1u64.to_le_bytes());
        body.extend(0u32.to_le_bytes());
        body.extend(0u32.to_le_bytes());
        body.extend(u64::MAX.to_le_bytes());
        body.extend((-12i32).to_le_bytes());
        body.extend(34i32.to_le_bytes());
        for field in [1u32, 1, 0, 0, 1, 8] {
            body.extend(field.to_le_bytes());
        }
        body.extend([1, 2, 3, 255, 255, 255, 255, 255]);
        let bytes = frame(2, &body);
        let Response::Video(batch) =
            read_response(&mut Fragmented(Cursor::new(bytes.clone()))).unwrap()
        else {
            panic!("expected cursor");
        };
        let cursor = batch.cursor.unwrap();
        assert_eq!((cursor.revision, cursor.x, cursor.y), (u64::MAX, -12, 34));
        assert_eq!(cursor.rgba, [1, 2, 3, 255]);
        assert_eq!(cursor.invert, [255; 4]);
        assert!(batch.packets.is_empty());
        for size in 0..bytes.len() {
            assert!(read_response(&mut Cursor::new(&bytes[..size])).is_err());
        }
        for offset in [52usize, 60, 68, 72] {
            let mut invalid = bytes.clone();
            invalid[offset..offset + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            assert!(read_response(&mut Cursor::new(invalid)).is_err());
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
