use super::ChatHistory::ChatHistory;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChatHistoryListItem {
    pub id: String,
    pub title: String,
    /// Native conversation folder; independent of plugin-owned role bindings.
    #[serde(default)]
    pub group: Option<String>,
    /// Identifies the native parent conversation independently of plugin metadata.
    #[serde(default)]
    pub parentChatId: Option<String>,
    pub updatedAt: String,
    pub displayOrder: i64,
    /// Persisted message count, so empty conversations stay recognizable
    /// without loading message rows.
    #[serde(default)]
    pub messageCount: i64,
    pub workspaceId: Option<String>,
    pub workspaceName: Option<String>,
    pub locked: bool,
    pub pinned: bool,
}

impl ChatHistoryListItem {
    /// Projects only host-owned chat metadata for the history list.
    pub fn fromChatHistory(history: &ChatHistory) -> Self {
        Self {
            id: history.id.clone(),
            title: history.title.clone(),
            group: history.group.clone(),
            parentChatId: history.parentChatId.clone(),
            updatedAt: history.updatedAt.clone(),
            displayOrder: history.displayOrder,
            messageCount: history.messageCount,
            workspaceId: history.workspaceId.clone(),
            workspaceName: history.workspaceName.clone(),
            locked: history.locked,
            pinned: history.pinned,
        }
    }
}
