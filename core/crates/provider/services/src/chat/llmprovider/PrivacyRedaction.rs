//! Request-local text redaction at the semantic provider boundary.
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

use operit_model::AiResponseStream::{AiResponseEvent as Event, AiResponseStream};
use operit_model::MessagePart::{MessagePart, MessagePartKind};
use operit_model::MessagePartData::ToolArgumentValue;
use operit_util::stream::Stream::{CollectFuture, Stream};
use regex::Regex;
use serde_json::Value;

use super::AIService::{AIService, AiServiceError, SendMessageRequest};
use crate::runtime_support::ProviderPrivacyDetector;

// Anchored values complement the neural spans. Never cut an overlapping detection short.
static FIELDS: LazyLock<Vec<(&str, Regex)>> = LazyLock::new(|| {
    [
        ("EMAIL", r"(?i)([a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,})"),
        ("PHONE", r"((?:\+?86[ -]?)?1[3-9][0-9][ -]?[0-9]{4}[ -]?[0-9]{4})"),
        ("ID", r"([1-9][0-9]{5}(?:19|20)[0-9]{9}[0-9Xx])"),
        ("ID", r"(?i)(?:身份证号?|证件号码?|护照号|保单号|订单号|学号|工号|运单号|车架号|就诊卡号|病历号|社保卡号|passport number|employee[_ ]id)[是为：:= \t]*([a-z0-9][a-z0-9_-]{4,29})"),
        ("ACCOUNT", r"(?:银行卡号?|银行账号|收款账户|信用卡|水电户号|缴费户号)[是为：:= \t]*([0-9](?:[ -]?[0-9]){8,22})"),
        ("SECRET", r#"(?i)(?:api[_-]?key|password|passwd|access[_-]?token|secret|token|密码|口令|验证码|取件码|提取码)["']?[ \t]*(?:[:：=]|是|为)[ \t]*["']?([^\s"',;，。；}\]]+)"#),
        ("SECRET", r"(?i)\bBearer[ \t]+([a-z0-9._~+/=-]+)"),
        ("SECRET", r#"(?i)(?:setItem|putString|setHeader)\s*\(\s*["'][\w.-]*(?:token|password|api[_-]?key|secret)["']\s*,\s*["']([^"'\r\n]+)["']"#),
    ].into_iter().map(|(label, pattern)| (label, Regex::new(pattern).expect("valid privacy pattern"))).collect()
});

/// Collects actual string values while preserving tool call keys, numbers and protocol IDs.
fn arguments<'a>(arg: &'a mut ToolArgumentValue, fields: &mut Vec<&'a mut String>) {
    match arg {
        ToolArgumentValue::String { text } => fields.push(text),
        ToolArgumentValue::Array { items } => items.iter_mut().for_each(|v| arguments(v, fields)),
        ToolArgumentValue::Object { fields: object } => object
            .values
            .values_mut()
            .for_each(|v| arguments(v, fields)),
        _ => {}
    }
}

/// Visits text fields in a semantic part without rewriting opaque vendor continuation data.
fn part_fields<'a>(part: &'a mut MessagePart, fields: &mut Vec<&'a mut String>) {
    fields.push(&mut part.content);
    if let Some(args) = &mut part.arguments {
        for value in args.values.values_mut() {
            arguments(value, fields);
        }
    }
}

/// Includes user-visible metadata such as workspace paths sent by plugin providers.
fn metadata<'a>(value: &'a mut Value, fields: &mut Vec<&'a mut String>) {
    match value {
        Value::String(text) => fields.push(text),
        Value::Array(items) => items.iter_mut().for_each(|v| metadata(v, fields)),
        Value::Object(items) => items.values_mut().for_each(|v| metadata(v, fields)),
        _ => {}
    }
}

/// Stores only replacements belonging to this one outgoing request.
#[derive(Default)]
pub(super) struct Replacements(BTreeMap<String, String>);

