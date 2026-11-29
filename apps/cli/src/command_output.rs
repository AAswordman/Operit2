use operit_command_core::progress::{CoreCommandEvent, CoreCommandProgress};
use operit_command_core::CoreCommandOutput;
use operit_link::{CoreEventKind, CoreEventStream};
use operit_model::MessagePart::{MessagePart, MessagePartKind};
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
            CoreCommandEvent::Progress { progress } => renderer.write(&progress, json)?,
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
    message: Option<(i64, Vec<MessagePart>)>,
}

impl CommandProgressRenderer {
    /// Writes progress to stderr in both modes, reserving stdout for the final command result.
    pub(crate) fn write(
        &mut self,
        progress: &CoreCommandProgress,
        json: bool,
    ) -> Result<(), String> {
        let text = self.render(progress, json)?;
        let mut stderr = std::io::stderr().lock();
        stderr
            .write_all(text.as_bytes())
            .and_then(|_| stderr.flush())
            .map_err(|error| error.to_string())
    }

    /// Emits JSON replacement snapshots or human-readable changes from actual message parts.
    fn render(&mut self, progress: &CoreCommandProgress, json: bool) -> Result<String, String> {
        if json {
            return serde_json::to_string(progress)
                .map(|text| text + "\n")
                .map_err(|error| error.to_string());
        }
        match progress {
            CoreCommandProgress::ChatSubmitting { chatId } => {
                Ok(format!("Submitting to chat {chatId}\n"))
            }
            CoreCommandProgress::ObservationFailed { message } => {
                Ok(format!("Progress observation failed: {message}\n"))
            }
            CoreCommandProgress::ChatSnapshot {
                messageTimestamp,
                parts,
                ..
            } => {
                let previous = match self.message.replace((*messageTimestamp, parts.clone())) {
                    Some((timestamp, previous)) if timestamp == *messageTimestamp => previous,
                    _ => Vec::new(),
                };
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
                    }
                }
                Ok(text)
            }
        }
    }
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
            .render(&snapshot("你好"), false)
            .unwrap()
            .ends_with("你好"));
        assert_eq!(
            renderer.render(&snapshot("你好世界"), false).unwrap(),
            "世界"
        );
        assert_eq!(renderer.render(&snapshot("你好世界"), false).unwrap(), "");
        let rollback = renderer.render(&snapshot("重试"), false).unwrap();
        assert!(rollback.contains("replaced"));
        assert!(rollback.ends_with("重试"));
        assert!(renderer
            .render(
                &CoreCommandProgress::ChatSnapshot {
                    chatId: "chat".into(),
                    messageTimestamp: 1,
                    parts: Vec::new(),
                },
                false
            )
            .unwrap()
            .contains("replaced"));
    }

    /// JSON progress remains a complete replacement document with an explicit event type.
    #[test]
    fn json_progress_roundtrips_and_terminal_boundaries_are_validated() {
        let progress = snapshot("actual output");
        let text = CommandProgressRenderer::default()
            .render(&progress, true)
            .unwrap();
        assert_eq!(
            serde_json::from_str::<CoreCommandProgress>(&text).unwrap(),
            progress
        );
        let event = CoreCommandEvent::Progress { progress };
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
