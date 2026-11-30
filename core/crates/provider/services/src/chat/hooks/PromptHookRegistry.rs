use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use serde_json::Value;

use operit_model::PromptTurn::PromptTurn;

#[derive(Clone)]
/// Mutable prompt-building context passed through registered prompt hooks.
pub struct PromptHookContext {
    pub stage: String,
    pub chat_id: Option<String>,
    pub function_type: Option<String>,
    pub prompt_function_type: Option<String>,
    pub use_english: Option<bool>,
    pub raw_input: Option<String>,
    pub processed_input: Option<String>,
    pub chat_history: Vec<PromptTurn>,
    pub prepared_history: Vec<PromptTurn>,
    pub system_prompt: Option<String>,
    pub tool_prompt: Option<String>,
    pub model_parameters: Vec<HashMap<String, Value>>,
    pub available_tools: Vec<HashMap<String, Value>>,
    pub metadata: HashMap<String, Value>,
}

impl Default for PromptHookContext {
    fn default() -> Self {
        Self {
            stage: String::new(),
            chat_id: None,
            function_type: None,
            prompt_function_type: None,
            use_english: None,
            raw_input: None,
            processed_input: None,
            chat_history: Vec::new(),
            prepared_history: Vec::new(),
            system_prompt: None,
            tool_prompt: None,
            model_parameters: Vec::new(),
            available_tools: Vec::new(),
            metadata: HashMap::new(),
        }
    }
}

#[derive(Clone, Debug, Default)]
/// Optional changes returned by prompt hooks for the next prompt-building stage.
pub struct PromptHookMutation {
    pub raw_input: Option<String>,
    pub processed_input: Option<String>,
    pub chat_history: Option<Vec<PromptTurn>>,
    pub prepared_history: Option<Vec<PromptTurn>>,
    pub system_prompt: Option<String>,
    pub tool_prompt: Option<String>,
    pub available_tools: Option<Vec<HashMap<String, Value>>>,
    /// Replaces the serialized request parameters carried by the prompt context.
    pub model_parameters: Option<Vec<HashMap<String, Value>>>,
    pub metadata: HashMap<String, Value>,
}

/// Hook invoked while raw user input is being prepared.
/// Represents a hook result awaited without holding the registry lock.
pub type PromptHookFuture<'a> = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<Option<PromptHookMutation>, String>> + Send + 'a>,
>;

pub trait PromptInputHook: Send + Sync {
    /// Returns the unique hook identifier.
    fn id(&self) -> &str;

    /// Handles the current prompt context and optionally returns a mutation.
    fn on_event(&self, _context: &PromptHookContext) -> Option<PromptHookMutation> {
        None
    }

    /// Adapts an immediate hook result to the asynchronous dispatcher.
    fn on_event_async<'a>(&'a self, context: &'a PromptHookContext) -> PromptHookFuture<'a> {
        Box::pin(std::future::ready(Ok(self.on_event(context))))
    }
}

/// Hook invoked while chat history is being prepared for model input.
pub trait PromptHistoryHook: Send + Sync {
    /// Returns the unique hook identifier.
    fn id(&self) -> &str;

    /// Handles the current prompt context and optionally returns a mutation.
    fn on_event(&self, _context: &PromptHookContext) -> Option<PromptHookMutation> {
        None
    }

    /// Adapts an immediate hook result to the asynchronous dispatcher.
    fn on_event_async<'a>(&'a self, context: &'a PromptHookContext) -> PromptHookFuture<'a> {
        Box::pin(std::future::ready(Ok(self.on_event(context))))
    }
}

/// Hook invoked while estimate-only history is being prepared.
pub trait PromptEstimateHistoryHook: Send + Sync {
    /// Returns the unique hook identifier.
    fn id(&self) -> &str;

    /// Handles the current prompt context and optionally returns a mutation.
    fn on_event(&self, _context: &PromptHookContext) -> Option<PromptHookMutation> {
        None
    }

    /// Adapts an immediate hook result to the asynchronous dispatcher.
    fn on_event_async<'a>(&'a self, context: &'a PromptHookContext) -> PromptHookFuture<'a> {
        Box::pin(std::future::ready(Ok(self.on_event(context))))
    }
}

/// Hook invoked while composing the system prompt.
pub trait SystemPromptComposeHook: Send + Sync {
    /// Returns the unique hook identifier.
    fn id(&self) -> &str;

