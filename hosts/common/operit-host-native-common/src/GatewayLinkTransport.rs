//! Bounded binary framing for the gateway's standard CoreLink connection.

use bytes::{Bytes, BytesMut};
use futures_util::{stream::FuturesUnordered, FutureExt, StreamExt};
use serde::Serialize;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Largest admitted binary payload, before its four-byte big-endian length.
pub const MAX_LINK_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// Adapts a private host byte stream to the existing CoreLink session dispatcher.
pub async fn serve_link_connection<C: operit_link::CoreLinkClient + Clone + 'static>(
    stream: super::DaemonHost::ControlStream,
    client: C,
) -> Result<(), String> {
    let (mut reader, mut writer) = tokio::io::split(stream);
    let mut pending = BytesMut::new();
    let mut scratch = Vec::new();
    let mut session = operit_link::CoreLinkSession::new(client.clone(), 256);
    let mut calls = FuturesUnordered::<
        std::pin::Pin<Box<dyn std::future::Future<Output = operit_link::CoreLinkResponse>>>,
    >::new();
    loop {
        let responses = tokio::select! {
            biased;
            frame = read_link_frame(&mut reader, &mut pending), if calls.len() < 256 => {
                let request = operit_link::decodeLinkRequestOwned(frame?).map_err(|error| error.to_string())?;
                match request {
                    operit_link::CoreLinkRequest::Call(_) |
                    operit_link::CoreLinkRequest::Watch(operit_link::CoreLinkWatchRequest::Snapshot(_)) => {
                        let client = client.clone();
                        calls.push(Box::pin(async move {
                            operit_link::CoreLinkSession::new(client, 0).dispatch(request).await
                        }));
                        continue;
                    }
                    _ => vec![session.dispatch(request).await],
                }
            }
            Some(response) = calls.next(), if !calls.is_empty() => {
                let mut batch = vec![response];
                while batch.len() < 128 {
                    match calls.next().now_or_never() {
                        Some(Some(response)) => batch.push(response),
                        _ => break,
                    }
                }
                batch
            }
            events = session.nextWatchBatch(), if session.hasWatches() => {
                events.ok_or("Link watch session ended unexpectedly")?
            }
        };
        write_link_batch(&mut writer, responses, &mut scratch).await?;
    }
}

/// Retains coalesced frames and binary slices; partial reads survive select cancellation.
pub async fn read_link_frame(
    stream: &mut (impl AsyncRead + Unpin),
    pending: &mut BytesMut,
) -> Result<Bytes, String> {
    loop {
        let required = if pending.len() < 4 {
            4
        } else {
            let length = u32::from_be_bytes(pending[..4].try_into().unwrap()) as usize;
            if length == 0 || length > MAX_LINK_FRAME_BYTES {
                return Err("Gateway Link frame length is outside the allowed range".into());
            }
            length + 4
        };
        if pending.len() >= required && required > 4 {
            return Ok(pending.split_to(required).freeze().slice(4..));
        }
        // Coalesced bursts must not pay two kernel reads for every small Link frame.
        let read_size = (required - pending.len()).clamp(4096, 64 * 1024);
        pending.reserve(read_size);
        let count = stream
            .take(read_size as u64)
            .read_buf(pending)
            .await
            .map_err(|error| format!("Gateway Link read failed: {error}"))?;
        if count == 0 {
            return Err("Gateway Link closed before a complete frame".into());
        }
    }
}

/// Serializes once after the length prefix and writes one contiguous binary frame.
pub async fn write_link_frame(
    stream: &mut (impl AsyncWrite + Unpin),
    value: impl Serialize,
    scratch: &mut Vec<u8>,
) -> Result<(), String> {
    write_link_batch(stream, std::iter::once(value), scratch).await
}

/// Coalesces ready standard frames into one socket write without adding a batch envelope.
pub async fn write_link_batch<T: Serialize>(
    stream: &mut (impl AsyncWrite + Unpin),
    values: impl IntoIterator<Item = T>,
    scratch: &mut Vec<u8>,
) -> Result<(), String> {
    scratch.clear();
    for value in values {
        let offset = scratch.len();
        scratch.extend_from_slice(&[0; 4]);
        operit_link::codec::appendLink(value, scratch).map_err(|error| error.to_string())?;
        let length = scratch.len() - offset - 4;
        if length > MAX_LINK_FRAME_BYTES {
            return Err("Gateway Link payload exceeds the frame limit".into());
        }
        scratch[offset..offset + 4].copy_from_slice(&(length as u32).to_be_bytes());
        if scratch.len() >= 256 * 1024 {
            stream
                .write_all(scratch)
                .await
                .map_err(|error| error.to_string())?;
            scratch.clear();
        }
    }
    stream
        .write_all(scratch)
        .await
        .map_err(|error| error.to_string())?;
    stream.flush().await.map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_link::{CoreCallResponse, CoreLinkResponse, CoreRequestId, CoreValue};

    /// Binary fields retain the received allocation, including every possible byte.
    #[tokio::test]
    async fn frames_preserve_binary_without_a_decode_copy() {
        let value = CoreLinkResponse::Call(CoreCallResponse::ok(
            CoreRequestId::new("binary"),
            CoreValue::Bytes(
                (0..65536)
                    .map(|index| index as u8)
                    .collect::<Vec<_>>()
                    .into(),
            ),
        ));
        let mut wire = Vec::new();
        write_link_frame(&mut wire, &value, &mut Vec::new())
            .await
            .unwrap();
        let frame = read_link_frame(&mut wire.as_slice(), &mut BytesMut::new())
            .await
            .unwrap();
        let start = frame.as_ptr() as usize;
        let end = start + frame.len();
        let decoded = operit_link::decodeLinkResponseOwned(frame).unwrap();
        assert_eq!(decoded, value);
        let CoreLinkResponse::Call(CoreCallResponse {
            result: Ok(CoreValue::Bytes(bytes)),
            ..
        }) = decoded
        else {
            panic!("binary result expected");
        };
        assert!((start..end).contains(&(bytes.as_ptr() as usize)));
    }

    /// Partial headers and payloads remain buffered when a watch event wins select.
    #[tokio::test]
    async fn fragmented_frames_survive_cancelled_reads_and_coalescing() {
        let mut wire = Vec::new();
        write_link_frame(&mut wire, "first", &mut Vec::new())
            .await
            .unwrap();
        write_link_frame(&mut wire, "second", &mut Vec::new())
            .await
            .unwrap();
        for split in [1, 3, 5, 7] {
            let (mut server, mut client) = tokio::io::duplex(128);
            let mut pending = BytesMut::new();
            server.write_all(&wire[..split]).await.unwrap();
            assert!(tokio::time::timeout(
                std::time::Duration::from_millis(10),
                read_link_frame(&mut client, &mut pending)
            )
            .await
            .is_err());
            assert_eq!(pending.len(), split);
            server.write_all(&wire[split..]).await.unwrap();
            for expected in ["first", "second"] {
                let frame = read_link_frame(&mut client, &mut pending).await.unwrap();
                assert_eq!(operit_link::decodeLink::<String>(&frame).unwrap(), expected);
            }
        }
    }

    /// Rejects invalid lengths and truncated frames before treating them as messages.
    #[tokio::test]
    async fn frames_reject_overflow_zero_length_and_truncation() {
        for wire in [
            vec![0, 0, 0, 0],
            vec![255; 4],
            vec![0, 0],
            vec![0, 0, 0, 3, 0],
        ] {
            assert!(read_link_frame(&mut wire.as_slice(), &mut BytesMut::new())
                .await
                .is_err());
        }
    }
}
