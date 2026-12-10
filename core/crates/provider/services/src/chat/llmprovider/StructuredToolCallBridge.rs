use std::collections::HashMap;
use serde_json::{json, Map, Value};
use operit_model::MessagePart::{MessagePart, MessagePartKind};
use operit_model::MessagePartCodec::MessagePartCodec;
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_model::ToolPrompt::ToolPrompt;

/// Compiles provider-neutral semantic history once and maps fields into vendor requests.
pub struct StructuredToolCallBridge;

impl StructuredToolCallBridge {
    /// Serializes native tool declarations for token accounting.
    pub fn buildToolsJson(tools: Option<&[ToolPrompt]>) -> Option<String> {
        tools.filter(|tools| !tools.is_empty()).map(|tools| Self::buildToolDefinitions(tools).to_string())
    }

    /// Builds the shared native tool schema.
    pub fn buildToolsArray(tools: Option<&[ToolPrompt]>) -> Value {
        Self::buildToolDefinitions(tools.unwrap_or(&[]))
    }

    /// Splits ordered parts at role boundaries without examining or reparsing any text.
    pub fn compileHistoryForProvider(history: &[PromptTurn], native: bool) -> Vec<PromptTurn> {
        let mut compiled = Vec::new();
        let mut callNames = HashMap::<String, String>::new();
        for turn in history {
            if turn.parts.is_empty() { compiled.push(turn.clone()); continue; }
            let mut current = (!turn.content.is_empty()).then(|| {
                let mut authored = turn.clone();
                authored.parts.clear();
                authored
            });
            for original in &turn.parts {
                let mut part = original.clone();
                if part.kind == MessagePartKind::ToolCall && !part.isValidatedToolCall() { continue; }
                if part.kind == MessagePartKind::ToolResult && (part.incomplete || part.toolCallId.as_ref().is_none_or(|id| id.is_empty())) { continue; }
                if native && part.kind == MessagePartKind::ToolCall && !part.incomplete {
                    if let Some(id) = &part.toolCallId { callNames.insert(id.clone(), Self::toolFunction(&part).0); }
                }
                if part.kind == MessagePartKind::ToolResult {
                    if let Some(content) = part.attributes.remove("model_content") { part.content = content; }
                    part.attributes.remove("display");
                    part.attributes.remove("result_data");
                    if native {
                        if let Some(name) = part.toolCallId.as_ref().and_then(|id| callNames.get(id)) { part.toolName = Some(name.clone()); }
                    }
                }
                let kind = if part.kind == MessagePartKind::ToolResult { PromptTurnKind::TOOL_RESULT }
                    else if matches!(turn.kind, PromptTurnKind::SYSTEM | PromptTurnKind::USER | PromptTurnKind::SUMMARY) { turn.kind.clone() }
                    else { PromptTurnKind::ASSISTANT };
                if current.as_ref().is_some_and(|current| current.kind != kind) { compiled.push(current.take().expect("current turn exists")); }
                current.get_or_insert_with(|| PromptTurn::from_parts(kind, Vec::new())).parts.push(part);
            }
            if let Some(current) = current { compiled.push(current); }
        }
        compiled
    }

    /// Maps canonical arguments to the provider-visible function schema, including package tools.
    pub fn toolCall(part: &MessagePart) -> Value {
        let (name, arguments) = Self::toolFunction(part);
        json!({"id": part.toolCallId, "type": "function", "function": {"name": name, "arguments": arguments.to_string()}})
    }

    /// Resolves package proxy names while retaining the original argument value types.
    pub fn toolFunction(part: &MessagePart) -> (String, Value) {
        let name = part.toolName.as_deref().expect("tool call requires a name");
        let arguments = part.arguments.as_ref().expect("tool call requires typed arguments");
        let (name, arguments) = if name.contains(':') {
            ("package_proxy", json!({"tool_name": name, "params": arguments.to_provider()}))
        } else { (name, arguments.to_provider()) };
        (name.to_string(), arguments)
    }

    /// Maps semantic history to OpenAI chat fields or to the explicitly selected text protocol.
    pub fn buildMessagesValueForProvider(history: &[PromptTurn], preserveThinking: bool, native: bool) -> Value {
        Self::buildMessagesValueFromCompiled(Self::compileHistoryForProvider(history, native), preserveThinking, native)
    }

    /// Encodes already compiled semantic turns without another history normalization pass.
    pub fn buildMessagesValueFromCompiled(history: Vec<PromptTurn>, preserveThinking: bool, native: bool) -> Value {
        Self::encodeMessages(history, preserveThinking, native, false)
    }

    /// Replays reasoning in the required vendor field for either native or XML tool protocols.
    pub(crate) fn buildMessagesWithReasoning(history: Vec<PromptTurn>, preserveThinking: bool, native: bool) -> Value {
        Self::encodeMessages(history, preserveThinking, native, true)
    }

