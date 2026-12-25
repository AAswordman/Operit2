//! Operit JSON files contain one document or an array of documents of the same kind.
use std::collections::HashSet;
use std::io::{BufRead, Read, Seek, SeekFrom, Write};

use super::ChatJson::{self, Document};
use super::ModelJson;
use crate::services::SnapshotImportManager::JsonTransferPreview;

pub(crate) const MODEL_BYTES: usize = 1024 * 1024;

/// Writes each selected record directly to the host output stream.
pub(crate) fn write<T: Eq + std::hash::Hash>(
    mut writer: impl Write,
    items: Vec<T>,
    mut emit: impl FnMut(&mut dyn Write, T) -> Result<(), String>,
) -> Result<(), String> {
    if items.is_empty() || items.iter().collect::<HashSet<_>>().len() != items.len() {
        return Err("Select one or more distinct items".into());
    }
    writer.write_all(b"[\n").map_err(|e| e.to_string())?;
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            writer.write_all(b",\n").map_err(|e| e.to_string())?;
        }
        emit(&mut writer, item).map_err(|e| format!("Item {}: {e}", index + 1))?;
    }
    writer.write_all(b"\n]").map_err(|e| e.to_string())
}

/// Peeks past exactly the whitespace allowed between JSON tokens.
fn token(input: &mut impl BufRead) -> Result<Option<u8>, String> {
    loop {
        let bytes = input.fill_buf().map_err(|e| e.to_string())?;
        match bytes.first().copied() {
            Some(b' ' | b'\r' | b'\n' | b'\t') => input.consume(1),
            other => return Ok(other),
        }
    }
}

/// Lets serde consume one nested object at a time, checking array framing and trailing input here.
fn walk<R: BufRead + Seek>(
    input: &mut R,
    headersOnly: bool,
    mut visit: impl FnMut(Document, &mut R, u64, u64) -> Result<(), String>,
) -> Result<bool, String> {
    let array = token(input)? == Some(b'[');
    if array {
        input.consume(1);
    }
    loop {
        if token(input)? != Some(b'{') {
            return Err("Expected an Operit JSON object".into());
        }
        let start = input.stream_position().map_err(|e| e.to_string())?;
        let entry = ChatJson::readOne(&mut *input, headersOnly)?;
        let length = input.stream_position().map_err(|e| e.to_string())? - start;
        if entry == Document::Model && length > MODEL_BYTES as u64 {
            return Err("Model JSON exceeds 1 MiB".into());
        }
        visit(entry, input, start, length)?;
        if !array {
            break;
        }
        match token(input)? {
            Some(b',') => input.consume(1),
            Some(b']') => {
                input.consume(1);
                break;
            }
            _ => return Err("Expected ',' or ']' in Operit JSON array".into()),
        }
    }
    if token(input)?.is_some() {
        return Err("Trailing data after Operit JSON".into());
    }
    Ok(array)
}

/// Keeps only a display name and totals, validating each model within its own byte limit.
pub(crate) fn inspect(input: &mut (impl BufRead + Seek)) -> Result<JsonTransferPreview, String> {
    let mut summary = JsonTransferPreview {
        kind: String::new(),
        name: String::new(),
        itemCount: 0,
        messageCount: 0,
    };
    let array = walk(input, false, |entry, source, start, length| {
        let (kind, name, messages) = match entry {
            Document::Chat { title, count } => ("chat", title, count),
            Document::Model => {
                source
                    .seek(SeekFrom::Start(start))
                    .map_err(|e| e.to_string())?;
                ("model", ModelJson::inspectModel(source.take(length))?, 0)
            }
        };
        if summary.itemCount == 0 {
            summary.kind = kind.into();
            summary.name = name;
        } else if summary.kind != kind {
            return Err("Keep chats and models in separate JSON files".into());
        }
        summary.itemCount = summary
            .itemCount
            .checked_add(1)
            .ok_or("Too many JSON items")?;
        summary.messageCount = summary
            .messageCount
            .checked_add(messages)
            .ok_or("Too many messages")?;
        Ok(())
    })?;
    if array {
        summary.kind.push('s');
    }
    Ok(summary)
}

/// Replays a validated immutable source, isolating each object from the following delimiter.
pub(crate) fn import(
    input: &mut (impl BufRead + Seek),
    mut persist: impl FnMut(Document, &mut dyn Read) -> Result<String, String>,
) -> Result<Vec<String>, String> {
    input.rewind().map_err(|e| e.to_string())?;
    let mut ids = Vec::new();
    let result = walk(input, true, |entry, source, start, length| {
        source
            .seek(SeekFrom::Start(start))
            .map_err(|e| e.to_string())?;
        let mut item = source.take(length);
        ids.push(persist(entry, &mut item)?);
        Ok(())
    });
    result.map_err(|e| format!("Imported {} items before failure: {e}", ids.len()))?;
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    const CHAT: &str =
        r#"{"archiveType":"operit.chat","formatVersion":1,"title":"a, ] }","messages":[]}"#;

    /// Exercises bounded replay of two objects and rejects malformed suffixes before import.
    #[test]
    fn json_selection_round_trip() {
        let mut bytes = Vec::new();
        write(&mut bytes, vec![1, 2], |out, _| {
            out.write_all(CHAT.as_bytes()).map_err(|e| e.to_string())
        })
        .unwrap();
        let mut input = Cursor::new(bytes);
        let summary = inspect(&mut input).unwrap();
        assert_eq!((summary.kind.as_str(), summary.itemCount), ("chats", 2));
        let ids = import(&mut input, |_, reader| {
            ChatJson::readChat(reader, &mut |_| unreachable!())?;
            Ok("new".into())
        })
        .unwrap();
        assert_eq!(ids, ["new", "new"]);
        assert_eq!(inspect(&mut Cursor::new(CHAT)).unwrap().kind, "chat");
        for invalid in [
            "[]".into(),
            format!("[{CHAT},]"),
            format!("[{CHAT},{{}}]"),
            format!("{CHAT}{CHAT}"),
        ] {
            assert!(inspect(&mut Cursor::new(invalid)).is_err());
        }
    }
}
