//! Decode the existing operation envelope before entering its typed payload.
//! This reuses the constant-stack scanner instead of generating an additional
//! general-purpose MessagePack visitor for every adjacent-tagged enum.
#![allow(non_snake_case)]
use crate::{
    codec::{decodeLink, decodeOwnedWith, linkStructField},
    protocol::*,
    CoreBytes, CoreLinkCodecError,
};
use serde::{de::DeserializeOwned, Deserialize};

#[derive(Deserialize)]
enum Operation {
    Call,
    Watch,
    Push,
}
#[derive(Deserialize)]
enum WatchOperation {
    Snapshot,
    Open,
    Close,
}
#[derive(Deserialize)]
enum PushOperation {
    Open,
    Item,
    Close,
}

/// Identifies response routing and watch lifecycle without decoding its value.
#[derive(Debug, PartialEq)]
pub enum CoreLinkFrameKind {
    Call,
    WatchSnapshot,
    WatchOpened,
    WatchEvent(CoreEventKind),
    WatchClosed,
    WatchError,
    Push,
}

/// Owns the exact standard MessagePack response emitted by the source Core.
#[derive(Debug)]
pub struct CoreLinkResponseFrame {
    pub request_id: String,
    pub kind: CoreLinkFrameKind,
    pub snapshot: crate::CoreLinkSnapshot,
    pub buffers: std::sync::Arc<[CoreBytes]>,
}

impl CoreLinkResponseFrame {
    /// Binds routing and immutable attachments to the same frame lifetime.
    pub fn with_buffers(
        bytes: CoreBytes,
        buffers: std::sync::Arc<[CoreBytes]>,
    ) -> Result<Self, CoreLinkCodecError> {
        let mut frame = crate::codec::withLinkBuffers(buffers.clone(), || Self::new(bytes))?;
        frame.buffers = buffers;
        Ok(frame)
    }

    /// Materializes standard Rust responses with their retained attachment context.
    pub fn decode(self) -> Result<CoreLinkResponse, CoreLinkCodecError> {
        crate::codec::withLinkBuffers(self.buffers, || {
            decodeLinkResponseOwned(self.snapshot.bytes)
        })
    }

    /// Reads routing fields through the producer's index without scanning business data.
    pub fn new(bytes: CoreBytes) -> Result<Self, CoreLinkCodecError> {
        let snapshot = crate::CoreLinkSnapshot::new(bytes)?;
        let field = |node, name| {
            snapshot
                .field(node, name)?
                .ok_or_else(|| CoreLinkCodecError::Decode(format!("Missing Link {name}")))
        };
        let tag: String = decodeLink(&snapshot.value(field(0, "type")?)?)?;
        let body = field(0, "body")?;
        let id_name = if tag == "Push" { "pushId" } else { "requestId" };
        let request_id = decodeLink(&snapshot.value(field(body, id_name)?)?)?;
        let result_node = field(body, "result")?;
        if result_node != snapshot.root()? {
            return Err(CoreLinkCodecError::Decode(
                "Link snapshot root mismatch".into(),
            ));
        }
        let kind = match tag.as_str() {
            "Call" => CoreLinkFrameKind::Call,
            "Push" => CoreLinkFrameKind::Push,
            "Watch" => match snapshot.field(result_node, "Ok")? {
                Some(success) => {
                    match decodeLink::<String>(&snapshot.value(field(success, "type")?)?)?.as_str()
                    {
                        "Snapshot" => CoreLinkFrameKind::WatchSnapshot,
                        "Opened" => CoreLinkFrameKind::WatchOpened,
                        "Closed" => CoreLinkFrameKind::WatchClosed,
                        "Event" => CoreLinkFrameKind::WatchEvent(decodeLink(
                            &snapshot.value(field(field(success, "body")?, "kind")?)?,
                        )?),
                        _ => {
                            return Err(CoreLinkCodecError::Decode(
                                "Unknown Link watch response".into(),
                            ))
                        }
                    }
                }
                None => {
                    let _: CoreLinkError =
                        decodeLink(&snapshot.value(field(result_node, "Err")?)?)?;
                    CoreLinkFrameKind::WatchError
                }
            },
            _ => {
                return Err(CoreLinkCodecError::Decode(
                    "Unknown Link response family".into(),
                ))
            }
        };
        Ok(Self {
            request_id,
            kind,
            snapshot,
            buffers: std::sync::Arc::from([]),
        })
    }
}

