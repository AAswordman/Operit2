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
use crate::runtime_support::{
    PrivacyActivity, PrivacyCache, PrivacyPreview, ProviderPrivacyDetector, ProviderPrivacySession,
};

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
pub(super) struct Replacements {
    values: BTreeMap<String, String>,
    activity: PrivacyActivity,
}

/// Limits previews to recognizable hints and never exposes secret or unknown strings.
fn preview(label: &str, original: &str) -> String {
    let mut chars = original.chars();
    match label {
        "PHONE" if chars.clone().count() >= 10 => {
            let prefix: String = chars.by_ref().take(3).collect();
            let suffix: String = chars
                .rev()
                .take(4)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            format!("{prefix}••••{suffix}")
        }
        "ID" | "ACCOUNT" if chars.clone().count() >= 8 => {
            let suffix: String = chars
                .rev()
                .take(4)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect();
            format!("••••{suffix}")
        }
        "EMAIL" => {
            if let Some((user, domain)) = original.split_once('@') {
                if user.chars().count() > 1 && domain.chars().count() > 1 {
                    return format!(
                        "{}•••@{}•••",
                        user.chars().next().unwrap(),
                        domain.chars().next().unwrap()
                    );
                }
            }
            "•••@•••".into()
        }
        "PER" | "USER" | "LOC" | "ORG" if chars.clone().count() >= 2 => {
            format!("{}••", chars.next().unwrap())
        }
        _ => "••••••".into(),
    }
}

/// Masks only the outgoing copy, before any vendor or plugin serializer can see the history.
pub(super) async fn mask(
    request: &mut SendMessageRequest,
    cache: &PrivacyCache,
    revision: &str,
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
    let detections = cache
        .resolve(&fields, revision, detect)
        .await
        .map_err(AiServiceError::RequestFailed)?;
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let nonce = &nonce[..12];
    let mut tokens = HashMap::new();
    for (text, detection) in fields.into_iter().zip(detections) {
        // Count every input occurrence, including duplicate fields and cache hits.
        reverse.activity.input_tokens += detection.tokens;
        let spans = &detection.spans;
        if spans.is_empty() {
            continue;
        }
        let mut masked = String::with_capacity(text.len());
        let mut cursor = 0;
        for &(start, end, ref label) in spans.iter() {
            let original = text
                .get(start..end)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    AiServiceError::RequestFailed("Invalid local privacy range".into())
                })?;
            let index = *tokens.entry(original.to_owned()).or_insert_with(|| {
                let index = reverse.activity.items.len();
                let token = format!("⟦{label}_{nonce}_{}⟧", index + 1);
                reverse.values.insert(token.clone(), original.to_owned());
                reverse.activity.items.push(PrivacyPreview {
                    label: label.clone(),
                    preview: preview(label, original),
                    token,
                    count: 0,
                });
                index
            });
            let item = &mut reverse.activity.items[index];
            item.count += 1;
            reverse.activity.total += 1;
            masked.push_str(&text[cursor..start]);
            masked.push_str(&item.token);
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
    session: ProviderPrivacySession,
) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
    let mut replacements = mask(
        &mut request,
        &session.cache,
        &session.revision,
        session.detect,
    )
    .await?;
    let mut activity = std::mem::take(&mut replacements.activity);
    activity.elapsed_micros = (session.elapsed_micros)();
    let source = delegate.send_message(request).await?;
    // Keep the latest distinct values from long histories, counting all occurrences.
    activity.items.drain(..activity.items.len().saturating_sub(32));
    let record = (session.record)(activity);
    Ok(Box::new(RestoredResponse {
        record: Some(record),
        source,
        replacements,
    }))
}

