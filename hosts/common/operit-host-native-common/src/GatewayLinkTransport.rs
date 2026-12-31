//! Bounded binary framing for the gateway's standard CoreLink connection.

use super::SharedMemoryHost::SharedRegion;
use bytes::{Bytes, BytesMut};
use futures_util::{stream::FuturesUnordered, FutureExt, StreamExt};
use operit_link::snapshot::{
    CoreLinkAttachment, CoreLinkCarrierFrame, CoreLinkSharedRegion,
};
use serde::Serialize;
use std::{collections::VecDeque, io::Write, sync::Arc};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Keeps producer handles only until consumers acquire independent mapping ownership.
#[derive(Default)]
struct SharedPublisher {
    pending: VecDeque<Arc<SharedRegion>>,
    scratch: Vec<u8>,
    regions: VecDeque<(Bytes, Arc<SharedRegion>)>,
    retained_bytes: usize,
}

/// Retains the standard frame and its explicit immutable attachment table together.
pub struct LinkPacket {
    pub bytes: Bytes,
    pub buffers: Arc<[Bytes]>,
}

impl LinkPacket {
    /// Parses routing metadata while preserving references for the final consumer.
    pub fn response(
        self,
    ) -> Result<operit_link::CoreLinkResponseFrame, operit_link::CoreLinkCodecError> {
        operit_link::CoreLinkResponseFrame::with_buffers(self.bytes, self.buffers)
    }
}

impl SharedPublisher {
    /// Writes payloads directly to shared pages and carries only region descriptors over IPC.
    async fn send(
        &mut self,
        stream: &mut (impl AsyncWrite + Unpin),
        values: Vec<operit_link::CoreLinkResponse>,
    ) -> Result<(), String> {
        let mut descriptors = Vec::new();
        for value in values {
            while let Some(region) = self.pending.front() {
                if !region.opened().map_err(|error| error.to_string())? {
                    break;
                }
                self.pending.pop_front();
            }
            while self.pending.len() >= 32 {
                write_link_batch(stream, descriptors.drain(..), &mut self.scratch).await?;
                self.pending
                    .pop_front()
                    .unwrap()
                    .wait_opened()
                    .await
                    .map_err(|error| error.to_string())?;
            }
            let (frame, sources) = operit_link::codec::captureLinkAttachments(|| {
                operit_link::snapshot::encodeIndexedLinkAt(&value, &["body", "result"])
            });
            let frame = frame.map_err(|error| error.to_string())?;
            if sources.len() > 256 {
                return Err("Link attachment limit exceeded".into());
            }
            let mut buffers = Vec::with_capacity(sources.len());
            for source in sources {
                let region = self.publish(source)?;
                buffers.push(CoreLinkSharedRegion {
                    name: region.name.clone(),
                    length: region.as_ref().as_ref().len(),
                });
                self.pending.push_back(region);
            }
            descriptors.push(CoreLinkCarrierFrame::Shared {
                frame: frame.to_vec().into(),
                buffers,
            });
        }
        write_link_batch(stream, descriptors, &mut self.scratch).await
    }