    /// Handles the current prompt context and optionally returns a mutation.
    fn on_event(&self, _context: &PromptHookContext) -> Option<PromptHookMutation> {
        None
    }

    /// Adapts an immediate hook result to the asynchronous dispatcher.
    fn on_event_async<'a>(&'a self, context: &'a PromptHookContext) -> PromptHookFuture<'a> {
        Box::pin(std::future::ready(Ok(self.on_event(context))))
    }
}

/// Carries a tool-policy mutation or its original failure without permitting unfiltered execution.
pub type ToolPromptHookFuture<'a> = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<Option<PromptHookMutation>, String>> + Send + 'a>,
>;

/// Hook invoked while composing the tool prompt.
pub trait ToolPromptComposeHook: Send + Sync {
    /// Returns the unique hook identifier.
    fn id(&self) -> &str;

    /// Handles the current prompt context and optionally returns a mutation.
    fn on_event(&self, _context: &PromptHookContext) -> Option<PromptHookMutation> {
        None
    }

    /// Preserves explicit tool-policy failure across the asynchronous dispatcher.
    fn on_event_async<'a>(&'a self, context: &'a PromptHookContext) -> ToolPromptHookFuture<'a> {
        Box::pin(std::future::ready(Ok(self.on_event(context))))
    }
}

/// Hook invoked after a send-message prompt has been assembled.
pub trait PromptFinalizeHook: Send + Sync {
    /// Returns the unique hook identifier.
    fn id(&self) -> &str;

    /// Handles the current prompt context and optionally returns a mutation.
    fn on_event(&self, _context: &PromptHookContext) -> Option<PromptHookMutation> {
        None
    }

    /// Adapts an immediate hook result to the asynchronous dispatcher.
    fn on_event_async<'a>(&'a self, context: &'a PromptHookContext) -> PromptHookFuture<'a> {
        Box::pin(std::future::ready(Ok(self.on_event(context))))
    }
}

/// Hook invoked after an estimate-only prompt has been assembled.
pub trait PromptEstimateFinalizeHook: Send + Sync {
    /// Returns the unique hook identifier.
    fn id(&self) -> &str;

    /// Handles the current prompt context and optionally returns a mutation.
    fn on_event(&self, _context: &PromptHookContext) -> Option<PromptHookMutation> {
        None
    }

    /// Adapts an immediate hook result to the asynchronous dispatcher.
    fn on_event_async<'a>(&'a self, context: &'a PromptHookContext) -> PromptHookFuture<'a> {
        Box::pin(std::future::ready(Ok(self.on_event(context))))
    }
}

type PromptInputHookList = Mutex<Vec<Arc<dyn PromptInputHook>>>;
type PromptHistoryHookList = Mutex<Vec<Arc<dyn PromptHistoryHook>>>;
type PromptEstimateHistoryHookList = Mutex<Vec<Arc<dyn PromptEstimateHistoryHook>>>;
type SystemPromptComposeHookList = Mutex<Vec<Arc<dyn SystemPromptComposeHook>>>;
type ToolPromptComposeHookList = Mutex<Vec<Arc<dyn ToolPromptComposeHook>>>;
type PromptFinalizeHookList = Mutex<Vec<Arc<dyn PromptFinalizeHook>>>;
type PromptEstimateFinalizeHookList = Mutex<Vec<Arc<dyn PromptEstimateFinalizeHook>>>;

static PROMPT_INPUT_HOOKS: OnceLock<PromptInputHookList> = OnceLock::new();
static PROMPT_HISTORY_HOOKS: OnceLock<PromptHistoryHookList> = OnceLock::new();
static PROMPT_ESTIMATE_HISTORY_HOOKS: OnceLock<PromptEstimateHistoryHookList> = OnceLock::new();
static SYSTEM_PROMPT_COMPOSE_HOOKS: OnceLock<SystemPromptComposeHookList> = OnceLock::new();
static TOOL_PROMPT_COMPOSE_HOOKS: OnceLock<ToolPromptComposeHookList> = OnceLock::new();
static PROMPT_FINALIZE_HOOKS: OnceLock<PromptFinalizeHookList> = OnceLock::new();
static PROMPT_ESTIMATE_FINALIZE_HOOKS: OnceLock<PromptEstimateFinalizeHookList> = OnceLock::new();

