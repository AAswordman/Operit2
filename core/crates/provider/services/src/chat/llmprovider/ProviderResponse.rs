use std::collections::{BTreeMap, HashMap};

use operit_model::AiResponseStream::{
    AiResponseEvent, AiResponseStream, ColdAiResponseStream, TerminalFailureState,
};
use operit_model::MessagePart::{MessagePart, MessagePartKind};
use operit_model::MessagePartCodec::AssistantMarkupStreamState;
use operit_model::MessagePartData::{MessageProviderData, ToolArgumentValue, ToolCallArguments};
use operit_util::stream::Stream::FnStream;
use serde_json::Value;
use sha2::{Digest, Sha256};

use super::AIService::AiServiceError;

/// Identifies turns that start a new context for tool calls and results.
pub(super) fn is_tool_history_boundary(kind: &operit_model::PromptTurn::PromptTurnKind) -> bool {
    use operit_model::PromptTurn::PromptTurnKind;
    matches!(
        kind,
        PromptTurnKind::USER | PromptTurnKind::SYSTEM | PromptTurnKind::SUMMARY | PromptTurnKind::SWITCH
    )
}

/// Rejects invalid semantic histories before vendor encoding can fabricate or misassociate tool results.
pub fn validate_history(
    history: &[operit_model::PromptTurn::PromptTurn],
) -> Result<(), AiServiceError> {
    use operit_model::PromptTurn::PromptTurnKind;
    let mut pending = std::collections::HashSet::new();
    let mut seen = std::collections::HashSet::new();
    for turn in history {
        if matches!(
            turn.kind,
            PromptTurnKind::TOOL_CALL | PromptTurnKind::TOOL_RESULT
        ) && turn.parts.is_empty()
        {
            return Err(AiServiceError::RequestFailed(
                "Tool history requires semantic parts".into(),
            ));
        }
        if is_tool_history_boundary(&turn.kind) && !pending.is_empty() {
            return Err(AiServiceError::RequestFailed(
                "Tool history crosses a context boundary without finalized results".into(),
            ));
        }
        for part in &turn.parts {
            match part.kind {
                MessagePartKind::ToolCall if !part.incomplete => {
                    let id = part
                        .toolCallId
                        .as_ref()
                        .filter(|id| !id.is_empty())
                        .ok_or_else(|| {
                            AiServiceError::RequestFailed("Tool call has no identity".into())
                        })?;
                    if !seen.insert(id.clone())
                        || part.toolName.as_ref().is_none_or(String::is_empty)
                        || part.arguments.is_none()
                    {
                        return Err(AiServiceError::RequestFailed(
                            "Tool history contains an invalid or duplicate call".into(),
                        ));
                    }
                    pending.insert(id.clone());
                }
                MessagePartKind::ToolResult if !part.incomplete => {
                    let id = part.toolCallId.as_ref().ok_or_else(|| {
                        AiServiceError::RequestFailed("Tool result has no call identity".into())
                    })?;
                    if !pending.remove(id) {
                        return Err(AiServiceError::RequestFailed(
                            "Tool result has no matching call identity".into(),
                        ));
                    }
                }
                _ => {}
            }
        }
    }
    if !pending.is_empty() {
        return Err(AiServiceError::RequestFailed(
            "Tool history contains calls without finalized results".into(),
        ));
    }
    Ok(())
}

/// Keeps scoped calls and their results within the 64-character limit without discarding distinguishing suffixes.
pub(super) fn compact_tool_call_id(id: &mut String) {
    if id.chars().count() > 64 {
        *id = format!("{:x}", Sha256::digest(id.as_bytes()));
    }
}