/// Masks only the outgoing copy, before any vendor or plugin serializer can see the history.
pub(super) async fn mask(
    request: &mut SendMessageRequest,
    detect: ProviderPrivacyDetector,
) -> Result<Replacements, AiServiceError> {
    let mut fields = Vec::new();
    for turn in &mut request.chat_history {
        fields.push(&mut turn.content);
        for part in &mut turn.parts {
            part_fields(part, &mut fields);
        }
        for value in turn.metadata.values_mut() {
            metadata(value, &mut fields);
        }
    }
    fields.retain(|text| !text.is_empty());
    let mut reverse = Replacements::default();
    if fields.is_empty() {
        return Ok(reverse);
    }
    let texts = fields.iter().map(|text| text.to_string()).collect();
    let detections = detect(texts).await.map_err(AiServiceError::RequestFailed)?;
    if detections.len() != fields.len() {
        return Err(AiServiceError::RequestFailed(
            "Incomplete local privacy results".into(),
        ));
    }
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let nonce = &nonce[..12];
    let mut tokens = HashMap::new();
    for (text, mut spans) in fields.into_iter().zip(detections) {
        for (label, pattern) in FIELDS.iter() {
            for hit in pattern.captures_iter(text) {
                let value = hit.get(1).expect("value capture");
                spans.push((value.start(), value.end(), label.to_string()));
            }
        }
        if spans.is_empty() {
            continue;
        }
        spans.sort_unstable_by_key(|span| (span.0, span.1));
        let mut spans = spans.into_iter().peekable();
        let mut masked = String::new();
        let mut cursor = 0;
        while let Some((start, mut end, label)) = spans.next() {
            while let Some((_, next, _)) = spans.next_if(|s| s.0 < end) {
                end = end.max(next);
            }
            let original = text
                .get(start..end)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    AiServiceError::RequestFailed("Invalid local privacy range".into())
                })?;
            let token = tokens.entry(original.to_owned()).or_insert_with(|| {
                let token = format!("⟦{label}_{nonce}_{}⟧", reverse.0.len() + 1);
                reverse.0.insert(token.clone(), original.to_owned());
                token
            });
            masked.push_str(&text[cursor..start]);
            masked.push_str(token);
            cursor = end;
        }
        masked.push_str(&text[cursor..]);
        *text = masked;
    }
    Ok(reverse)
}

/// Starts transport only after all text fields have been processed successfully.
pub(super) async fn send(
    delegate: &mut dyn AIService,
    mut request: SendMessageRequest,
    detect: ProviderPrivacyDetector,
) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
    let replacements = mask(&mut request, detect).await?;
    let source = delegate.send_message(request).await?;
    if replacements.0.is_empty() {
        return Ok(source);
    }
    Ok(Box::new(RestoredResponse {
        source,
        replacements,
    }))
}

struct RestoredResponse {
    source: Box<dyn AiResponseStream>,
    replacements: Replacements,
}

impl Replacements {
    /// Expands exact tokens once, never reinterpreting text supplied by the user as markup.
    fn restore(&self, text: &mut String) {
        static TOKEN: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"⟦[A-Z]+_[a-f0-9]{12}_[0-9]+⟧").unwrap());
        if !text.contains('⟦') {
            return;
        }
        *text = TOKEN
            .replace_all(text, |m: &regex::Captures| {
                self.0
                    .get(&m[0])
                    .cloned()
                    .unwrap_or_else(|| m[0].to_string())
            })
            .into_owned();
    }

    /// Holds only a trailing prefix of an actual token, even if split across many deltas.
    fn split_tail(&self, text: &mut String) -> Option<String> {
        let start = text.rfind('⟦')?;
        let suffix = &text[start..];
        let (key, _) = self
            .0
            .range::<str, _>((
                std::ops::Bound::Included(suffix),
                std::ops::Bound::Unbounded,
            ))
            .next()?;
        (key.len() > suffix.len() && key.starts_with(suffix)).then(|| text.split_off(start))
    }
}

/// Identifies the response channel owning a possibly incomplete placeholder.
#[derive(Clone, PartialEq)]
struct Channel(Option<String>, MessagePartKind);

impl Channel {
    /// Recreates the original delta type for a final literal suffix.
    fn event(self, text: String) -> Event {
        match self.0 {
            Some(partId) => Event::TextDelta {
                partId,
                kind: self.1,
                text,
            },
            None => Event::Text { kind: self.1, text },
        }
    }
}

impl Stream for RestoredResponse {
    type Item = Event;