/// Process-wide registry for prompt pipeline hooks.
pub struct PromptHookRegistry;

impl PromptHookRegistry {
    #[allow(non_snake_case)]
    /// Registers a prompt-input hook, replacing any hook with the same id.
    pub fn registerPromptInputHook(hook: Arc<dyn PromptInputHook>) {
        Self::unregisterPromptInputHook(hook.id());
        PROMPT_INPUT_HOOKS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .unwrap()
            .push(hook);
    }

    #[allow(non_snake_case)]
    /// Unregisters a prompt-input hook by id.
    pub fn unregisterPromptInputHook(hook_id: &str) {
        remove_by_id(
            PROMPT_INPUT_HOOKS.get_or_init(|| Mutex::new(Vec::new())),
            hook_id,
            |hook| hook.id(),
        );
    }

    #[allow(non_snake_case)]
    /// Registers a prompt-history hook, replacing any hook with the same id.
    pub fn registerPromptHistoryHook(hook: Arc<dyn PromptHistoryHook>) {
        Self::unregisterPromptHistoryHook(hook.id());
        PROMPT_HISTORY_HOOKS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .unwrap()
            .push(hook);
    }

    #[allow(non_snake_case)]
    /// Unregisters a prompt-history hook by id.
    pub fn unregisterPromptHistoryHook(hook_id: &str) {
        remove_by_id(
            PROMPT_HISTORY_HOOKS.get_or_init(|| Mutex::new(Vec::new())),
            hook_id,
            |hook| hook.id(),
        );
    }

    #[allow(non_snake_case)]
    /// Registers an estimate-history hook, replacing any hook with the same id.
    pub fn registerPromptEstimateHistoryHook(hook: Arc<dyn PromptEstimateHistoryHook>) {
        Self::unregisterPromptEstimateHistoryHook(hook.id());
        PROMPT_ESTIMATE_HISTORY_HOOKS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .unwrap()
            .push(hook);
    }

    #[allow(non_snake_case)]
    /// Unregisters an estimate-history hook by id.
    pub fn unregisterPromptEstimateHistoryHook(hook_id: &str) {
        remove_by_id(
            PROMPT_ESTIMATE_HISTORY_HOOKS.get_or_init(|| Mutex::new(Vec::new())),
            hook_id,
            |hook| hook.id(),
        );
    }

    #[allow(non_snake_case)]
    /// Registers a system-prompt compose hook, replacing any hook with the same id.
    pub fn registerSystemPromptComposeHook(hook: Arc<dyn SystemPromptComposeHook>) {
        Self::unregisterSystemPromptComposeHook(hook.id());
        SYSTEM_PROMPT_COMPOSE_HOOKS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .unwrap()
            .push(hook);
    }

    #[allow(non_snake_case)]
    /// Unregisters a system-prompt compose hook by id.
    pub fn unregisterSystemPromptComposeHook(hook_id: &str) {
        remove_by_id(
            SYSTEM_PROMPT_COMPOSE_HOOKS.get_or_init(|| Mutex::new(Vec::new())),
            hook_id,
            |hook| hook.id(),
        );
    }

    #[allow(non_snake_case)]
    /// Registers a tool-prompt compose hook, replacing any hook with the same id.
    pub fn registerToolPromptComposeHook(hook: Arc<dyn ToolPromptComposeHook>) {
        Self::unregisterToolPromptComposeHook(hook.id());
        TOOL_PROMPT_COMPOSE_HOOKS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .unwrap()
            .push(hook);
    }

    #[allow(non_snake_case)]
    /// Unregisters a tool-prompt compose hook by id.
    pub fn unregisterToolPromptComposeHook(hook_id: &str) {
        remove_by_id(
            TOOL_PROMPT_COMPOSE_HOOKS.get_or_init(|| Mutex::new(Vec::new())),
            hook_id,
            |hook| hook.id(),
        );
    }

    #[allow(non_snake_case)]
    /// Registers a prompt-finalize hook, replacing any hook with the same id.
    pub fn registerPromptFinalizeHook(hook: Arc<dyn PromptFinalizeHook>) {
        Self::unregisterPromptFinalizeHook(hook.id());
        PROMPT_FINALIZE_HOOKS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .unwrap()
            .push(hook);
    }

