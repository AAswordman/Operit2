use operit_command_core::progress::{CoreCommandEvent, CoreCommandProgress};
use operit_command_core::CoreCommandOutput;
use operit_link::{CoreEventKind, CoreEventStream};
use operit_model::MessagePart::{MessagePart, MessagePartKind};
use serde::Serialize;
use std::io::Write;

/// Consumes command frames identically for local and daemon dispatch, retaining the final stdout contract.
pub(crate) async fn consume_command_stream(
    mut stream: CoreEventStream,
    json: bool,
) -> Result<CoreCommandOutput, String> {
    let mut renderer = CommandProgressRenderer::default();
    while let Some(frame) = stream.recv().await {
        let event: CoreCommandEvent =
            operit_link::fromCoreValue(frame.value).map_err(|error| error.to_string())?;
        validate_command_frame(&event, frame.kind == CoreEventKind::Completed)?;
        match event {
            CoreCommandEvent::Progress { progress } => renderer.write(progress, json)?,
            CoreCommandEvent::Completed { output } => return Ok(output),
            CoreCommandEvent::Failed { error } => return Err(error),
        }
    }
    Err("Command stream closed before its terminal result".into())
}

/// Rejects malformed terminal boundaries instead of treating disconnected observation as success.
pub(crate) fn validate_command_frame(
    event: &CoreCommandEvent,
    terminal: bool,
) -> Result<(), String> {
    if terminal == !matches!(event, CoreCommandEvent::Progress { .. }) {
        return Ok(());
    }
    Err("Command event has an invalid terminal boundary".into())
}

/// Renders real semantic replacements rather than interpreting retry output as append-only text.
#[derive(Default)]
pub(crate) struct CommandProgressRenderer {
    message: Option<(String, i64, Vec<MessagePart>)>,
}

/// Changes one indexed part in the last delivered snapshot.
#[derive(Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
enum ChatPartChange<'a> {
    Append { index: usize, text: &'a str },
    Set { index: usize, part: &'a MessagePart },
}

impl CommandProgressRenderer {
    /// Writes progress to stderr in both modes, reserving stdout for the final command result.
    pub(crate) fn write(
        &mut self,
        progress: CoreCommandProgress,
        json: bool,
    ) -> Result<(), String> {
        let text = self.render(progress, json)?;
        if text.is_empty() {
            return Ok(());
        }
        let mut stderr = std::io::stderr().lock();
        stderr
            .write_all(text.as_bytes())
            .and_then(|_| stderr.flush())
            .map_err(|error| error.to_string())
    }

    /// Emits changes relative to the last snapshot received by this CLI invocation.
    fn render(&mut self, progress: CoreCommandProgress, json: bool) -> Result<String, String> {
        if json && !matches!(&progress, CoreCommandProgress::ChatSnapshot { .. }) {
            return json_line(&progress);
        }
        match progress {
            CoreCommandProgress::ChatSubmitting { chatId } => {
                Ok(format!("Submitting to chat {chatId}\n"))
            }
            CoreCommandProgress::ObservationFailed { message } => {
                Ok(format!("Progress observation failed: {message}\n"))
            }
            CoreCommandProgress::ChatSnapshot {
                chatId,
                messageTimestamp,
                parts,
            } => {
                let previous = self.message.replace((chatId, messageTimestamp, parts));
                let (chat_id, timestamp, parts) = self.message.as_ref().unwrap();
                let previous = match previous.as_ref() {
                    Some((id, time, previous)) if id == chat_id && time == timestamp => {
                        Some(previous.as_slice())
                    }
                    _ => None,
                };
                if json {
                    return render_json_delta(chat_id, *timestamp, previous, parts);
                }
                let previous = previous.unwrap_or_default();
                let replaced = previous.iter().any(|old| {
                    parts
                        .iter()
                        .find(|part| part.partId == old.partId)
                        .map_or(true, |part| {
                            part.kind != old.kind || !part.content.starts_with(&old.content)
                        })
                });
                let mut text = String::new();
                if replaced {
                    text.push_str(&format!("\n[message {messageTimestamp} replaced]\n"));
                }
                for part in parts {
                    let old = if replaced {
                        None
                    } else {
                        previous.iter().find(|old| old.partId == part.partId)
                    };
                    if old == Some(part) {
                        continue;
                    }
                    match part.kind {
                        MessagePartKind::Markdown | MessagePartKind::Thinking => {
                            if old.is_none() {
                                text.push_str(&format!("\n[{:?}]\n", part.kind));
                            }
                            let offset = old.map_or(0, |old| old.content.len());
                            text.push_str(&part.content[offset..]);
                        }
                        MessagePartKind::ToolCall
                        | MessagePartKind::ToolResult
                        | MessagePartKind::Status => {
                            text.push_str(&format!("\n[{:?}]", part.kind));
                            if let Some(name) = &part.toolName {
                                text.push_str(&format!(" {name}"));
                            }
                            if let Some(status) = part.attributes.get("status") {
                                text.push_str(&format!(" ({status})"));
                            }
                            text.push_str(&format!(" {}\n", part.content));
                        }
                        // Hidden provider continuation metadata never enters command output.
                        MessagePartKind::Meta => {}
                    }
                }
                Ok(text)
            }
        }
    }
}

/// Encodes one JSON progress event on its own line.
fn json_line(event: &impl Serialize) -> Result<String, String> {
    serde_json::to_string(event)
        .map(|text| text + "\n")
        .map_err(|error| error.to_string())
}

/// Appends content when it extends the same part and its semantic metadata is unchanged.
pub(crate) fn appended_content<'a>(old: &MessagePart, part: &'a MessagePart) -> Option<&'a str> {
    if old.partId == part.partId
        && old.sequence == part.sequence
        && old.kind == part.kind
        && old.toolCallId == part.toolCallId
        && old.toolName == part.toolName
        && old.attributes == part.attributes
    {
        part.content.strip_prefix(&old.content)
    } else {
        None
    }
}