    /// Reuses only the exact immutable allocation, never a method name or inferred content identity.
    fn publish(&mut self, source: CoreLinkAttachment) -> Result<Arc<SharedRegion>, String> {
        if let CoreLinkAttachment::Snapshot(snapshot) = source {
            let mut publication = snapshot
                .publication
                .lock()
                .map_err(|error| error.to_string())?;
            if let Some(publication) = publication.as_ref() {
                return publication
                    .clone()
                    .downcast::<SharedRegion>()
                    .map_err(|_| {
                        "Link value belongs to a different shared-memory Host".to_owned()
                    });
            }
            let mut region = SharedRegion::create().map_err(|error| error.to_string())?;
            region
                .write_all(&snapshot.bytes)
                .map_err(|error| error.to_string())?;
            let region = Arc::new(region);
            *publication = Some(region.clone());
            return Ok(region);
        }
        let source = source.into_bytes();
        if let Some(index) = self
            .regions
            .iter()
            .position(|(bytes, _)| bytes.as_ptr() == source.as_ptr() && bytes.len() == source.len())
        {
            let entry = self.regions.remove(index).unwrap();
            let region = entry.1.clone();
            self.regions.push_back(entry);
            return Ok(region);
        }
        let mut region = SharedRegion::create().map_err(|error| error.to_string())?;
        // Empty binary values still need an addressable retained allocation.
        region
            .write_all(if source.is_empty() { &[0] } else { &source })
            .map_err(|error| error.to_string())?;
        let region = Arc::new(region);
        const RETAINED_BYTES: usize = 64 * 1024 * 1024;
        while self.regions.len() >= 32 || self.retained_bytes + source.len() > RETAINED_BYTES {
            let Some((bytes, _)) = self.regions.pop_front() else {
                break;
            };
            self.retained_bytes -= bytes.len();
        }
        if source.len() <= RETAINED_BYTES {
            self.retained_bytes += source.len();
            self.regions.push_back((source, region.clone()));
        }
        Ok(region)
    }
}

/// Largest admitted binary payload, before its four-byte big-endian length.
pub const MAX_LINK_FRAME_BYTES: usize = 512 * 1024 * 1024;

/// Adapts a private host byte stream to the existing CoreLink session dispatcher.
pub async fn serve_link_connection<C: operit_link::CoreLinkClient + Clone + 'static>(
    stream: super::DaemonHost::ControlStream,
    client: C,
) -> Result<(), String> {
    super::SharedMemoryHost::install_snapshot_allocator();
    let (mut reader, mut writer) = tokio::io::split(stream);
    let mut pending = BytesMut::new();
    let mut publisher = SharedPublisher::default();
    let mut session = operit_link::CoreLinkSession::new(client.clone(), 256);
    let mut calls = FuturesUnordered::<
        std::pin::Pin<Box<dyn std::future::Future<Output = operit_link::CoreLinkResponse>>>,
    >::new();
    loop {
        let responses = tokio::select! {
            biased;
            frame = read_link_frame(&mut reader, &mut pending), if calls.len() < 256 => {
                let request = operit_link::decodeLinkRequestOwned(frame?.bytes).map_err(|error| error.to_string())?;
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
        publisher.send(&mut writer, responses).await?;
    }
}

/// Retains coalesced frames and binary slices; partial reads survive select cancellation.
pub async fn read_link_frame(
    stream: &mut (impl AsyncRead + Unpin),
    pending: &mut BytesMut,
) -> Result<LinkPacket, String> {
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
            let frame = pending.split_to(required).freeze().slice(4..);
            let tag = if matches!(frame.first(), Some(0x80..=0x9f | 0xdc..=0xdf)) {
                operit_link::codec::linkStructField(&frame, "type", 0)
                    .map_err(|error| error.to_string())?
            } else {
                None
            };
            if tag
                .map(operit_link::decodeLink::<String>)
                .transpose()
                .map_err(|error| error.to_string())?
                .as_deref()
                == Some("Shared")
            {
                let CoreLinkCarrierFrame::Shared { frame, buffers } =
                    operit_link::decodeLink(&frame).map_err(|error| error.to_string())?;
                if buffers.len() > 256 {
                    return Err("Link attachment limit exceeded".into());
                }
                let buffers = buffers
                    .into_iter()
                    .map(|region| SharedRegion::open(region.name, region.length))
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|error| error.to_string())?;
                return Ok(LinkPacket {
                    bytes: frame.into_vec().into(),
                    buffers: buffers.into(),
                });
            }
            return Ok(LinkPacket {
                bytes: frame,
                buffers: Arc::from([]),
            });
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
        let start = frame.bytes.as_ptr() as usize;
        let end = start + frame.bytes.len();
        let decoded = operit_link::decodeLinkResponseOwned(frame.bytes).unwrap();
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
                assert_eq!(
                    operit_link::decodeLink::<String>(&frame.bytes).unwrap(),
                    expected
                );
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