    /// Preserves response order and restores decoder state on provider retries.
    fn collect<'a>(&'a mut self, emit: &'a mut dyn FnMut(Event)) -> CollectFuture<'a> {
        Box::pin(async move {
            let mut pending: Option<(Channel, String)> = None;
            let mut checkpoints = HashMap::new();
            let replacements = &self.replacements;
            self.source
                .collect(&mut |mut event| {
                    let channel = match &event {
                        Event::Text { kind, .. } => Some(Channel(None, kind.clone())),
                        Event::TextDelta { partId, kind, .. } => {
                            Some(Channel(Some(partId.clone()), kind.clone()))
                        }
                        _ => None,
                    };
                    match &mut event {
                        Event::Checkpoint(id) => {
                            checkpoints.insert(id.clone(), pending.clone());
                        }
                        Event::Restore(id) => pending = checkpoints.get(id).cloned().flatten(),
                        Event::Timing { .. } => {}
                        Event::Text { text, .. } | Event::TextDelta { text, .. } => {
                            let channel = channel.expect("text event");
                            if let Some((last, prefix)) = pending.take() {
                                if last == channel {
                                    text.insert_str(0, &prefix);
                                } else {
                                    emit(last.event(prefix));
                                }
                            }
                            pending = replacements.split_tail(text).map(|tail| (channel, tail));
                            replacements.restore(text);
                            if text.is_empty() {
                                return;
                            }
                        }
                        Event::Part(part) => {
                            if let Some((last, prefix)) = pending.take() {
                                if last.0.as_ref() != Some(&part.partId) {
                                    emit(last.event(prefix));
                                }
                            }
                            if matches!(
                                part.kind,
                                MessagePartKind::Markdown | MessagePartKind::Thinking
                            ) {
                                pending = replacements.split_tail(&mut part.content).map(|tail| {
                                    (Channel(Some(part.partId.clone()), part.kind.clone()), tail)
                                });
                            }
                            let mut fields = Vec::new();
                            part_fields(part, &mut fields);
                            for field in fields {
                                replacements.restore(field);
                            }
                        }
                        Event::RoundCommitted => {
                            if let Some((last, prefix)) = pending.take() {
                                emit(last.event(prefix));
                            }
                            checkpoints.clear();
                        }
                    }
                    emit(event);
                })
                .await;
            if let Some((last, prefix)) = pending {
                emit(last.event(prefix));
            }
        })
    }
}

impl AiResponseStream for RestoredResponse {
    /// Exposes upstream failures unchanged to the conversation processor.
    fn terminal_failure(&self) -> Option<String> {
        self.source.terminal_failure()
    }
}

#[cfg(test)]
mod tests {
    use super::super::AIService::{collect_response_text, response_stream_from_events};
    use super::*;
    use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};

    /// Checks overlapping detections, repeated values, semantic parts and split-token retries.
    #[tokio::test]
    async fn privacy_redaction_masks_outbound_and_restores_stream() {
        let mut request = SendMessageRequest {
            chat_history: vec![
                PromptTurn::new(PromptTurnKind::USER, "找林沐，电话13800001234"),
                PromptTurn::from_parts(
                    PromptTurnKind::ASSISTANT,
                    vec![MessagePart::markdown("a".into(), 0, "林沐".into())],
                ),
            ],
            ..Default::default()
        };
        let original = request.clone();
        let detector: ProviderPrivacyDetector = Box::new(|texts| {
            Box::pin(async move {
                assert_eq!(texts, ["找林沐，电话13800001234", "林沐"]);
                Ok(vec![
                    vec![(3, 9, "PER".into()), (18, 22, "PHONE".into())],
                    vec![(0, 6, "PER".into())],
                ])
            })
        });
        let replacements = mask(&mut request, detector).await.unwrap();
        let name = &request.chat_history[1].parts[0].content;
        let text = &request.chat_history[0].content;
        assert!(text.starts_with(&format!("找{name}，电话⟦PHONE_")));
        assert!(!text.contains("林沐") && !text.contains("1234"));
        let mut events = vec![
            Event::Checkpoint("retry".into()),
            Event::text("⟦PER_"),
            Event::Restore("retry".into()),
        ];
        events.extend(text.chars().map(|c| Event::text(c.to_string())));
        let stream = RestoredResponse {
            source: response_stream_from_events(events),
            replacements,
        };
        assert_eq!(
            collect_response_text(Box::new(stream)).await.unwrap(),
            original.chat_history[0].content
        );
    }

    /// A failed detector must stop the request before invoking the provider.
    #[tokio::test]
    async fn privacy_redaction_blocks_failed_detection() {
        struct Unreachable;
        impl AIService for Unreachable {}
        let request = SendMessageRequest {
            chat_history: vec![PromptTurn::new(PromptTurnKind::USER, "private")],
            ..Default::default()
        };
        let result = send(
            &mut Unreachable,
            request,
            Box::new(|_| Box::pin(async { Err("model missing".into()) })),
        )
        .await;
        assert!(
            matches!(result, Err(AiServiceError::RequestFailed(message)) if message == "model missing")
        );
    }
}
