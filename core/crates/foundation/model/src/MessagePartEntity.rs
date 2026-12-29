use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::MessagePart::{MessagePart, MessagePartKind};
use crate::MessagePartData::{MessageProviderData, ToolCallArguments};

/// Persists one structured message part for a selected message revision.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessagePartEntity {
    pub chatId: String,
    pub messageTimestamp: i64,
    pub variantIndex: i32,
    pub partId: String,
    pub sequence: i32,
    pub kind: MessagePartKind,
    pub content: String,
    pub toolCallId: Option<String>,
    pub toolName: Option<String>,
    pub attributes: BTreeMap<String, String>,
    #[serde(default)]
    pub arguments: Option<ToolCallArguments>,
    #[serde(default)]
    pub providerData: MessageProviderData,
    #[serde(default)]
    pub incomplete: bool,
}

impl MessagePartEntity {
    /// Converts the stored row into the shared message-part model.
    pub fn toMessagePart(&self) -> MessagePart {
        self.clone().intoMessagePart()
    }

    /// Moves an owned row's content and tool payload into the display model.
    pub fn intoMessagePart(self) -> MessagePart {
        MessagePart {
            partId: self.partId,
            sequence: self.sequence,
            kind: self.kind,
            content: self.content,
            toolCallId: self.toolCallId,
            toolName: self.toolName,
            attributes: self.attributes,
            arguments: self.arguments,
            providerData: self.providerData,
            incomplete: self.incomplete,
        }
    }

    /// Converts a message part into a row scoped to one message revision.
    pub fn fromMessagePart(
        chatId: String,
        messageTimestamp: i64,
        variantIndex: i32,
        part: MessagePart,
    ) -> Self {
        Self {
            chatId,
            messageTimestamp,
            variantIndex,
            partId: part.partId,
            sequence: part.sequence,
            kind: part.kind,
            content: part.content,
            toolCallId: part.toolCallId,
            toolName: part.toolName,
            attributes: part.attributes,
            arguments: part.arguments,
            providerData: part.providerData,
            incomplete: part.incomplete,
        }
    }
}
