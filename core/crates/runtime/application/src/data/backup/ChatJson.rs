//! Single-conversation interchange. Only one message (including its revisions) is decoded at a time.
use std::cell::Cell;
use std::fmt;
use std::io::{self, Read, Write};

#[cfg(test)]
use operit_model::ChatMessage::ChatMessage;
use operit_model::OperitChatArchive::OperitArchivedMessage;
use operit_store::repository::ChatHistoryManager::ChatHistoryManager;
use serde::de::{DeserializeSeed, Error, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::Deserializer;

const RECORD_BYTES: usize = 8 * 1024 * 1024;
const TITLE_BYTES: usize = 16 * 1024;
type SendSink<'a> = dyn FnMut(OperitArchivedMessage) -> Result<(), String> + Send + 'a;
type Sink<'a> = dyn FnMut(OperitArchivedMessage) -> Result<(), String> + 'a;

#[derive(Debug, PartialEq)]
pub(crate) enum Document {
    Chat { title: String, count: i32 },
    Model,
}

/// Writes the persisted conversation without exporting local chat or workspace identities.
pub(crate) async fn exportChat(
    manager: &ChatHistoryManager,
    chatId: String,
    writer: impl Write + Send,
) -> Result<(), String> {
    let title = manager
        .getChatTitle(chatId.clone()).await
        .map_err(|e| e.to_string())?
        .ok_or("Chat does not exist")?;
    writeChat(writer, async |emit| {
        manager.exportChatMessages(&chatId, emit).await?;
        Ok(title)
    }).await
}

/// Writes messages in order without retaining the entire conversation.
async fn writeChat(
    mut writer: impl Write + Send,
    produce: impl AsyncFnOnce(&mut SendSink<'_>) -> Result<String, String>,
) -> Result<(), String> {
    writer
        .write_all(br#"{"archiveType":"operit.chat","formatVersion":1,"messages":["#)
        .map_err(|e| e.to_string())?;
    let mut first = true;
    let title = produce(&mut |message| {
        if !first {
            writer.write_all(b",").map_err(|e| e.to_string())?;
        }
        first = false;
        serde_json::to_writer(LimitedWriter::new(&mut writer, RECORD_BYTES - 2), &message)
            .map_err(|e| e.to_string())
    }).await?;
    if title.len() > TITLE_BYTES {
        return Err("Chat title exceeds 16 KiB".into());
    }
    writer
        .write_all(br#"],"title":"#)
        .map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut writer, &title).map_err(|e| e.to_string())?;
    writer.write_all(b"}").map_err(|e| e.to_string())
}

/// Caps each emitted item independently so exports always fit the corresponding reader.
pub(crate) struct LimitedWriter<W> {
    inner: W,
    left: usize,
}

impl<W> LimitedWriter<W> {
    /// Starts a new per-item byte allowance.
    pub(crate) fn new(inner: W, left: usize) -> Self {
        Self { inner, left }
    }
}

impl<W: Write> Write for LimitedWriter<W> {
    /// Rejects oversized items before publishing the staged file.
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.left {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "JSON record exceeds its size limit",
            ));
        }
        let n = self.inner.write(bytes)?;
        self.left -= n;
        Ok(n)
    }

    /// Flushes the shared staged output.
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

/// Decodes one object, leaving its container delimiter for the batch reader.
pub(crate) fn readOne(input: impl Read, headersOnly: bool) -> Result<Document, String> {
    let mode = if headersOnly {
        Mode::Header
    } else {
        Mode::Native
    };
    parse(input, mode, &mut |_| Ok(()))
}

/// Decodes the immutable file inside the import transaction, including its closing delimiter.
pub(crate) fn readChat(input: impl Read, emit: &mut Sink<'_>) -> Result<(), String> {
    match parse(input, Mode::Native, emit)? {
        Document::Chat { .. } => Ok(()),
        Document::Model => Err("Expected an Operit chat".into()),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Header,
    Native,
}

/// Bounds individual strings and nested records even for malformed or truncated documents.
struct RecordReader<'a, R> {
    input: R,
    remaining: &'a Cell<usize>,
}

impl<R: Read> Read for RecordReader<'_, R> {
    /// Applies a fresh budget at each array element boundary.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = self.remaining.get();
        if left == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "JSON record exceeds 8 MiB",
            ));
        }
        let limit = buf.len().min(left);
        let n = self.input.read(&mut buf[..limit])?;
        self.remaining.set(left - n);
        Ok(n)
    }
}

/// Decodes one Operit object with a separate memory allowance for each message.
fn parse(input: impl Read, mode: Mode, emit: &mut Sink<'_>) -> Result<Document, String> {
    let remaining = Cell::new(RECORD_BYTES);
    let mut decoder = serde_json::Deserializer::from_reader(RecordReader {
        input,
        remaining: &remaining,
    });
    let document = (&mut decoder)
        .deserialize_map(Envelope(Messages {
            mode,
            remaining: &remaining,
            emit,
        }))
        .map_err(|e| e.to_string())?;
    Ok(document)
}

struct Messages<'a> {
    mode: Mode,
    remaining: &'a Cell<usize>,
    emit: &'a mut Sink<'a>,
}

struct Envelope<'a>(Messages<'a>);