/// Normalizes legacy IDs and excludes invalid tool relationships only in the provider copy.
pub fn prepare_history(history: &mut [operit_model::PromptTurn::PromptTurn]) {
    use operit_model::PromptTurn::PromptTurnKind;
    let mut calls = HashMap::<String, (usize, usize)>::new();
    let mut paired = std::collections::HashSet::<((usize, usize), (usize, usize), String)>::new();
    let mut invalid = std::collections::HashSet::new();
    let mut seen = std::collections::HashSet::new();
    for turnIndex in 0..history.len() {
        if history[turnIndex].parts.is_empty()
            && matches!(
                history[turnIndex].kind,
                PromptTurnKind::TOOL_CALL | PromptTurnKind::TOOL_RESULT
            )
        {
            history[turnIndex].kind = PromptTurnKind::ASSISTANT;
        }
        if is_tool_history_boundary(&history[turnIndex].kind) {
            invalid.extend(calls.drain().map(|(_, index)| index));
        }
        for partIndex in 0..history[turnIndex].parts.len() {
            let part = &mut history[turnIndex].parts[partIndex];
            if let Some(id) = &mut part.toolCallId {
                compact_tool_call_id(id);
            }
            let index = (turnIndex, partIndex);
            match part.kind {
                MessagePartKind::ToolCall => {
                    if part.incomplete
                        || part.arguments.is_none()
                        || part
                            .toolName
                            .as_ref()
                            .is_none_or(|name| name.trim().is_empty())
                    {
                        invalid.insert(index);
                        continue;
                    }
                    if let Some(id) = part.toolCallId.as_ref().filter(|id| !id.is_empty()) {
                        if !seen.insert(id.clone()) {
                            invalid.insert(index);
                            if let Some(previous) = calls.remove(id) {
                                invalid.insert(previous);
                            }
                            for (call, result, callId) in &paired {
                                if callId == id {
                                    invalid.insert(*call);
                                    invalid.insert(*result);
                                }
                            }
                        } else {
                            calls.insert(id.clone(), index);
                        }
                    } else {
                        invalid.insert(index);
                    }
                }
                MessagePartKind::ToolResult => {
                    if !part.incomplete {
                        if let Some((id, call)) = part
                            .toolCallId
                            .as_ref()
                            .and_then(|id| calls.remove(id).map(|call| (id, call)))
                        {
                            paired.insert((call, index, id.clone()));
                            continue;
                        }
                    }
                    invalid.insert(index);
                }
                _ => {}
            }
        }
    }
    invalid.extend(calls.into_values());
    for (turn, part) in invalid {
        history[turn].parts[part].incomplete = true;
    }
}

/// Namespaces part identities once at the concrete provider boundary so rounds cannot overwrite each other.
pub fn scope_response(mut source: Box<dyn AiResponseStream>) -> Box<dyn AiResponseStream> {
    let prefix = uuid::Uuid::new_v4().simple().to_string();
    let failure = TerminalFailureState::new();
    let producer_failure = failure.clone();
    let upstream_lifetime = source.producer_lifetime();
    let mut source = Some(source);
    let stream = FnStream::new(move |emit| {
        let mut source = source
            .take()
            .expect("provider response may be collected once");
        let prefix = prefix.clone();
        let failure = producer_failure.clone();
        Box::pin(async move {
            source
                .collect(&mut |mut event| {
                    match &mut event {
                        AiResponseEvent::Part(part) => {
                            part.partId = format!("{prefix}-{}", part.partId);
                            if part.kind == MessagePartKind::ToolCall
                                && part.providerData.providerCallId.is_none()
                            {
                                if let Some(id) = part.toolCallId.take() {
                                    let mut scoped = format!("{prefix}_{id}");
                                    compact_tool_call_id(&mut scoped);
                                    part.toolCallId = Some(scoped);
                                    part.providerData.providerCallId = Some(id);
                                }
                            }
                        }
                        AiResponseEvent::TextDelta { partId, .. } => {
                            *partId = format!("{prefix}-{partId}")
                        }
                        AiResponseEvent::Checkpoint(id) | AiResponseEvent::Restore(id) => {
                            *id = format!("{prefix}-{id}")
                        }
                        _ => {}
                    }
                    emit(event);
                })
                .await;
            if let Some(error) = source.terminal_failure() {
                failure.set(error);
            }
        })
    });
    Box::new(ColdAiResponseStream::new(stream, failure).with_upstream_lifetime(upstream_lifetime))
}

/// Creates a semantic tool call from validated native arguments without XML conversion.
pub fn native_tool_call(
    id: &str,
    name: &str,
    arguments: Value,
) -> Result<AiResponseEvent, AiServiceError> {
    if name.is_empty() {
        return Err(AiServiceError::RequestFailed(
            "Tool calls require a name and a JSON argument object".into(),
        ));
    }
    let id = if id.is_empty() {
        format!("call_{}", uuid::Uuid::new_v4().simple())
    } else {
        id.to_string()
    };
    let mut part = MessagePart::nativeToolCall(
        format!("tool-{id}"),
        id,
        name.into(),
        ToolCallArguments::from_provider(arguments).map_err(AiServiceError::RequestFailed)?,
    );
    normalize_package_proxy_call(&mut part);
    Ok(AiResponseEvent::Part(part))
}

