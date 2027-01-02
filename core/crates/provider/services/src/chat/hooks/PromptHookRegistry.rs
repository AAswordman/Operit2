use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use arc_swap::ArcSwap;

use serde_json::Value;

use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_model::MessagePartCodec::MessagePartCodec;
use operit_util::ChatUtils::ChatUtils;

// The host owns these counters. They never enter hook metadata or model input.
tokio::task_local! {
    static PLUGIN_TOKENS: RefCell<BTreeMap<String, i64>>;
}

/// Isolates plugin accounting for one send or estimate, including nested preparations.
pub(crate) async fn measure_prompt<F: std::future::Future>(prepare: F) -> F::Output {
    PLUGIN_TOKENS.scope(RefCell::default(), prepare).await
}

/// Moves the counters into the prepared window once, before any later tool rounds.
pub(crate) fn take_plugin_tokens() -> BTreeMap<String, i64> {
    PLUGIN_TOKENS.with(|tokens| tokens.take())
}

/// Excludes contributions to a prompt replaced by a saved device prefix.
pub(crate) fn discard_plugin_tokens() {
    let _ = PLUGIN_TOKENS.try_with(|tokens| tokens.borrow_mut().clear());
}

/// Attributes each visible package description or accepted hook change to its owner.
pub fn record_plugin_tokens(owner: &str, measure: impl FnOnce() -> i64) {
    let _ = PLUGIN_TOKENS.try_with(|tokens| {
        let delta = measure();
        if delta != 0 {
            *tokens.borrow_mut().entry(owner.to_owned()).or_default() += delta;
        }
    });
}

/// Measures only system messages, using the same visible text as the window breakdown.
fn system_tokens(history: &[PromptTurn]) -> i64 {
    history.iter().filter(|turn| turn.kind == PromptTurnKind::SYSTEM).map(|turn| {
        if turn.parts.is_empty() {
            ChatUtils::estimate_token_count(&turn.content)
        } else {
            ChatUtils::estimate_token_count(&format!("{}{}", turn.content, MessagePartCodec::visibleText(&turn.parts)))
        }
    }).sum()
}

/// Counts the net change in the field consumed by this stage, excluding echoed history.
pub fn record_plugin_mutation(owner: &str, current: &PromptHookContext, change: &PromptHookMutation) {
    record_plugin_tokens(owner, || {
        let text_delta = |old: &Option<String>, new: &Option<String>| match new {
            Some(text) if new != old => ChatUtils::estimate_token_count(text)
                - old.as_deref().map_or(0, ChatUtils::estimate_token_count),
            _ => 0,
        };
        match current.stage.as_str() {
            "before_compose_system_prompt" | "compose_system_prompt_sections" | "after_compose_system_prompt" =>
                text_delta(&current.system_prompt, &change.system_prompt),
            "build_tool_prompt" | "before_compose_tool_prompt" | "filter_tool_prompt_items" | "after_compose_tool_prompt" =>
                text_delta(&current.tool_prompt, &change.tool_prompt),
            "before_prepare_history" => change.chat_history.as_deref().map_or(0, |next|
                system_tokens(next) - system_tokens(&current.chat_history)),
            "after_prepare_history" | "before_finalize_prompt" | "before_send_to_model" =>
                change.prepared_history.as_deref().map_or(0, |next|
                    system_tokens(next) - system_tokens(&current.prepared_history)),
            _ => 0,
        }
    });
}

#[derive(Clone)]
/// Mutable prompt-building context passed through registered prompt hooks.
pub struct PromptHookContext {
    pub stage: String,
    pub chat_id: Option<String>,
    pub function_type: Option<String>,
    pub prompt_function_type: Option<String>,
    pub use_english: Option<bool>,
    /// Set by the host once the request's tool policy is known. Hooks cannot mutate it.
    pub tools_enabled: Option<bool>,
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
            tools_enabled: None,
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

/// Registry for the prompt pipeline hooks of one application runtime.
///
/// Every `OperitApplication` owns one registry (reached through `ProviderRuntimeContext`),
/// so assembling a second runtime in the same process dispatches only its own bridges
/// instead of letting the latest registration hijack the whole process.
#[derive(Default)]
pub struct PromptHookRegistry {
    prompt_input_hooks: ArcSwap<Vec<Arc<dyn PromptInputHook>>>,
    prompt_history_hooks: ArcSwap<Vec<Arc<dyn PromptHistoryHook>>>,
    prompt_estimate_history_hooks: ArcSwap<Vec<Arc<dyn PromptEstimateHistoryHook>>>,
    system_prompt_compose_hooks: ArcSwap<Vec<Arc<dyn SystemPromptComposeHook>>>,
    tool_prompt_compose_hooks: ArcSwap<Vec<Arc<dyn ToolPromptComposeHook>>>,
    prompt_finalize_hooks: ArcSwap<Vec<Arc<dyn PromptFinalizeHook>>>,
    prompt_estimate_finalize_hooks: ArcSwap<Vec<Arc<dyn PromptEstimateFinalizeHook>>>,
}


impl PromptHookRegistry {
    /// Creates an empty prompt hook registry for one runtime.
    pub fn new() -> Self {
        Self::default()
    }

