use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use crate::MessagePartData::{MessageProviderData, ToolArgumentValue, ToolCallArguments};

/// Identifies the semantic role of one ordered message part.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessagePartKind {
    Markdown,
    Thinking,
    ToolCall,
    ToolResult,
    Status,
}

/// Stores one semantic unit of a chat message without embedding protocol markup in text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessagePart {
    pub partId: String,
    pub sequence: i32,
    pub kind: MessagePartKind,
    /// Text payload, or the original protocol fragment for an interrupted tool call.
    pub content: String,
    pub toolCallId: Option<String>,
    pub toolName: Option<String>,
    pub attributes: BTreeMap<String, String>,
    /// Typed tool arguments; text protocols populate string values explicitly.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arguments: Option<ToolCallArguments>,
    /// Opaque provider protocol data, never interpreted as assistant text.
    #[serde(default)]
    pub providerData: MessageProviderData,
    /// Distinguishes received fragments from a validated complete semantic part.
    #[serde(default)]
    pub incomplete: bool,
}

impl MessagePart {
    /// Creates a markdown part at the supplied position.
    pub fn markdown(partId: String, sequence: i32, content: String) -> Self {
        Self::new(partId, sequence, MessagePartKind::Markdown, content)
    }

    /// Creates a thinking part at the supplied position.
    pub fn thinking(partId: String, sequence: i32, content: String) -> Self {
        Self::new(partId, sequence, MessagePartKind::Thinking, content)
    }

    /// Creates a status part with its presentation fields.
    pub fn status(
        partId: String,
        sequence: i32,
        content: String,
        attributes: BTreeMap<String, String>,
    ) -> Self {
        let mut part = Self::new(partId, sequence, MessagePartKind::Status, content);
        part.attributes = attributes;
        part
    }

    /// Creates a tool-call part whose text-protocol arguments are explicit JSON strings.
    pub fn toolCall(
        partId: String,
        sequence: i32,
        toolCallId: String,
        toolName: String,
        parameters: BTreeMap<String, String>,
    ) -> Self {
        Self {
            toolCallId: Some(toolCallId),
            toolName: Some(toolName),
            arguments: Some(ToolCallArguments { values: parameters.into_iter().map(|(name, text)| (name, ToolArgumentValue::String { text })).collect() }),
            ..Self::new(partId, sequence, MessagePartKind::ToolCall, String::new())
        }
    }

    /// Creates a tool-result part with structured status and payload fields.
    pub fn toolResult(
        partId: String,
        sequence: i32,
        toolCallId: Option<String>,
        toolName: String,
        status: String,
        content: String,
    ) -> Self {
        let attributes = BTreeMap::from([("status".to_string(), status)]);
        Self {
            toolCallId,
            toolName: Some(toolName),
            attributes,
            ..Self::new(partId, sequence, MessagePartKind::ToolResult, content)
        }
    }

    /// Creates a semantic message part.
    pub fn new(partId: String, sequence: i32, kind: MessagePartKind, content: String) -> Self {
        Self {
            partId,
            sequence,
            kind,
            content,
            toolCallId: None,
            toolName: None,
            attributes: BTreeMap::new(),
            arguments: None,
            providerData: MessageProviderData::default(),
            incomplete: false,
        }
    }

    /// Creates a native tool call without passing its payload through a text protocol.
    pub fn nativeToolCall(partId: String, callId: String, name: String, arguments: ToolCallArguments) -> Self {
        let mut part = Self::toolCall(partId, 0, callId, name, BTreeMap::new());
        part.arguments = Some(arguments);
        part
    }

    /// Requires complete typed arguments and identity before a call can enter execution.
    pub fn isValidatedToolCall(&self) -> bool {
        self.kind == MessagePartKind::ToolCall && !self.incomplete && self.arguments.is_some()
            && self.toolCallId.as_ref().is_some_and(|id| !id.is_empty())
            && self.toolName.as_ref().is_some_and(|name| !name.trim().is_empty())
    }

    /// Projects typed arguments into the string-valued tool execution API.
    pub fn toolParameters(&self) -> Result<BTreeMap<String, String>, String> {
        Ok(self.arguments.as_ref().ok_or("Tool arguments have not been validated")?.values
            .iter().map(|(name, value)| {
                (name.clone(), match value { ToolArgumentValue::String { text } => text.clone(), value => value.to_provider().to_string() })
            }).collect())
    }

    /// Records the actual interrupted lifecycle for complete calls whose execution result was not observed.
    pub fn settleInterruptedCalls(parts: &mut Vec<Self>, reason: &str) {
        for call in parts.iter_mut().filter(|part| part.kind == MessagePartKind::ToolCall) {
            if !call.isValidatedToolCall() { call.incomplete = true; }
        }
        let interrupted: Vec<_> = parts.iter().filter(|part| part.kind == MessagePartKind::ToolCall && !part.incomplete)
            .filter(|call| !parts.iter().any(|result| result.kind == MessagePartKind::ToolResult && result.toolCallId == call.toolCallId))
            .map(|call| Self::toolResult(
                format!("interrupted-{}", call.partId), 0, call.toolCallId.clone(),
                call.toolName.clone().expect("complete calls have names"), "interrupted".into(),
                format!("{reason}；未收到此调用的最终执行结果，不能确认它是否执行完成。"),
            )).collect();
        for mut part in interrupted { part.sequence = parts.len() as i32; parts.push(part); }
    }
}