/// Selects one required field without materializing the containing value.
fn requiredField<'a>(
    bytes: &'a [u8],
    name: &str,
    index: usize,
) -> Result<&'a [u8], CoreLinkCodecError> {
    linkStructField(bytes, name, index)?
        .ok_or_else(|| CoreLinkCodecError::Decode(format!("Missing Link {name}")))
}

/// Selects the same named or positional fields used by Serde's tagged enums.
fn envelope<T: DeserializeOwned>(bytes: &[u8]) -> Result<(T, &[u8]), CoreLinkCodecError> {
    let tag = decodeLink(requiredField(bytes, "type", 0)?)?;
    let body = requiredField(bytes, "body", 1)?;
    // Named enums allow unknown fields. Positional enums have exactly two slots.
    if matches!(bytes.first(), Some(0x90..=0x9f | 0xdc | 0xdd))
        && linkStructField(bytes, "", 2)?.is_some()
    {
        return Err(CoreLinkCodecError::Decode(
            "Extra Link envelope field".into(),
        ));
    }
    Ok((tag, body))
}

/// Serde's adjacent-tagged struct variants require a named body map.
fn requireVariantMap(body: &[u8]) -> Result<(), CoreLinkCodecError> {
    if matches!(body.first(), Some(0x80..=0x8f | 0xde | 0xdf)) {
        Ok(())
    } else {
        Err(CoreLinkCodecError::Decode(
            "Expected Link struct variant map".into(),
        ))
    }
}

/// Decodes a standard Call/Watch/Push request without expanding its envelope.
pub fn decodeLinkRequest(bytes: &[u8]) -> Result<CoreLinkRequest, CoreLinkCodecError> {
    let (operation, body) = envelope::<Operation>(bytes)?;
    Ok(match operation {
        Operation::Call => CoreLinkRequest::Call(decodeLink(body)?),
        Operation::Watch => {
            let (operation, body) = envelope::<WatchOperation>(body)?;
            CoreLinkRequest::Watch(match operation {
                WatchOperation::Snapshot => CoreLinkWatchRequest::Snapshot(decodeLink(body)?),
                WatchOperation::Open => CoreLinkWatchRequest::Open(decodeLink(body)?),
                WatchOperation::Close => {
                    requireVariantMap(body)?;
                    #[derive(Deserialize)]
                    struct Close {
                        requestId: CoreRequestId,
                    }
                    CoreLinkWatchRequest::Close {
                        requestId: decodeLink::<Close>(body)?.requestId,
                    }
                }
            })
        }
        Operation::Push => {
            let (operation, body) = envelope::<PushOperation>(body)?;
            CoreLinkRequest::Push(match operation {
                PushOperation::Open => CoreLinkPushRequestMessage::Open(decodeLink(body)?),
                PushOperation::Item => CoreLinkPushRequestMessage::Item(decodeLink(body)?),
                PushOperation::Close => {
                    requireVariantMap(body)?;
                    #[derive(Deserialize)]
                    struct Close {
                        pushId: String,
                    }
                    CoreLinkPushRequestMessage::Close {
                        pushId: decodeLink::<Close>(body)?.pushId,
                    }
                }
            })
        }
    })
}

// A Call's application payload is already a validated CoreValue tree. Move
// it out before typed metadata validation instead of walking and rebuilding it.
#[cfg(feature = "compact-codec")]
fn decodeCallResponse(bytes: &[u8]) -> Result<CoreCallResponse, CoreLinkCodecError> {
    let mut value = crate::codec::decodeLinkValue(bytes)?;
    let result = match &mut value {
        CoreValue::Map(fields) => fields.get_mut("result"),
        CoreValue::List(fields) => fields.get_mut(1),
        _ => None,
    };
    let payload = match result {
        Some(CoreValue::Map(fields)) if fields.len() == 1 => fields.get_mut("Ok")
            .map(|value| std::mem::replace(value, CoreValue::Null)),
        _ => None,
    };
    let mut response: CoreCallResponse = fromCoreValue(value)?;
    if let Some(payload) = payload { response.result = Ok(payload); }
    Ok(response)
}
#[cfg(not(feature = "compact-codec"))]
fn decodeCallResponse(bytes: &[u8]) -> Result<CoreCallResponse, CoreLinkCodecError> { decodeLink(bytes) }