/// Converts the supported JSON-text proxy parameter encoding into canonical typed fields.
fn normalize_package_proxy_call(part: &mut MessagePart) {
    if part.toolName.as_deref() != Some("package_proxy") {
        return;
    }
    let params = part
        .arguments
        .as_ref()
        .and_then(|arguments| arguments.values.get("params"))
        .and_then(|value| match value {
            ToolArgumentValue::String { text } => serde_json::from_str::<Value>(text).ok(),
            _ => None,
        })
        .and_then(|value| value.as_object().cloned());
    if let Some(params) = params {
        part.arguments
            .as_mut()
            .expect("package call arguments remain present")
            .values
            .insert(
                "params".to_string(),
                ToolArgumentValue::from_provider(Value::Object(params)),
            );
    }
}

/// Preserves a received native payload as an unexecutable part when its completed arguments are invalid.
pub fn received_tool_call(id: &str, name: &str, raw: Option<&Value>) -> AiResponseEvent {
    let decoded = match raw {
        Some(Value::String(raw)) => serde_json::from_str(raw)
            .map_err(|error| AiServiceError::RequestFailed(error.to_string())),
        Some(raw) => Ok(raw.clone()),
        None => Err(AiServiceError::RequestFailed(
            "Tool arguments are missing".into(),
        )),
    };
    match decoded.and_then(|arguments| native_tool_call(id, name, arguments)) {
        Ok(event) => event,
        Err(_) => {
            let content = match raw {
                Some(Value::String(raw)) => raw.clone(),
                Some(raw) => raw.to_string(),
                None => String::new(),
            };
            let mut part = MessagePart::new(
                format!("invalid-tool-{}", uuid::Uuid::new_v4().simple()),
                0,
                MessagePartKind::ToolCall,
                content,
            );
            part.toolCallId = (!id.is_empty()).then(|| id.into());
            part.toolName = (!name.is_empty()).then(|| name.into());
            part.incomplete = true;
            AiResponseEvent::Part(part)
        }
    }
}

/// Preserves protocol-only fields separately from visible model text.
pub fn provider_data(data: MessageProviderData) -> AiResponseEvent {
    let mut part = MessagePart::markdown(
        format!("metadata-{}", uuid::Uuid::new_v4().simple()),
        0,
        String::new(),
    );
    part.providerData = data;
    AiResponseEvent::Part(part)
}

/// Decodes a vendor record once into its concrete protocol metadata type.
pub fn decode_metadata<T: serde::de::DeserializeOwned>(data: &Value) -> Result<T, AiServiceError> {
    serde_json::from_value(data.clone()).map_err(|error| {
        AiServiceError::RequestFailed(format!("Invalid provider metadata: {error}"))
    })
}

/// Decodes native OpenAI function-call payloads into typed events.
pub fn native_tool_calls(calls: &[Value]) -> Result<Vec<AiResponseEvent>, AiServiceError> {
    calls
        .iter()
        .map(|call| {
            let function = call.get("function").unwrap_or(call);
            let name = function.get("name").and_then(Value::as_str).unwrap_or("");
            let raw = function
                .get("arguments")
                .or_else(|| function.get("args"))
                .or_else(|| function.get("input"));
            let id = call
                .get("call_id")
                .or_else(|| call.get("id"))
                .and_then(Value::as_str)
                .unwrap_or("");
            Ok(received_tool_call(id, name, raw))
        })
        .collect()
}

/// Normalizes only explicitly selected model-authored text protocols at the AIService boundary.
pub fn normalize_text_protocol(
    mut source: Box<dyn AiResponseStream>,
    tools: Vec<operit_model::ToolPrompt::ToolPrompt>,
) -> Box<dyn AiResponseStream> {
    let failure = TerminalFailureState::new();
    let producer_failure = failure.clone();
    let upstream_lifetime = source.producer_lifetime();
    let mut source = Some(source);
    let mut tools = Some(tools);
    let stream = FnStream::new(move |emit| {
        let mut source = source
            .take()
            .expect("provider response may be collected once");
        let failure = producer_failure.clone();
        let tools = tools.take().expect("provider tool schema is consumed once");
        Box::pin(async move {
            let mut decoder = TextProtocolDecoder::new(tools.clone());
            let mut checkpoints = HashMap::new();
            let mut error = None;
            source
                .collect(&mut |event| {
                    if error.is_some() {
                        return;
                    }
                    let result = match event {
                        AiResponseEvent::Text {
                            kind: MessagePartKind::Markdown,
                            text,
                        } => decoder.push(&text, emit),
                        AiResponseEvent::Checkpoint(id) => {
                            checkpoints.insert(id.clone(), decoder.clone());
                            emit(AiResponseEvent::Checkpoint(id));
                            Ok(())
                        }
                        AiResponseEvent::Restore(id) => match checkpoints.get(&id) {
                            Some(saved) => {
                                decoder = saved.clone();
                                emit(AiResponseEvent::Restore(id));
                                Ok(())
                            }
                            None => Err(format!("Text protocol checkpoint is missing: {id}")),
                        },
                        event => decoder.finish(emit).map(|()| {
                            decoder = TextProtocolDecoder::new(tools.clone());
                            emit(event);
                        }),
                    };
                    error = result.err();
                })
                .await;
            if error.is_none() {
                error = decoder.finish(emit).err();
            }
            if let Some(error) = source.terminal_failure().or(error) {
                failure.set(error);
            }
        })
    });
    Box::new(ColdAiResponseStream::new(stream, failure).with_upstream_lifetime(upstream_lifetime))
}