    #[allow(non_snake_case)]
    /// Registers a prompt-input hook, replacing any hook with the same id.
    pub fn registerPromptInputHook(&self, hook: Arc<dyn PromptInputHook>) {
        replace_by_id(&self.prompt_input_hooks, hook, |hook| hook.id());
    }

    #[allow(non_snake_case)]
    /// Unregisters a prompt-input hook by id.
    pub fn unregisterPromptInputHook(&self, hook_id: &str) {
        remove_by_id(&self.prompt_input_hooks, hook_id, |hook| hook.id());
    }

    #[allow(non_snake_case)]
    /// Registers a prompt-history hook, replacing any hook with the same id.
    pub fn registerPromptHistoryHook(&self, hook: Arc<dyn PromptHistoryHook>) {
        replace_by_id(&self.prompt_history_hooks, hook, |hook| hook.id());
    }

    #[allow(non_snake_case)]
    /// Unregisters a prompt-history hook by id.
    pub fn unregisterPromptHistoryHook(&self, hook_id: &str) {
        remove_by_id(&self.prompt_history_hooks, hook_id, |hook| hook.id());
    }

    #[allow(non_snake_case)]
    /// Registers an estimate-history hook, replacing any hook with the same id.
    pub fn registerPromptEstimateHistoryHook(&self, hook: Arc<dyn PromptEstimateHistoryHook>) {
        replace_by_id(&self.prompt_estimate_history_hooks, hook, |hook| hook.id());
    }

    #[allow(non_snake_case)]
    /// Unregisters an estimate-history hook by id.
    pub fn unregisterPromptEstimateHistoryHook(&self, hook_id: &str) {
        remove_by_id(
            &self.prompt_estimate_history_hooks,
            hook_id,
            |hook| hook.id(),
        );
    }

    #[allow(non_snake_case)]
    /// Registers a system-prompt compose hook, replacing any hook with the same id.
    pub fn registerSystemPromptComposeHook(&self, hook: Arc<dyn SystemPromptComposeHook>) {
        replace_by_id(&self.system_prompt_compose_hooks, hook, |hook| hook.id());
    }

    #[allow(non_snake_case)]
    /// Unregisters a system-prompt compose hook by id.
    pub fn unregisterSystemPromptComposeHook(&self, hook_id: &str) {
        remove_by_id(
            &self.system_prompt_compose_hooks,
            hook_id,
            |hook| hook.id(),
        );
    }

    #[allow(non_snake_case)]
    /// Registers a tool-prompt compose hook, replacing any hook with the same id.
    pub fn registerToolPromptComposeHook(&self, hook: Arc<dyn ToolPromptComposeHook>) {
        replace_by_id(&self.tool_prompt_compose_hooks, hook, |hook| hook.id());
    }

    #[allow(non_snake_case)]
    /// Unregisters a tool-prompt compose hook by id.
    pub fn unregisterToolPromptComposeHook(&self, hook_id: &str) {
        remove_by_id(&self.tool_prompt_compose_hooks, hook_id, |hook| hook.id());
    }

    #[allow(non_snake_case)]
    /// Registers a prompt-finalize hook, replacing any hook with the same id.
    pub fn registerPromptFinalizeHook(&self, hook: Arc<dyn PromptFinalizeHook>) {
        replace_by_id(&self.prompt_finalize_hooks, hook, |hook| hook.id());
    }

    #[allow(non_snake_case)]
    /// Unregisters a prompt-finalize hook by id.
    pub fn unregisterPromptFinalizeHook(&self, hook_id: &str) {
        remove_by_id(&self.prompt_finalize_hooks, hook_id, |hook| hook.id());
    }

    #[allow(non_snake_case)]
    /// Registers an estimate-finalize hook, replacing any hook with the same id.
    pub fn registerPromptEstimateFinalizeHook(&self, hook: Arc<dyn PromptEstimateFinalizeHook>) {
        replace_by_id(&self.prompt_estimate_finalize_hooks, hook, |hook| hook.id());
    }

    #[allow(non_snake_case)]
    /// Unregisters an estimate-finalize hook by id.
    pub fn unregisterPromptEstimateFinalizeHook(&self, hook_id: &str) {
        remove_by_id(
            &self.prompt_estimate_finalize_hooks,
            hook_id,
            |hook| hook.id(),
        );
    }