    /// Keeps thinking replay independent of the selected tool-call representation.
    fn encodeMessages(history: Vec<PromptTurn>, preserveThinking: bool, native: bool, reasoningField: bool) -> Value {
        let mut messages = Vec::new();
        for turn in history {
            let role = match turn.kind {
                PromptTurnKind::SYSTEM => "system",
                PromptTurnKind::ASSISTANT | PromptTurnKind::TOOL_CALL => "assistant",
                _ => "user",
            };
            if !native {
                let mut reasoning = String::new();
                let parts: Vec<_> = turn.parts.into_iter().filter(|part| {
                    if part.kind != MessagePartKind::Thinking { return true; }
                    if preserveThinking { reasoning.push_str(&part.content); }
                    preserveThinking && !reasoningField
                }).collect();
                let content = format!("{}{}", turn.content, MessagePartCodec::assistantMarkup(&parts));
                let mut message = json!({"role": role, "content": content});
                if reasoningField && role == "assistant" {
                    message["reasoning_content"] = json!(reasoning);
                    if content.trim().is_empty() { message["content"] = json!("[Empty]"); }
                }
                messages.push(message);
                continue;
            }
            if turn.kind == PromptTurnKind::TOOL_RESULT {
                for part in &turn.parts {
                    let id = part.toolCallId.as_deref().expect("tool results require the call identity");
                    messages.push(json!({"role": "tool", "tool_call_id": id, "content": part.content}));
                }
                continue;
            }
            let mut text = turn.content;
            let mut reasoning = String::new();
            let mut calls = Vec::new();
            let mut providerData = Vec::new();
            for part in turn.parts {
                if !part.providerData.is_empty() { providerData.push(part.providerData.clone()); }
                match part.kind {
                    MessagePartKind::Markdown | MessagePartKind::Status => text.push_str(&part.content),
                    MessagePartKind::Thinking if preserveThinking => reasoning.push_str(&part.content),
                    MessagePartKind::ToolCall if !part.incomplete => {
                        calls.push(Self::toolCall(&part));
                    }
                    _ => {}
                }
            }
            let mut message = json!({"role": role, "content": text});
            if role == "assistant" && text.is_empty() && reasoning.is_empty() && calls.is_empty() && providerData.is_empty() { continue; }
            if !reasoning.is_empty() { message["reasoning_content"] = json!(reasoning); }
            if !calls.is_empty() { message["tool_calls"] = json!(calls); }
            if !providerData.is_empty() { message["operit_provider_data"] = json!(providerData); }
            if reasoningField && role == "assistant" {
                message["reasoning_content"] = json!(reasoning);
                if text.trim().is_empty() {
                    message["content"] = if calls.is_empty() { json!("[Empty]") } else { Value::Null };
                }
            }
            messages.push(message);
        }
        Value::Array(messages)
    }

    /// Serializes provider fields only at a JSON request boundary.
    pub fn buildMessagesJsonForProvider(history: &[PromptTurn], thinking: bool, native: bool) -> String {
        Self::buildMessagesValueForProvider(history, thinking, native).to_string()
    }

    /// Serializes native provider history for diagnostic consumers.
    pub fn buildMessagesJson(history: &[PromptTurn], thinking: bool) -> String {
        Self::buildMessagesJsonForProvider(history, thinking, true)
    }

    /// Produces local-runtime history using the same canonical provider compiler.
    pub fn buildMnnChatHistory(history: &[PromptTurn], thinking: bool) -> Vec<(String, String)> {
        Self::buildMessagesValueForProvider(history, thinking, true).as_array().expect("messages are an array").iter().map(|message| {
            if message.as_object().expect("message is an object").len() == 2 {
                (message["role"].as_str().expect("role is text").into(), message["content"].as_str().expect("content is text").into())
            } else { ("json".into(), message.to_string()) }
        }).collect()
    }

    /// Encodes tool declarations with their existing structured parameter schemas.
    fn buildToolDefinitions(toolPrompts: &[ToolPrompt]) -> Value {
        Value::Array(
            toolPrompts
                .iter()
                .map(|tool| {
                    let fullDescription = if !tool.details.is_empty() {
                        format!("{}\n{}", tool.description, tool.details)
                    } else {
                        tool.description.clone()
                    };
                    json!({
                        "type": "function",
                        "function": {
                            "name": tool.name,
                            "description": fullDescription,
                            "parameters": Self::buildSchemaFromStructured(tool.parametersStructured.as_deref().unwrap_or(&[])),
                        }
                    })
                })
                .collect(),
        )
    }

    /// Retains declared parameter types, required fields and defaults.
    fn buildSchemaFromStructured(
        params: &[operit_model::ToolPrompt::ToolParameterSchema],
    ) -> Value {
        let mut properties = Map::new();
        let mut required = Vec::new();
        for param in params {
            let mut property = Map::new();
            property.insert("type".to_string(), json!(param.r#type));
            property.insert("description".to_string(), json!(param.description));
            if let Some(default) = &param.default {
                property.insert("default".to_string(), json!(default));
            }
            properties.insert(param.name.clone(), Value::Object(property));
            if param.required {
                required.push(Value::String(param.name.clone()));
            }
        }
        let mut schema = Map::new();
        schema.insert("type".to_string(), json!("object"));
        schema.insert("properties".to_string(), Value::Object(properties));
        schema.insert("required".to_string(), Value::Array(required));
        Value::Object(schema)
    }

}
