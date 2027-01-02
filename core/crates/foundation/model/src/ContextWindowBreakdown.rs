use std::collections::BTreeMap;
use serde::{Deserialize, Serialize};

/// Token breakdown across major prompt/context categories for a prepared request window.
#[allow(non_snake_case)]
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContextWindowBreakdown {
    pub systemPromptTokens: i64,
    /// Estimated per-package contributions already included in the system prompt total.
    pub systemPromptPluginTokens: BTreeMap<String, i64>,
    pub toolTokens: i64,
    pub fileTokens: i64,
    pub toolResultTokens: i64,
    pub conversationTokens: i64,
}