    #[allow(non_snake_case)]
    /// Unregisters a prompt-finalize hook by id.
    pub fn unregisterPromptFinalizeHook(hook_id: &str) {
        remove_by_id(
            PROMPT_FINALIZE_HOOKS.get_or_init(|| Mutex::new(Vec::new())),
            hook_id,
            |hook| hook.id(),
        );
    }

    #[allow(non_snake_case)]
    /// Registers an estimate-finalize hook, replacing any hook with the same id.
    pub fn registerPromptEstimateFinalizeHook(hook: Arc<dyn PromptEstimateFinalizeHook>) {
        Self::unregisterPromptEstimateFinalizeHook(hook.id());
        PROMPT_ESTIMATE_FINALIZE_HOOKS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .unwrap()
            .push(hook);
    }

    #[allow(non_snake_case)]
    /// Unregisters an estimate-finalize hook by id.
    pub fn unregisterPromptEstimateFinalizeHook(hook_id: &str) {
        remove_by_id(
            PROMPT_ESTIMATE_FINALIZE_HOOKS.get_or_init(|| Mutex::new(Vec::new())),
            hook_id,
            |hook| hook.id(),
        );
    }

    #[allow(non_snake_case)]
    /// Dispatches prompt-input hooks in registration order.
    pub async fn dispatchPromptInputHooks(
        initial_context: PromptHookContext,
    ) -> Result<PromptHookContext, String> {
        dispatch(
            initial_context,
            PROMPT_INPUT_HOOKS.get_or_init(|| Mutex::new(Vec::new())),
            |hook, context| hook.on_event_async(context),
        )
        .await
    }

    #[allow(non_snake_case)]
    /// Dispatches prompt-history hooks in registration order.
    pub async fn dispatchPromptHistoryHooks(
        initial_context: PromptHookContext,
    ) -> Result<PromptHookContext, String> {
        dispatch(
            initial_context,
            PROMPT_HISTORY_HOOKS.get_or_init(|| Mutex::new(Vec::new())),
            |hook, context| hook.on_event_async(context),
        )
        .await
    }

    #[allow(non_snake_case)]
    /// Dispatches estimate-history hooks in registration order.
    pub async fn dispatchPromptEstimateHistoryHooks(
        initial_context: PromptHookContext,
    ) -> Result<PromptHookContext, String> {
        dispatch(
            initial_context,
            PROMPT_ESTIMATE_HISTORY_HOOKS.get_or_init(|| Mutex::new(Vec::new())),
            |hook, context| hook.on_event_async(context),
        )
        .await
    }

    #[allow(non_snake_case)]
    /// Dispatches system-prompt compose hooks in registration order.
    pub async fn dispatchSystemPromptComposeHooks(
        initial_context: PromptHookContext,
    ) -> Result<PromptHookContext, String> {
        dispatch(
            initial_context,
            SYSTEM_PROMPT_COMPOSE_HOOKS.get_or_init(|| Mutex::new(Vec::new())),
            |hook, context| hook.on_event_async(context),
        )
        .await
    }

    #[allow(non_snake_case)]
    /// Dispatches tool-prompt compose hooks in registration order.
    pub async fn dispatchToolPromptComposeHooks(
        initial_context: PromptHookContext,
    ) -> Result<PromptHookContext, String> {
        let snapshot = TOOL_PROMPT_COMPOSE_HOOKS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .map_err(|error| error.to_string())?
            .clone();
        let mut current = initial_context;
        for hook in snapshot {
            if let Some(mutation) = hook.on_event_async(&current).await? {
                current = apply_mutation(current, mutation);
            }
        }
        Ok(current)
    }

    #[allow(non_snake_case)]
    /// Dispatches prompt-finalize hooks in registration order.
    pub async fn dispatchPromptFinalizeHooks(
        initial_context: PromptHookContext,
    ) -> Result<PromptHookContext, String> {
        dispatch(
            initial_context,
            PROMPT_FINALIZE_HOOKS.get_or_init(|| Mutex::new(Vec::new())),
            |hook, context| hook.on_event_async(context),
        )
        .await
    }