struct RestoredResponse {
    record: Option<crate::runtime_support::ProviderRuntimeSupportFuture<'static, ()>>,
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
                self.values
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
            .values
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
            // Only collected, accepted requests count, even when a provider retries its stream.
            if let Some(record) = self.record.take() {
                record.await;
            }
            if self.replacements.values.is_empty() {
                return self.source.collect(emit).await;
            }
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
    use operit_host_api::LocalPrivacyDetection;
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
        let detector: ProviderPrivacyDetector = Box::new(|texts, _| {
            Box::pin(async move {
                assert_eq!(texts, ["找林沐，电话13800001234", "林沐"]);
                Ok(vec![
                    LocalPrivacyDetection {
                        tokens: 10,
                        spans: vec![(3, 9, "PER".into()), (18, 22, "PHONE".into())],
                    },
                    LocalPrivacyDetection { tokens: 2, spans: vec![(0, 6, "PER".into())] },
                ])
            })
        });
        let replacements = mask(&mut request, &PrivacyCache::default(), "round8", detector)
            .await
            .unwrap();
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
            record: None,
            source: response_stream_from_events(events),
            replacements,
        };
        assert_eq!(
            collect_response_text(Box::new(stream)).await.unwrap(),
            original.chat_history[0].content
        );
    }

    /// A cached estimate must not reuse tokens or hide changes, duplicates or new secrets.
    #[tokio::test]
    async fn privacy_redaction_reuses_spans_and_records_only_the_accepted_send() {
        struct Echo;
        #[async_trait::async_trait]
        impl AIService for Echo {
            /// Returns the masked field so the caller can exercise normal restoration.
            async fn send_provider_message(
                &mut self,
                request: SendMessageRequest,
            ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
                let masked = &request.chat_history[0].content;
                assert!(!masked.contains("13800001234"));
                assert_eq!(masked, &request.chat_history[1].content);
                assert!(!request.chat_history[3].content.contains("only-in-request"));
                Ok(response_stream_from_events(vec![Event::text(
                    masked.clone(),
                )]))
            }
        }
        let cache = std::sync::Arc::new(PrivacyCache::default());
        let mut request = SendMessageRequest {
            chat_history: ["电话13800001234", "电话13800001234", "ordinary"]
                .iter()
                .map(|s| PromptTurn::new(PromptTurnKind::USER, *s))
                .collect(),
            ..Default::default()
        };
        let mut estimate = request.clone();
        mask(
            &mut estimate,
            &cache,
            "v1",
            Box::new(|texts, _| {
                Box::pin(async move {
                    assert_eq!(texts, ["电话13800001234", "ordinary"]);
                    Ok(vec![
                        LocalPrivacyDetection { tokens: 5, spans: vec![] },
                        LocalPrivacyDetection { tokens: 1, spans: vec![] },
                    ])
                })
            }),
        )
        .await
        .unwrap();
        mask(
            &mut request.clone(),
            &cache,
            "v1",
            Box::new(|_, _| panic!("warm hit")),
        )
        .await
        .unwrap();
        request.chat_history.push(PromptTurn::new(
            PromptTurnKind::USER,
            "password=only-in-request",
        ));
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        let session = ProviderPrivacySession {
            cache: cache.clone(),
            revision: "v1".into(),
            detect: Box::new(|texts, _| {
                Box::pin(async move {
                    assert_eq!(texts, ["password=only-in-request"]);
                    Ok(vec![LocalPrivacyDetection { tokens: 7, spans: vec![] }])
                })
            }),
            elapsed_micros: Box::new(|| Some(1250)),
            record: Box::new(move |activity| {
                Box::pin(async move {
                    assert_eq!(activity.input_tokens, 18);
                    assert_eq!(activity.elapsed_micros, Some(1250));
                    assert_eq!(activity.total, 3);
                    let items = activity.items;
                    assert_eq!(items.len(), 2);
                    assert_eq!(items[0].preview, "138••••1234");
                    assert_eq!(items[0].count, 2);
                    assert!(!estimate.chat_history[0].content.contains(&items[0].token));
                    assert_eq!(items[1].label, "SECRET");
                    assert_eq!(items[1].preview, "••••••");
                    tx.send(()).unwrap();
                })
            }),
        };
        let stream = send(&mut Echo, request.clone(), session).await.unwrap();
        assert_eq!(
            collect_response_text(stream).await.unwrap(),
            "电话13800001234"
        );
        rx.try_recv().unwrap();
        assert!(mask(
            &mut request,
            &cache,
            "v2",
            Box::new(|_, _| Box::pin(async { Ok(vec![]) }))
        )
        .await
        .is_err());
    }

    /// A clean request still contributes a measurement and preserves the response.
    #[tokio::test]
    async fn privacy_redaction_records_clean_requests() {
        struct Clean;
        #[async_trait::async_trait]
        impl AIService for Clean {
            /// Returns the original text unchanged.
            async fn send_provider_message(
                &mut self,
                request: SendMessageRequest,
            ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
                Ok(response_stream_from_events(vec![Event::text(request.chat_history[0].content.clone())]))
            }
        }
        let request = SendMessageRequest {
            chat_history: vec![PromptTurn::new(PromptTurnKind::USER, "hello")],
            ..Default::default()
        };
        let (tx, mut rx) = tokio::sync::oneshot::channel();
        let session = ProviderPrivacySession {
            cache: Default::default(),
            revision: "v1".into(),
            detect: Box::new(|_, _| Box::pin(async {
                Ok(vec![LocalPrivacyDetection { tokens: 1, spans: vec![] }])
            })),
            elapsed_micros: Box::new(|| Some(320)),
            record: Box::new(move |activity| Box::pin(async move {
                assert_eq!(activity.total, 0);
                assert!(activity.items.is_empty());
                tx.send((activity.input_tokens, activity.elapsed_micros)).unwrap();
            })),
        };
        let stream = send(&mut Clean, request, session).await.unwrap();
        assert_eq!(collect_response_text(stream).await.unwrap(), "hello");
        assert_eq!(rx.try_recv().unwrap(), (1, Some(320)));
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
            ProviderPrivacySession {
                cache: Default::default(),
                revision: "round8".into(),
                detect: Box::new(|_, _| Box::pin(async { Err("model missing".into()) })),
                elapsed_micros: Box::new(|| panic!("failed detection")),
                record: Box::new(|_| panic!("failed detection cannot create activity")),
            },
        )
        .await;
        assert!(
            matches!(result, Err(AiServiceError::RequestFailed(message)) if message == "model missing")
        );
    }
}