/// Owns exactly one incremental parser for the selected text protocol segment.
#[derive(Clone)]
struct TextProtocolDecoder {
    parser: AssistantMarkupStreamState,
    emitted: HashMap<usize, MessagePart>,
    textBytes: HashMap<usize, usize>,
    prefix: String,
    tools: Vec<operit_model::ToolPrompt::ToolPrompt>,
}

impl TextProtocolDecoder {
    /// Allocates an independent ID namespace for one model text segment.
    fn new(tools: Vec<operit_model::ToolPrompt::ToolPrompt>) -> Self {
        Self {
            parser: AssistantMarkupStreamState::new(),
            emitted: HashMap::new(),
            textBytes: HashMap::new(),
            prefix: uuid::Uuid::new_v4().simple().to_string(),
            tools,
        }
    }

    /// Converts each received source byte once and publishes changed semantic parts.
    fn push(&mut self, text: &str, emit: &mut dyn FnMut(AiResponseEvent)) -> Result<(), String> {
        self.parser.push(text)?;
        self.publish(emit)?;
        if let Some(raw) = self.parser.pendingToolSource() {
            let index = self.parser.parts().len();
            let accepted = self.textBytes.entry(index).or_default();
            let partId = format!("{}-part-{index}", self.prefix);
            if *accepted == 0 {
                let mut part =
                    MessagePart::new(partId, index as i32, MessagePartKind::ToolCall, raw.into());
                part.incomplete = true;
                part.toolCallId = Some(part.partId.clone());
                emit(AiResponseEvent::Part(part));
            } else if raw.len() > *accepted {
                emit(AiResponseEvent::TextDelta {
                    partId,
                    kind: MessagePartKind::ToolCall,
                    text: raw[*accepted..].into(),
                });
            }
            *accepted = raw.len();
        }
        Ok(())
    }

    /// Resolves the final buffered delimiter without accepting incomplete executable calls.
    fn finish(&mut self, emit: &mut dyn FnMut(AiResponseEvent)) -> Result<(), String> {
        self.parser.complete()?;
        self.publish(emit)
    }

    /// Gives protocol-derived calls typed string arguments and stable non-provider IDs.
    fn publish(&mut self, emit: &mut dyn FnMut(AiResponseEvent)) -> Result<(), String> {
        for (index, original) in self.parser.parts().iter().enumerate() {
            if matches!(
                original.kind,
                MessagePartKind::Markdown | MessagePartKind::Thinking
            ) {
                let accepted = self.textBytes.entry(index).or_default();
                if *accepted == original.content.len() {
                    continue;
                }
                let text = original
                    .content
                    .get(*accepted..)
                    .ok_or("Text protocol changed a committed prefix")?;
                emit(AiResponseEvent::TextDelta {
                    partId: format!("{}-{}", self.prefix, original.partId),
                    kind: original.kind.clone(),
                    text: text.to_string(),
                });
                *accepted = original.content.len();
            } else {
                if self.emitted.get(&index) == Some(original) {
                    continue;
                }
                let mut part = original.clone();
                part.partId = format!("{}-{}", self.prefix, part.partId);
                if part.kind == MessagePartKind::ToolResult {
                    return Err("A model cannot author runtime tool results".into());
                }
                if part.kind == MessagePartKind::ToolCall {
                    part.toolCallId = Some(part.partId.clone());
                    let validation = (|| -> Result<(), String> {
                        if !part.incomplete {
                            if let Some(schema) = self
                                .tools
                                .iter()
                                .find(|tool| Some(&tool.name) == part.toolName.as_ref())
                                .and_then(|tool| tool.parametersStructured.as_ref())
                            {
                                let arguments = part
                                    .arguments
                                    .as_mut()
                                    .ok_or("Text tool arguments are missing")?;
                                for parameter in schema {
                                    if parameter.r#type == "string" {
                                        continue;
                                    }
                                    if let Some(ToolArgumentValue::String { text }) =
                                        arguments.values.get(&parameter.name)
                                    {
                                        let value: Value =
                                            serde_json::from_str(text).map_err(|error| {
                                                format!(
                                                    "Invalid typed text-tool argument {}: {error}",
                                                    parameter.name
                                                )
                                            })?;
                                        let valid = match parameter.r#type.as_str() {
                                            "object" => value.is_object(),
                                            "array" => value.is_array(),
                                            "boolean" => value.is_boolean(),
                                            "integer" => value.is_i64() || value.is_u64(),
                                            "number" => value.is_number(),
                                            _ => false,
                                        };
                                        if !valid {
                                            return Err(format!(
                                                "Text-tool argument {} does not match its declared type",
                                                parameter.name
                                            ));
                                        }
                                        arguments.values.insert(
                                            parameter.name.clone(),
                                            ToolArgumentValue::from_provider(value),
                                        );
                                    }
                                }
                            }
                        }
                        Ok(())
                    })();
                    if let Err(error) = validation {
                        part.incomplete = true;
                        part.content = self
                            .parser
                            .toolSource(&original.partId)
                            .ok_or("Invalid text tool source is missing")?
                            .to_string();
                        emit(AiResponseEvent::Part(part));
                        return Err(error);
                    }
                    normalize_package_proxy_call(&mut part);
                }
                emit(AiResponseEvent::Part(part));
                self.emitted.insert(index, original.clone());
            }
        }
        Ok(())
    }
}

