use std::collections::HashMap;
use std::sync::Arc;

use arc_swap::ArcSwap;

use serde::Deserialize;
use serde_json::Value;

use operit_model::PromptTurn::PromptTurn;

#[derive(Clone, Debug)]
pub struct SummaryHookContext {
    pub stage: String,
    /// Conversation captured for this summary, independent of the currently open chat.
    pub chat_id: Option<String>,
    pub use_english: Option<bool>,
    pub previous_summary: Option<String>,
    pub chat_history: Vec<PromptTurn>,
    pub prepared_history: Vec<PromptTurn>,
    pub system_prompt: Option<String>,
    pub summary_prompt: Option<String>,
    pub summary_result: Option<String>,
    pub model_parameters: Vec<HashMap<String, Value>>,
    pub metadata: HashMap<String, Value>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SummaryHookMutation {
    pub chat_history: Option<Vec<PromptTurn>>,
    pub prepared_history: Option<Vec<PromptTurn>>,
    pub system_prompt: Option<String>,
    pub summary_prompt: Option<String>,
    pub summary_result: Option<String>,
    #[serde(default)]
    pub metadata: HashMap<String, Value>,
}

/// Represents a hook result awaited without holding the registry lock.
pub type SummaryHookFuture<'a> = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<Option<SummaryHookMutation>, String>> + Send + 'a>,
>;

pub trait SummaryGenerateHook: Send + Sync {
    fn id(&self) -> &str;
    fn on_event(&self, _context: &SummaryHookContext) -> Option<SummaryHookMutation> {
        None
    }

    /// Adapts an immediate hook result to the asynchronous dispatcher.
    fn on_event_async<'a>(&'a self, context: &'a SummaryHookContext) -> SummaryHookFuture<'a> {
        Box::pin(std::future::ready(Ok(self.on_event(context))))
    }
}

/// Registry for the summary pipeline hooks of one application runtime.
///
/// Every `OperitApplication` owns one registry (reached through `ProviderRuntimeContext`),
/// so a second runtime assembled in the same process dispatches only its own bridges.
#[derive(Default)]
pub struct SummaryHookRegistry {
    summary_generate_hooks: ArcSwap<Vec<Arc<dyn SummaryGenerateHook>>>,
}

impl SummaryHookRegistry {
    /// Creates an empty summary hook registry for one runtime.
    pub fn new() -> Self {
        Self::default()
    }

    #[allow(non_snake_case)]
    /// Registers the hook at the end of the dispatch order, replacing the same id.
    pub fn registerSummaryGenerateHook(&self, hook: Arc<dyn SummaryGenerateHook>) {
        let id = hook.id();
        self.summary_generate_hooks.rcu(|current| {
            let mut updated = current.as_ref().clone();
            updated.retain(|old| old.id() != id);
            updated.push(hook.clone());
            updated
        });
    }

    #[allow(non_snake_case)]
    /// Removes the hook with the supplied id.
    pub fn unregisterSummaryGenerateHook(&self, hook_id: &str) {
        self.summary_generate_hooks.rcu(|current| {
            current
                .iter()
                .filter(|hook| hook.id() != hook_id)
                .cloned()
                .collect::<Vec<_>>()
        });
    }

    #[allow(non_snake_case)]
    /// Applies summary mutations in order and returns the first execution failure.
    pub async fn dispatchSummaryGenerateHooks(
        &self,
        initial_context: SummaryHookContext,
    ) -> Result<SummaryHookContext, String> {
        let snapshot = self.summary_generate_hooks.load_full();
        let mut current = initial_context;
        for hook in snapshot.iter() {
            if let Some(mutation) = hook.on_event_async(&current).await? {
                current = applySummaryHookMutation(current, mutation);
            }
        }
        Ok(current)
    }
}

/// Applies one summary mutation for both native and sequential ToolPkg dispatchers.
#[allow(non_snake_case)]
pub fn applySummaryHookMutation(
    mut current: SummaryHookContext,
    mutation: SummaryHookMutation,
) -> SummaryHookContext {
    if let Some(chat_history) = mutation.chat_history {
        current.chat_history = chat_history;
    }
    if let Some(prepared_history) = mutation.prepared_history {
        current.prepared_history = prepared_history;
    }
    if let Some(system_prompt) = mutation.system_prompt {
        current.system_prompt = Some(system_prompt);
    }
    if let Some(summary_prompt) = mutation.summary_prompt {
        current.summary_prompt = Some(summary_prompt);
    }
    if let Some(summary_result) = mutation.summary_result {
        current.summary_result = Some(summary_result);
    }
    if !mutation.metadata.is_empty() {
        current.metadata.extend(mutation.metadata);
    }
    current
}