impl<'de> Visitor<'de> for Envelope<'_> {
    type Value = Document;

    /// Describes the root value accepted by the selected import operation.
    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a JSON document with a messages array or an Operit model")
    }

    /// Handles both field orders and rejects duplicate discriminators or payloads.
    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<Document, A::Error> {
        let (mut kind, mut version, mut title, mut count) = (None, None, None, None);
        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "archiveType" if kind.is_none() => kind = Some(map.next_value::<String>()?),
                "formatVersion" if version.is_none() => version = Some(map.next_value::<u32>()?),
                "title" if title.is_none() => {
                    let name = map.next_value::<String>()?;
                    if name.len() > TITLE_BYTES {
                        return Err(A::Error::custom("Chat title exceeds 16 KiB"));
                    }
                    title = Some(name);
                }
                "messages" if count.is_none() => count = Some(map.next_value_seed(&mut self.0)?),
                "archiveType" | "formatVersion" | "title" | "messages" => {
                    return Err(A::Error::custom("Duplicate JSON field"))
                }
                _ => {
                    map.next_value::<IgnoredAny>()?;
                }
            }
        }
        match (kind.as_deref(), version) {
            (Some("operit.chat"), Some(1)) => Ok(Document::Chat {
                title: title.ok_or_else(|| A::Error::missing_field("title"))?,
                count: count.ok_or_else(|| A::Error::missing_field("messages"))?,
            }),
            (Some("operit.model"), Some(1)) if count.is_none() => Ok(Document::Model),
            _ => Err(A::Error::custom(
                "Unsupported Operit archiveType or formatVersion",
            )),
        }
    }
}

impl<'de> DeserializeSeed<'de> for &mut Messages<'_> {
    type Value = i32;

    /// Keeps the caller's sink attached when entering the nested messages array.
    fn deserialize<D: Deserializer<'de>>(self, decoder: D) -> Result<i32, D::Error> {
        decoder.deserialize_seq(self)
    }
}

impl<'de> Visitor<'de> for &mut Messages<'_> {
    type Value = i32;

    /// Describes the expected payload for serde errors.
    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("an array of messages")
    }

    /// Validates ordering and revisions while handing each complete message to the sink.
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<i32, A::Error> {
        let mut count = 0_i32;
        let mut previous = None;
        loop {
            self.remaining.set(RECORD_BYTES);
            let item = match self.mode {
                Mode::Header => {
                    if seq.next_element::<IgnoredAny>()?.is_none() {
                        break;
                    }
                    continue;
                }
                Mode::Native => {
                    let Some(message) = seq.next_element::<OperitArchivedMessage>()? else {
                        break;
                    };
                    let base = &message.baseMessage;
                    if previous.is_some_and(|last| base.timestamp <= last) {
                        return Err(A::Error::custom(
                            "Message timestamps must be strictly increasing",
                        ));
                    }
                    previous = Some(base.timestamp);
                    if base.variantCount != message.variants.len() as i32 + 1
                        || !(0..base.variantCount).contains(&base.selectedVariantIndex)
                        || message
                            .variants
                            .iter()
                            .enumerate()
                            .any(|(i, v)| v.variantIndex != i as i32 + 1)
                    {
                        return Err(A::Error::custom("Invalid message revisions"));
                    }
                    message
                }
            };
            count = count
                .checked_add(1)
                .ok_or_else(|| A::Error::custom("Too many messages"))?;
            (self.emit)(item).map_err(A::Error::custom)?;
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies text fidelity and incremental consumption of an Operit conversation.
    #[tokio::test]
    async fn chat_json_round_trip() {
        let mut output = Vec::new();
        writeChat(&mut output, async |emit| {
            for (sender, text) in [("user", "你\n好"), ("ai", "yes")] {
                emit(OperitArchivedMessage {
                    baseMessage: ChatMessage::new_with_markdown(sender.into(), text.into()),
                    variants: Vec::new(),
                })?;
            }
            Ok("往来".into())
        }).await
        .unwrap();
        assert_eq!(
            readOne(output.as_slice(), false).unwrap(),
            Document::Chat {
                title: "往来".into(),
                count: 2
            }
        );
        let mut messages = Vec::new();
        readChat(output.as_slice(), &mut |m| {
            messages.push((m.baseMessage.sender.clone(), m.baseMessage.displayText()));
            Ok(())
        })
        .unwrap();
        assert_eq!(
            messages,
            [
                ("user".into(), "你\n好".into()),
                ("ai".into(), "yes".into())
            ]
        );
        let mut truncated = output.as_slice();
        let failure =
            readChat(&mut truncated, &mut |_| Err("stop after first".into())).unwrap_err();
        assert!(failure.starts_with("stop after first"));
        assert!(truncated.len() > 100);
    }

    /// Rejects foreign, truncated and unsupported input.
    #[test]
    fn chat_json_invalid_documents() {
        for invalid in [
            r#"{"messages":[],"title":"x"}"#,
            r#"{"archiveType":"operit.chat","formatVersion":1,"messages":[]"#,
            r#"{"archiveType":"operit.chat","formatVersion":2,"title":"x","messages":[]}"#,
        ] {
            assert!(readOne(invalid.as_bytes(), false).is_err());
        }
    }
}