    #[allow(non_snake_case)]
    /// Dispatches prompt-input hooks in registration order.
    pub async fn dispatchPromptInputHooks(
        &self,
        initial_context: PromptHookContext,
    ) -> Result<PromptHookContext, String> {
        dispatch(
            initial_context,
            &self.prompt_input_hooks,
            |hook, context| hook.on_event_async(context),
        )
        .await
    }

    #[allow(non_snake_case)]
    /// Dispatches prompt-history hooks in registration order.
    pub async fn dispatchPromptHistoryHooks(
        &self,
        initial_context: PromptHookContext,
    ) -> Result<PromptHookContext, String> {
        dispatch(
            initial_context,
            &self.prompt_history_hooks,
            |hook, context| hook.on_event_async(context),
        )
        .await
    }

    #[allow(non_snake_case)]
    /// Dispatches estimate-history hooks in registration order.
    pub async fn dispatchPromptEstimateHistoryHooks(
        &self,
        initial_context: PromptHookContext,
    ) -> Result<PromptHookContext, String> {
        dispatch(
            initial_context,
            &self.prompt_estimate_history_hooks,
            |hook, context| hook.on_event_async(context),
        )
        .await
    }

    #[allow(non_snake_case)]
    /// Dispatches system-prompt compose hooks in registration order.
    pub async fn dispatchSystemPromptComposeHooks(
        &self,
        initial_context: PromptHookContext,
    ) -> Result<PromptHookContext, String> {
        dispatch(
            initial_context,
            &self.system_prompt_compose_hooks,
            |hook, context| hook.on_event_async(context),
        )
        .await
    }

    #[allow(non_snake_case)]
    /// Dispatches tool-prompt compose hooks in registration order.
    pub async fn dispatchToolPromptComposeHooks(
        &self,
        initial_context: PromptHookContext,
    ) -> Result<PromptHookContext, String> {
        let snapshot = self.tool_prompt_compose_hooks.load_full();
        let mut current = initial_context;
        for hook in snapshot.iter() {
            if let Some(mutation) = hook.on_event_async(&current).await? {
                current = apply_mutation(current, mutation);
            }
        }
        Ok(current)
    }

    #[allow(non_snake_case)]
    /// Dispatches prompt-finalize hooks in registration order.
    pub async fn dispatchPromptFinalizeHooks(
        &self,
        initial_context: PromptHookContext,
    ) -> Result<PromptHookContext, String> {
        dispatch(
            initial_context,
            &self.prompt_finalize_hooks,
            |hook, context| hook.on_event_async(context),
        )
        .await
    }

    #[allow(non_snake_case)]
    /// Dispatches estimate-finalize hooks in registration order.
    pub async fn dispatchPromptEstimateFinalizeHooks(
        &self,
        initial_context: PromptHookContext,
    ) -> Result<PromptHookContext, String> {
        dispatch(
            initial_context,
            &self.prompt_estimate_finalize_hooks,
            |hook, context| hook.on_event_async(context),
        )
        .await
    }
}

/// Removes a hook by publishing an updated registration snapshot.
fn remove_by_id<THook, F>(hooks: &ArcSwap<Vec<Arc<THook>>>, hook_id: &str, id_of: F)
where
    THook: ?Sized,
    F: Fn(&Arc<THook>) -> &str,
{
    hooks.rcu(|current| {
        current
            .iter()
            .filter(|hook| id_of(hook) != hook_id)
            .cloned()
            .collect::<Vec<_>>()
    });
}

/// Replaces a hook and appends it to the registration order in one publication.
fn replace_by_id<THook: ?Sized>(
    hooks: &ArcSwap<Vec<Arc<THook>>>,
    hook: Arc<THook>,
    id_of: impl Fn(&Arc<THook>) -> &str,
) {
    let id = id_of(&hook);
    hooks.rcu(|current| {
        let mut updated = current.as_ref().clone();
        updated.retain(|old| id_of(old) != id);
        updated.push(hook.clone());
        updated
    });
}

/// Dispatches hook mutations in order and propagates execution failures.
async fn dispatch<THook, F>(
    initial_context: PromptHookContext,
    hooks: &ArcSwap<Vec<Arc<THook>>>,
    invoke: F,
) -> Result<PromptHookContext, String>
where
    THook: ?Sized,
    F: for<'a> Fn(&'a Arc<THook>, &'a PromptHookContext) -> PromptHookFuture<'a>,
{
    let snapshot = hooks.load_full();
    let mut current = initial_context;
    for hook in snapshot.iter() {
        if let Some(mutation) = invoke(hook, &current).await? {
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
        let hooks: ArcSwap<Vec<Arc<dyn PromptInputHook>>> = ArcSwap::from_pointee(vec![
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