    #[allow(non_snake_case)]
    /// Dispatches estimate-finalize hooks in registration order.
    pub async fn dispatchPromptEstimateFinalizeHooks(
        initial_context: PromptHookContext,
    ) -> Result<PromptHookContext, String> {
        dispatch(
            initial_context,
            PROMPT_ESTIMATE_FINALIZE_HOOKS.get_or_init(|| Mutex::new(Vec::new())),
            |hook, context| hook.on_event_async(context),
        )
        .await
    }
}

fn remove_by_id<THook, F>(hooks: &Mutex<Vec<Arc<THook>>>, hook_id: &str, id_of: F)
where
    THook: ?Sized,
    F: Fn(&Arc<THook>) -> &str,
{
    hooks.lock().unwrap().retain(|hook| id_of(hook) != hook_id);
}

/// Dispatches hook mutations in order and propagates execution failures.
async fn dispatch<THook, F>(
    initial_context: PromptHookContext,
    hooks: &Mutex<Vec<Arc<THook>>>,
    invoke: F,
) -> Result<PromptHookContext, String>
where
    THook: ?Sized,
    F: for<'a> Fn(&'a Arc<THook>, &'a PromptHookContext) -> PromptHookFuture<'a>,
{
    let snapshot = hooks.lock().unwrap().clone();
    let mut current = initial_context;
    for hook in snapshot {
        if let Some(mutation) = invoke(&hook, &current).await? {
            current = apply_mutation(current, mutation);
        }
    }
    Ok(current)
}

fn apply_mutation(
    mut current: PromptHookContext,
    mutation: PromptHookMutation,
) -> PromptHookContext {
    if let Some(raw_input) = mutation.raw_input {
        current.raw_input = Some(raw_input);
    }
    if let Some(processed_input) = mutation.processed_input {
        current.processed_input = Some(processed_input);
    }
    if let Some(chat_history) = mutation.chat_history {
        current.chat_history = chat_history;
    }
    if let Some(prepared_history) = mutation.prepared_history {
        current.prepared_history = prepared_history;
    }
    if let Some(system_prompt) = mutation.system_prompt {
        current.system_prompt = Some(system_prompt);
    }
    if let Some(tool_prompt) = mutation.tool_prompt {
        current.tool_prompt = Some(tool_prompt);
    }
    if let Some(available_tools) = mutation.available_tools {
        current.available_tools = available_tools;
    }
    if let Some(model_parameters) = mutation.model_parameters {
        current.model_parameters = model_parameters;
    }
    if !mutation.metadata.is_empty() {
        current.metadata.extend(mutation.metadata);
    }
    current
}

#[cfg(test)]
mod execution_failure_tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct FailingBeforeHook;
    struct LaterHook(Arc<AtomicBool>);

    impl PromptInputHook for FailingBeforeHook {
        /// Identifies the timed-out handler used by this local dispatch chain.
        fn id(&self) -> &str {
            "before-send"
        }

        /// Returns a terminal deadline failure rather than an absent mutation.
        fn on_event_async<'a>(&'a self, _context: &'a PromptHookContext) -> PromptHookFuture<'a> {
            Box::pin(async { Err("TOOLPKG_BEFORE_HOOK_TIMEOUT: before-send".to_string()) })
        }
    }

    impl PromptInputHook for LaterHook {
        /// Identifies the handler that must never execute after a failed gate.
        fn id(&self) -> &str {
            "later"
        }

        /// Records whether the dispatcher incorrectly continued the before chain.
        fn on_event(&self, _context: &PromptHookContext) -> Option<PromptHookMutation> {
            self.0.store(true, Ordering::SeqCst);
            None
        }
    }

    /// Stops a failed before chain and returns its exact failure without publishing partial success.
    #[tokio::test]
    async fn before_hook_failure_stops_dispatch_and_reaches_the_caller() {
        let continued = Arc::new(AtomicBool::new(false));
        let hooks: Mutex<Vec<Arc<dyn PromptInputHook>>> = Mutex::new(vec![
            Arc::new(FailingBeforeHook),
            Arc::new(LaterHook(continued.clone())),
        ]);
        let result = dispatch(PromptHookContext::default(), &hooks, |hook, context| {
            hook.on_event_async(context)
        })
        .await;
        assert_eq!(
            result.err().as_deref(),
            Some("TOOLPKG_BEFORE_HOOK_TIMEOUT: before-send")
        );
        assert!(!continued.load(Ordering::SeqCst));
    }
}