/// Removes only provider reasoning records when the request explicitly disables thinking.
pub fn history_for_thinking(
    history: &[operit_model::PromptTurn::PromptTurn],
    enabled: bool,
) -> Vec<operit_model::PromptTurn::PromptTurn> {
    history
        .iter()
        .cloned()
        .map(|mut turn| {
            if !enabled {
                for part in &mut turn.parts {
                    part.providerData.responsesReasoning.clear();
                }
            }
            turn
        })
        .collect()
}

/// Reduces vendor fixtures through the production semantic state for provider regression tests.
#[cfg(test)]
pub(crate) fn response_parts(
    events: impl IntoIterator<Item = AiResponseEvent>,
) -> Vec<MessagePart> {
    let mut state = operit_model::AiResponseStream::AiResponseState::default();
    for event in events {
        state.apply(&event).unwrap();
    }
    state.parts().to_vec()
}

#[cfg(test)]
mod package_proxy_tests {
    use super::*;
    use serde_json::json;

    /// Converts the executor's supported legacy JSON-text envelope into typed object arguments.
    #[test]
    fn native_package_proxy_calls_normalize_json_text_params() {
        let event = native_tool_call(
            "call-1",
            "package_proxy",
            json!({"tool_name":"super_admin:terminal","params":"{\"command\":\"pwd\"}"}),
        )
        .unwrap();
        let AiResponseEvent::Part(part) = event else {
            panic!("native tool call must be published as a part");
        };
        let params = part.arguments.as_ref().unwrap().object("params").unwrap();
        assert_eq!(params.string("command"), Some("pwd"));
    }

    /// Applies the same proxy parameter contract to provider adapters using received payloads.
    #[test]
    fn received_package_proxy_calls_normalize_json_text_params() {
        let event = received_tool_call(
            "call-1",
            "package_proxy",
            Some(&json!({
                "tool_name": "super_admin:terminal",
                "params": "{\"command\":\"pwd\",\"options\":{\"quiet\":true}}"
            })),
        );
        let AiResponseEvent::Part(part) = event else {
            panic!("received tool call must be published as a part");
        };
        let params = part.arguments.as_ref().unwrap().object("params").unwrap();
        assert_eq!(params.string("command"), Some("pwd"));
        assert_eq!(
            params
                .object("options")
                .and_then(|options| options.values.get("quiet")),
            Some(&ToolArgumentValue::Boolean { enabled: true })
        );
    }

    /// Leaves malformed proxy text intact for the renderer and executor to report.
    #[test]
    fn native_package_proxy_calls_preserve_invalid_params_for_display() {
        let event = native_tool_call(
            "call-2",
            "package_proxy",
            json!({"tool_name":"super_admin:terminal","params":"not-json"}),
        )
        .unwrap();
        let AiResponseEvent::Part(part) = event else {
            panic!("native tool call must be published as a part");
        };
        assert_eq!(
            part.arguments.as_ref().unwrap().string("params"),
            Some("not-json")
        );
    }
}