/// Serializes only changed parts, using a final part count to express tail removals.
fn render_json_delta(
    chat_id: &str,
    timestamp: i64,
    previous: Option<&[MessagePart]>,
    parts: &[MessagePart],
) -> Result<String, String> {
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Delta<'a> {
        #[serde(rename = "type")]
        event_type: &'static str,
        chat_id: &'a str,
        message_timestamp: i64,
        part_count: usize,
        changes: Vec<ChatPartChange<'a>>,
    }

    let old_parts = previous.unwrap_or_default();
    let mut changes = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        let old = old_parts.get(index);
        if old == Some(part) {
            continue;
        }
        changes.push(match old.and_then(|old| appended_content(old, part)) {
            Some(text) => ChatPartChange::Append { index, text },
            None => ChatPartChange::Set { index, part },
        });
    }
    if previous.is_some() && old_parts.len() == parts.len() && changes.is_empty() {
        return Ok(String::new());
    }
    json_line(&Delta {
        event_type: "chat_delta",
        chat_id,
        message_timestamp: timestamp,
        part_count: parts.len(),
        changes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Creates one native message replacement without introducing another text parser.
    fn snapshot(text: &str) -> CoreCommandProgress {
        CoreCommandProgress::ChatSnapshot {
            chatId: "chat".into(),
            messageTimestamp: 1,
            parts: vec![MessagePart::markdown("body".into(), 0, text.into())],
        }
    }

    /// Streams Unicode suffixes and explicitly identifies rollback instead of silently concatenating it.
    #[test]
    fn renderer_handles_append_replacement_and_unchanged_snapshots() {
        let mut renderer = CommandProgressRenderer::default();
        assert!(renderer
            .render(snapshot("你好"), false)
            .unwrap()
            .ends_with("你好"));
        assert_eq!(
            renderer.render(snapshot("你好世界"), false).unwrap(),
            "世界"
        );
        assert_eq!(renderer.render(snapshot("你好世界"), false).unwrap(), "");
        let rollback = renderer.render(snapshot("重试"), false).unwrap();
        assert!(rollback.contains("replaced"));
        assert!(rollback.ends_with("重试"));
        assert!(renderer
            .render(
                CoreCommandProgress::ChatSnapshot {
                    chatId: "chat".into(),
                    messageTimestamp: 1,
                    parts: Vec::new(),
                },
                false
            )
            .unwrap()
            .contains("replaced"));
    }

    /// JSON progress distinguishes appends, rollback, metadata changes, and part removal.
    #[test]
    fn json_progress_serializes_only_changed_parts() {
        let mut renderer = CommandProgressRenderer::default();
        let body = MessagePart::markdown("body".into(), 0, "你好".into());
        let tool = MessagePart::toolResult(
            "tool".into(),
            1,
            None,
            "test".into(),
            "running".into(),
            "output".into(),
        );
        let mut done = tool.clone();
        done.attributes.insert("status".into(), "done".into());
        let mut appended = body.clone();
        appended.content.push_str("世界");
        let rolled_back = MessagePart::markdown("body".into(), 0, "重试".into());
        for (parts, changes) in [
            (
                vec![body.clone(), tool.clone()],
                serde_json::json!([
                    {"op":"set", "index":0, "part":body}, {"op":"set", "index":1, "part":tool},
                ]),
            ),
            (
                vec![appended.clone(), tool],
                serde_json::json!([
                    {"op":"append", "index":0, "text":"世界"},
                ]),
            ),
            (
                vec![appended, done.clone()],
                serde_json::json!([
                    {"op":"set", "index":1, "part":done},
                ]),
            ),
            (
                vec![rolled_back.clone()],
                serde_json::json!([
                    {"op":"set", "index":0, "part":rolled_back},
                ]),
            ),
            (vec![], serde_json::json!([])),
        ] {
            let part_count = parts.len();
            let event = CoreCommandProgress::ChatSnapshot {
                chatId: "chat".into(),
                messageTimestamp: 1,
                parts,
            };
            let delta = renderer.render(event.clone(), true).unwrap();
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(&delta).unwrap(),
                serde_json::json!({
                    "type":"chat_delta", "chatId":"chat", "messageTimestamp":1,
                    "partCount":part_count, "changes":changes,
                })
            );
            assert_eq!(renderer.render(event, true).unwrap(), "");
        }
    }

    /// Requires progress and terminal results to use the corresponding frame boundary.
    #[test]
    fn terminal_boundaries_are_validated() {
        let event = CoreCommandEvent::Progress {
            progress: snapshot("actual output"),
        };
        assert!(validate_command_frame(&event, false).is_ok());
        assert!(validate_command_frame(&event, true).is_err());
        let failed = CoreCommandEvent::Failed {
            error: "failure".into(),
        };
        assert!(validate_command_frame(&failed, true).is_ok());
        assert!(validate_command_frame(&failed, false).is_err());
    }

    /// A closed observation stream without a receipt never becomes command success.
    #[tokio::test]
    async fn premature_eof_is_an_error() {
        let (sender, stream) = CoreEventStream::boundedChannel(1);
        drop(sender);
        assert!(consume_command_stream(stream, true)
            .await
            .unwrap_err()
            .contains("terminal"));
    }
}