/// Decodes each response body directly into its standard typed representation.
pub fn decodeLinkResponse(bytes: &[u8]) -> Result<CoreLinkResponse, CoreLinkCodecError> {
    let (operation, body) = envelope::<Operation>(bytes)?;
    Ok(match operation {
        Operation::Call => CoreLinkResponse::Call(decodeCallResponse(body)?),
        Operation::Watch => {
            requireVariantMap(body)?;
            #[derive(Deserialize)]
            struct Watch {
                requestId: CoreRequestId,
                result: Result<CoreLinkWatchResponse, CoreLinkError>,
            }
            let Watch { requestId, result } = decodeLink(body)?;
            CoreLinkResponse::Watch { requestId, result }
        }
        Operation::Push => {
            requireVariantMap(body)?;
            #[derive(Deserialize)]
            struct Push {
                pushId: String,
                result: Result<CoreLinkPushResponse, CoreLinkError>,
            }
            let Push { pushId, result } = decodeLink(body)?;
            CoreLinkResponse::Push { pushId, result }
        }
    })
}

/// Retains binary request fields as slices of the authenticated frame.
pub fn decodeLinkRequestOwned(bytes: CoreBytes) -> Result<CoreLinkRequest, CoreLinkCodecError> {
    decodeOwnedWith(bytes, decodeLinkRequest)
}

