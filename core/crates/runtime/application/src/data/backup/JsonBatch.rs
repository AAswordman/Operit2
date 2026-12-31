//! Operit JSON files contain one document or an array of documents of the same kind.
use std::collections::HashSet;
use std::io::{BufRead, Read, Seek, SeekFrom, Write};

use super::ChatJson::{self, Document};
use super::ModelJson;
use crate::services::SnapshotImportManager::JsonTransferPreview;

pub(crate) const MODEL_BYTES: usize = 1024 * 1024;

/// Writes each selected record directly to the host output stream.
pub(crate) async fn write<T: Eq + std::hash::Hash, W: Write + Send, C>(
    writer: &mut W,
    items: Vec<T>,
    context: &mut C,
    mut emit: impl for<'a> FnMut(&'a mut W, &'a mut C, T)
        -> futures_util::future::BoxFuture<'a, Result<(), String>>,
) -> Result<(), String> {
    if items.is_empty() || items.iter().collect::<HashSet<_>>().len() != items.len() {
        return Err("Select one or more distinct items".into());
    }
    writer.write_all(b"[\n").map_err(|e| e.to_string())?;
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            writer.write_all(b",\n").map_err(|e| e.to_string())?;
        }
        emit(writer, context, item)
            .await
            .map_err(|e| format!("Item {}: {e}", index + 1))?;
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

/// Consumes an optional array opening and reports whether more than one object is allowed.
fn begin(input: &mut impl BufRead) -> Result<bool, String> {
    let array = token(input)? == Some(b'[');
    if array {
        input.consume(1);
    }
    Ok(array)
}

/// Reads one object and records its bounded byte range for replay.
fn readEntry(input: &mut (impl BufRead + Seek), headersOnly: bool) -> Result<(Document, u64, u64), String> {
    if token(input)? != Some(b'{') {
        return Err("Expected an Operit JSON object".into());
    }
    let start = input.stream_position().map_err(|e| e.to_string())?;
    let entry = ChatJson::readOne(&mut *input, headersOnly)?;
    let length = input.stream_position().map_err(|e| e.to_string())? - start;
    if entry == Document::Model && length > MODEL_BYTES as u64 {
        return Err("Model JSON exceeds 1 MiB".into());
    }
    Ok((entry, start, length))
}

/// Advances to the next object or verifies that the selection ended without trailing data.
fn advance(input: &mut impl BufRead, array: bool) -> Result<bool, String> {
    if array {
        match token(input)? {
            Some(b',') => {
                input.consume(1);
                return Ok(true);
            }
            Some(b']') => input.consume(1),
            _ => return Err("Expected ',' or ']' in Operit JSON array".into()),
        }
    }
    if token(input)?.is_some() {
        return Err("Trailing data after Operit JSON".into());
    }
    Ok(false)
}

/// Keeps only a display name and totals, validating each model within its own byte limit.
pub(crate) fn inspect(input: &mut (impl BufRead + Seek)) -> Result<JsonTransferPreview, String> {
    let mut summary = JsonTransferPreview {
        kind: String::new(),
        name: String::new(),
        itemCount: 0,
        messageCount: 0,
    };
    let array = begin(input)?;
    loop {
        let (entry, start, length) = readEntry(input, false)?;
        let (kind, name, messages) = match entry {
            Document::Chat { title, count } => ("chat", title, count),
            Document::Model => {
                input
                    .seek(SeekFrom::Start(start))
                    .map_err(|e| e.to_string())?;
                ("model", ModelJson::inspectModel(input.take(length))?, 0)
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
        if !advance(input, array)? {
            break;
        }
    }
    if array {
        summary.kind.push('s');
    }
    Ok(summary)
}

/// Replays a validated immutable source, isolating each object from the following delimiter.
pub(crate) async fn import(
    input: &mut (impl BufRead + Seek + Send),
    mut persist: impl AsyncFnMut(Document, &mut (dyn Read + Send)) -> Result<String, String>,
) -> Result<Vec<String>, String> {
    input.rewind().map_err(|e| e.to_string())?;
    let mut ids = Vec::new();
    let result: Result<(), String> = async {
        let array = begin(input)?;
        loop {
            let (entry, start, length) = readEntry(input, true)?;
            input.seek(SeekFrom::Start(start)).map_err(|e| e.to_string())?;
            let mut item = (&mut *input).take(length);
            ids.push(persist(entry, &mut item).await?);
            if !advance(input, array)? {
                return Ok(());
            }
        }
    }.await;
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
    #[tokio::test]
    async fn json_selection_round_trip() {
        let mut bytes = Vec::new();
        write(&mut bytes, vec![1, 2], &mut (), |out, _, _| {
            Box::pin(async move { out.write_all(CHAT.as_bytes()).map_err(|e| e.to_string()) })
        })
        .await
        .unwrap();
        let mut input = Cursor::new(bytes);
        let summary = inspect(&mut input).unwrap();
        assert_eq!((summary.kind.as_str(), summary.itemCount), ("chats", 2));
        let ids = import(&mut input, async |_, reader| {
            ChatJson::readChat(reader, &mut |_| unreachable!())?;
            Ok("new".into())
        })
        .await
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
