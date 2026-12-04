use std::collections::BTreeMap;

use super::ChatMessage::ChatMessage;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChatHistory {
    pub id: String,
    pub title: String,
    /// Native conversation folder; independent of plugin-owned role bindings.
    #[serde(default)]
    pub group: Option<String>,
    pub pluginExtensions: BTreeMap<String, serde_json::Value>,
    pub messages: Vec<ChatMessage>,
    pub createdAt: String,
    pub updatedAt: String,
    pub inputTokens: i64,
    pub outputTokens: i64,
    /// Persisted message count carried by metadata-only views, so empty
    /// conversations stay recognizable without hydrating message rows.
    #[serde(default)]
    pub messageCount: i64,
    pub currentWindowSize: i64,
    pub displayOrder: i64,
    pub workspaceId: Option<String>,
    pub workspaceName: Option<String>,
    pub workspacePrimaryPath: Option<String>,
    pub parentChatId: Option<String>,
    pub locked: bool,
    pub pinned: bool,
}