/// Retains binary response fields as slices of the authenticated frame.
pub fn decodeLinkResponseOwned(bytes: CoreBytes) -> Result<CoreLinkResponse, CoreLinkCodecError> {
    let bytes = if crate::CoreLinkSnapshot::is_snapshot(&bytes) {
        crate::CoreLinkSnapshot::new(bytes)?.payload()?
    } else {
        bytes
    };
    decodeOwnedWith(bytes, decodeLinkResponse)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encodeLink;
    use serde_json::json;

    /// Relays the exact allocation while matching standard Watch lifecycle variants.
    #[test]
    fn response_frames_preserve_source_bytes_and_lifecycle() {
        let event = CoreEvent {
            requestId: Some(CoreRequestId("relay".into())),
            target: "test".into(),
            propertyName: "items".into(),
            kind: CoreEventKind::Completed,
            value: toCoreValue(vec![json!({"text":"unchanged","id":7}); 1000]).unwrap(),
        };
        for (response, kind) in [
            (
                CoreLinkResponse::Call(CoreCallResponse::ok(
                    CoreRequestId("relay".into()),
                    event.value.clone(),
                )),
                CoreLinkFrameKind::Call,
            ),
            (
                CoreLinkResponse::Watch {
                    requestId: CoreRequestId("relay".into()),
                    result: Ok(CoreLinkWatchResponse::Opened),
                },
                CoreLinkFrameKind::WatchOpened,
            ),
            (
                CoreLinkResponse::Watch {
                    requestId: CoreRequestId("relay".into()),
                    result: Ok(CoreLinkWatchResponse::Snapshot(event.clone())),
                },
                CoreLinkFrameKind::WatchSnapshot,
            ),
            (
                CoreLinkResponse::Watch {
                    requestId: CoreRequestId("relay".into()),
                    result: Ok(CoreLinkWatchResponse::Event(event.clone())),
                },
                CoreLinkFrameKind::WatchEvent(CoreEventKind::Completed),
            ),
            (
                CoreLinkResponse::Watch {
                    requestId: CoreRequestId("relay".into()),
                    result: Ok(CoreLinkWatchResponse::Closed),
                },
                CoreLinkFrameKind::WatchClosed,
            ),
            (
                CoreLinkResponse::Watch {
                    requestId: CoreRequestId("relay".into()),
                    result: Err(CoreLinkError::new("TEST", "source error")),
                },
                CoreLinkFrameKind::WatchError,
            ),
        ] {
            let bytes =
                crate::snapshot::encodeIndexedLinkAt(&response, &["body", "result"]).unwrap();
            let frame = CoreLinkResponseFrame::new(bytes.clone()).unwrap();
            assert_eq!(frame.kind, kind);
            assert_eq!(frame.request_id, "relay");
            assert_eq!(frame.snapshot.bytes.as_ptr(), bytes.as_ptr());
            assert!(
                (bytes.as_ptr() as usize..bytes.as_ptr() as usize + bytes.len()).contains(
                    &(frame
                        .snapshot
                        .value(frame.snapshot.root().unwrap())
                        .unwrap()
                        .as_ptr() as usize)
                )
            );
            assert_eq!(frame.decode().unwrap(), response);
            for end in 0..bytes.len().min(100) {
                assert!(CoreLinkResponseFrame::new(bytes.slice(..end)).is_err());
            }
        }
    }

    /// Named, reordered and positional envelopes keep the existing Serde schema.
    #[test]
    fn requests_match_the_standard_decoder() {
        let calls = [
            json!({"type":"Call","body":{"requestId":"1","target":"test","methodName":"call","args":{"k":[1,true]}}}),
            json!({"type":"Watch","body":{"type":"Close","body":{"requestId":"2"}}}),
            json!({"type":"Push","body":{"type":"Close","body":{"pushId":"3"}}}),
        ];
        for value in calls {
            let standard = encodeLink(&value).unwrap();
            let expected: CoreLinkRequest = decodeLink(&standard).unwrap();
            assert_eq!(decodeLinkRequest(&standard).unwrap(), expected);
            // Body precedes type and an unrelated field is ignored, as before.
            let mut reordered = vec![0x83];
            for (key, value) in [
                ("body", &value["body"]),
                ("ignored", &json!(null)),
                ("type", &value["type"]),
            ] {
                reordered.extend(encodeLink(key).unwrap());
                reordered.extend(encodeLink(value).unwrap());
            }
            assert_eq!(decodeLinkRequest(&reordered).unwrap(), expected);
            let positional = encodeLink(json!([value["type"], value["body"]])).unwrap();
            assert_eq!(
                decodeLinkRequest(&positional).unwrap(),
                decodeLink::<CoreLinkRequest>(&positional).unwrap()
            );
        }
    }

    /// Invalid selectors, duplicate fields, trailing bytes and bad bodies still fail.
    #[test]
    fn malformed_envelopes_are_rejected() {
        for value in [
            json!({"type":"Wrong","body":{}}),
            json!({"type":"Call"}),
            json!({"body":null}),
            json!({"type":"Call","body":false}),
            json!(["Call", {}, 0]),
            json!({"type":"Watch","body":{"type":"Wrong","body":{}}}),
        ] {
            let bytes = encodeLink(value).unwrap();
            assert!(decodeLinkRequest(&bytes).is_err());
            assert!(decodeLinkResponse(&bytes).is_err());
        }
        let mut duplicate = vec![0x83];
        for (key, value) in [
            ("type", json!("Call")),
            ("body", json!({})),
            ("type", json!("Call")),
        ] {
            duplicate.extend(encodeLink(key).unwrap());
            duplicate.extend(encodeLink(value).unwrap());
        }
        assert!(decodeLinkRequest(&duplicate).is_err());
        let mut bytes = encodeLink(CoreLinkResponse::Call(CoreCallResponse::ok(
            CoreRequestId("1".into()),
            CoreValue::Null,
        )))
        .unwrap();
        for end in 0..bytes.len() {
            assert!(decodeLinkResponse(&bytes[..end]).is_err());
        }
        bytes.push(0xc0);
        assert!(decodeLinkResponse(&bytes).is_err());
    }

    /// The specialized path borrows binary bytes from the same owned source scope.
    #[test]
    fn owned_decoding_keeps_binary_ranges_shared() {
        let source: CoreBytes = encodeLink(CoreLinkResponse::Call(CoreCallResponse::ok(
            CoreRequestId("1".into()),
            CoreValue::Bytes(vec![7; 1024].into()),
        )))
        .unwrap()
        .into();
        let base = source.as_ptr() as usize;
        let end = base + source.len();
        let CoreLinkResponse::Call(CoreCallResponse {
            result: Ok(CoreValue::Bytes(bytes)),
            ..
        }) = decodeLinkResponseOwned(source).unwrap()
        else {
            panic!("binary response expected")
        };
        assert!((base..end).contains(&(bytes.as_ptr() as usize)));
        assert!(bytes.try_into_mut().is_ok());
    }
}
