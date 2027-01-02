use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::future::Future;

use futures_util::future::join_all;
use serde::{Deserialize, Serialize};

use operit_tools::tools::AIToolHandler::AIToolHandler;
use operit_tools::tools::ToolResultDataClasses::stringResultData;
use operit_tools::ConversationMarkupManager::{ConversationMarkupManager, ToolResult};
use operit_util::AppLogger::AppLogger;

const TAG: &str = "ToolExecutionManager";
const PACKAGE_PROXY_TOOL_NAME: &str = "package_proxy";

tokio::task_local! {
    static TOOL_RUNTIME_CONTEXT: ToolRuntimeContext;
    static TOOL_INVOCATION_CONTEXT: ToolInvocationContext;
}


/// Context made available while a batch of tool invocations is executing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolRuntimeContext {
    /// Keeps the authenticated caller label outside business tool arguments.
    #[serde(default)]
    pub callerName: Option<String>,
    pub callerChatId: Option<String>,
    pub callerParticipantId: Option<String>,
    pub workspacePath: Option<String>,
    pub workspaceFolders: Vec<String>,
    /// Identifies the native-authenticated configuration owner captured for this execution.
    pub extensionOwner: String,
    /// Preserves current execution data for the active turn; never persisted on a message.
    pub executionData: serde_json::Map<String, serde_json::Value>,
}

impl ToolRuntimeContext {
    /// A real workspace takes precedence over the chat's persistent output area.
    pub fn fileDirectory(&self, storage: Arc<dyn operit_host_api::RuntimeStorageHost>) -> Result<Option<String>, String> {
        if let Some(path) = self.workspacePath.as_ref().filter(|path| !path.trim().is_empty()) {
            return Ok(Some(path.clone()));
        }
        match self.callerChatId.as_deref() {
            Some(id) => operit_store::ChatOutputStore::ChatOutputStore::new(storage).prepare(id),
            None => Ok(None),
        }
    }

    /// Rejects unauthenticated or malformed turn identities before entering any policy dispatch.
    pub fn validateExecutionContext(&self) -> Result<(), String> {
        if self.extensionOwner.trim().is_empty()
            || self.extensionOwner.trim() != self.extensionOwner
        {
            return Err("Tool execution context requires an exact authenticated extensionOwner".to_string());
        }
        for (field, value) in [
            ("chatId", self.callerChatId.as_deref()),
            ("participantId", self.callerParticipantId.as_deref()),
        ] {
            if let Some(value) = value {
                if value.trim().is_empty() || value.trim() != value {
                    return Err(format!("Tool execution context {field} must be exact nonblank text"));
                }
            }
        }
        Ok(())
    }
}

/// Name-value parameter parsed from a model tool invocation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolParameter {
    pub name: String,
    pub value: String,
}

/// Parsed model request for one AI tool invocation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AITool {
    pub name: String,
    pub parameters: Vec<ToolParameter>,
}

/// Preserves structured parameters through the common invocation pipeline.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub name: String,
    pub parameters: BTreeMap<String, serde_json::Value>,
}

impl ToolCall {
    /// Resolves an explicit proxy envelope once before the sole lifecycle; nested proxies are rejected.
    pub(crate) fn resolveTarget(&self) -> Result<Self, String> {
        if self.name != PACKAGE_PROXY_TOOL_NAME { return Ok(self.clone()); }
        for key in self.parameters.keys() {
            if !matches!(key.as_str(), "tool_name" | "params" | "timeout_ms" | "call_purpose") {
                return Err(format!("Unexpected proxy parameter: {key}. Put target tool parameters inside params as a JSON object."));
            }
        }
        let name = self.parameters.get("tool_name").and_then(serde_json::Value::as_str)
            .ok_or("Proxy tool_name must be text at the top level of package_proxy, outside params. Put only target tool arguments inside params.")?;
        if name.trim().is_empty() || name.trim() != name { return Err("Proxy tool_name must be exact nonblank text".into()); }
        if name == PACKAGE_PROXY_TOOL_NAME { return Err(format!("Proxy cannot target another proxy: {name}")); }
        match name.split_once(':') {
            Some((package, method)) if !package.is_empty() && !method.is_empty() && !method.contains(':') => {},
            _ => return Err("tool_name must use packageName:toolName format".into()),
        }
        let value = self.parameters.get("params").ok_or("Proxy params is required")?;
        let mut object = match value {
            serde_json::Value::String(text) => serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(text).map_err(|error| error.to_string())?,
            serde_json::Value::Object(object) => object.clone(),
            _ => return Err("Proxy params must be a JSON object or its legacy text encoding".into()),
        };
        // A top-level declaration parameter is review-only and carries over to the resolved target
        // call so the compliance review can read it before it is stripped from execution arguments.
        if let Some(serde_json::Value::String(purpose)) = self.parameters.get("call_purpose") {
            object.entry("call_purpose".to_string()).or_insert_with(|| serde_json::Value::String(purpose.clone()));
        }
        let parameters = object.into_iter().collect::<BTreeMap<_, _>>();
        Ok(Self { name: name.to_string(), parameters })
    }

    /// Removes the reserved call_purpose declaration from execution arguments.
    pub fn withoutCallPurpose(&self) -> ToolCall {
        let mut parameters = self.parameters.clone();
        parameters.remove("call_purpose");
        ToolCall { name: self.name.clone(), parameters }
    }

    /// Adapts values only at the legacy executor and text-hook contract boundary.
    pub fn toLegacyTool(&self) -> AITool {
        AITool {
            name: self.name.clone(),
            parameters: self.parameters.iter().map(|(name, value)| ToolParameter {
                name: name.clone(),
                value: match value {
                    serde_json::Value::String(text) => text.clone(),
                    value => value.to_string(),
                },
            }).collect(),
        }
    }
}

impl From<&AITool> for ToolCall {
    /// Adapts model text without interpreting its contents as JSON or caller identity.
    fn from(tool: &AITool) -> Self {
        Self {
            name: tool.name.clone(),
            parameters: tool.parameters.iter().map(|parameter| (
                parameter.name.clone(), serde_json::Value::String(parameter.value.clone()),
            )).collect(),
        }
    }
}

/// Carries native-owned caller state independently of public tool parameters and shared registrations.
#[derive(Clone)]
pub struct ToolInvocationContext {
    host: AIToolHandler,
    snapshot: ToolInvocationSnapshot,
}

/// Captures transport-independent turn and hook state before any Host scheduling boundary.
#[derive(Clone, Default)]
pub(crate) struct ToolInvocationSnapshot {
    pub turnSnapshot: Option<ToolRuntimeContext>,
    activeHooks: BTreeSet<String>,
    pub(crate) aiCall: bool,
}

impl ToolInvocationContext {
    /// Captures the actual caller-bound handler, turn snapshot and inherited hook scope.
    pub(crate) fn capture(host: AIToolHandler) -> Self {
        let snapshot = match TOOL_INVOCATION_CONTEXT.try_with(|context| context.snapshot.clone()) {
            Ok(snapshot) => snapshot,
            Err(_) => match TOOL_RUNTIME_CONTEXT.try_with(Clone::clone) {
                Ok(turn) => ToolInvocationSnapshot { turnSnapshot: Some(turn), aiCall: host.invocationSnapshot.aiCall, ..Default::default() },
                Err(_) => host.invocationSnapshot.clone(),
            },
        };
        Self { host, snapshot }
    }

    /// Clones the immutable snapshot for transfer to an engine-bound native host.
    pub(crate) fn snapshot(&self) -> ToolInvocationSnapshot { self.snapshot.clone() }

    /// Retains AI origin across nested plugin calls without restricting independent user calls.
    pub(crate) fn withPolicy(mut self, policy: &ToolExecutionPolicy) -> Self {
        self.snapshot.aiCall |= matches!(policy, ToolExecutionPolicy::Ai);
        self
    }

    /// Identifies AI-originated work from native caller state, never public tool arguments.
    pub fn isAiCall(&self) -> bool { self.snapshot.aiCall }

    /// Borrows the immutable caller-bound handler carrying its authenticated owner and storage session.
    pub fn host(&self) -> &AIToolHandler { &self.host }

    /// Requires the immutable engine-bound owner to remain registered and enabled.
    pub fn requirePluginOwner(&self) -> Result<String, String> {
        let owner = self.host.authenticatedExtensionOwner.as_deref()
            .ok_or_else(|| "Plugin operations require a real ToolPkg execution owner".to_string())?;
        if owner.trim().is_empty() || owner.trim() != owner { return Err("Plugin execution owner is not exact nonblank text".into()); }
        let manager = self.host.getOrCreatePackageManager();
        let registry = manager.load_full();
        registry.requireEnabledToolPkgContainer(owner)?;
        Ok(owner.to_string())
    }

    /// Borrows the exact captured model turn independently of the executing plugin's ownership.
    pub fn turnSnapshot(&self) -> Option<&ToolRuntimeContext> { self.snapshot.turnSnapshot.as_ref() }

    /// Returns whether this invocation is already executing the named hook.
    pub fn isHookActive(&self, id: &str) -> bool { self.snapshot.activeHooks.contains(id) }

    /// Captures a nested scope before awaiting the named hook.
    pub fn withHook(&self, id: &str) -> Self {
        let mut nested = self.clone();
        nested.snapshot.activeHooks.insert(id.to_owned());
        nested
    }

    /// Reinstalls native caller state for synchronous hook dispatch and cancellation cleanup.
    pub fn scopeSync<T>(self, action: impl FnOnce() -> T) -> T {
        let turn = self.snapshot.turnSnapshot.clone();
        let scoped = || TOOL_INVOCATION_CONTEXT.sync_scope(self, action);
        match turn {
            Some(turn) => TOOL_RUNTIME_CONTEXT.sync_scope(turn, scoped),
            None => scoped(),
        }
    }

    /// Keeps native caller state available throughout this asynchronous invocation.
    pub async fn scope<T, F: Future<Output = T>>(self, future: F) -> T {
        let turn = self.snapshot.turnSnapshot.clone();
        let scoped = TOOL_INVOCATION_CONTEXT.scope(self, future);
        match turn {
            Some(turn) => TOOL_RUNTIME_CONTEXT.scope(turn, scoped).await,
            None => scoped.await,
        }
    }
}

/// Parsed tool invocation plus its source text location in the assistant response.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolInvocation {
    pub tool: AITool,
    pub callId: String,
    pub partId: String,
}

/// Captures a completed request to move one chat to another CoreNode.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteChangeIntent {
    pub targetNodeId: String,
}

/// Owns finalized results and separate display and provider projections.
pub struct ToolExecutionBatch {
    pub results: Vec<ToolResult>,
    pub parts: Vec<operit_model::MessagePart::MessagePart>,
    pub routeChangeIntent: Option<RouteChangeIntent>,
}

/// Parses model tool calls, checks permissions, and executes tools through handlers.
pub struct ToolExecutionManager;

/// Selects native-owned admission policy without exposing permission controls to JavaScript parameters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolExecutionPolicy {
    /// Dispatches AI lifecycle hooks and applies permission preflight.
    Ai,
    /// Executes an ordinary JavaScript or application request without AI lifecycle hooks or permission preflight.
    Direct,
}

impl ToolExecutionManager {
    /// Returns the native context captured for the current invocation and its awaited hooks.
    pub fn currentToolInvocationContext() -> Option<ToolInvocationContext> {
        TOOL_INVOCATION_CONTEXT.try_with(Clone::clone).ok()
    }

    /// Returns the runtime context for the currently executing tool batch.
    pub fn currentToolRuntimeContext() -> Option<ToolRuntimeContext> {
        TOOL_RUNTIME_CONTEXT.try_with(Clone::clone).ok()
    }

    /// Scopes an owned turn snapshot to one asynchronous execution, including every awaited hook.
    pub async fn scopeToolRuntimeContext<T, F>(context: ToolRuntimeContext, future: F) -> T
    where
        F: Future<Output = T>,
    {
        TOOL_RUNTIME_CONTEXT.scope(context, future).await
    }

    /// Selects validated calls from canonical message parts without inspecting their text payloads.
    pub fn invocationsFromParts(parts: &[operit_model::MessagePart::MessagePart]) -> Result<Vec<ToolInvocation>, String> {
        let mut seen = std::collections::HashSet::new();
        parts.iter().filter(|part| part.kind == operit_model::MessagePart::MessagePartKind::ToolCall).map(|part| {
            if part.incomplete { return Err("Cannot execute an incomplete tool call".into()); }
            let callId = part.toolCallId.clone().ok_or("Tool call has no identity")?;
            let name = part.toolName.clone().filter(|name| !name.trim().is_empty()).ok_or("Tool call has no executable name")?;
            if callId.is_empty() || !seen.insert(callId.clone()) { return Err("Tool call identity is empty or duplicated".into()); }
            if part.arguments.is_none() { return Err("Tool call requires typed arguments".into()); }
            Ok(ToolInvocation {
                callId, partId: part.partId.clone(),
                tool: AITool { name, parameters: part.toolParameters()?.into_iter().map(|(name, value)| ToolParameter { name, value }).collect() },
            })
        }).collect()
    }

    /// Runs all calls in one response concurrently and returns their results in response order.
    pub async fn executeInvocations(
        invocations: &[ToolInvocation],
        toolHandler: &AIToolHandler,
        callerName: Option<String>,
        callerChatId: Option<String>,
        callerParticipantId: Option<String>,
        workspacePath: Option<String>,
        workspaceFolders: Vec<String>,
        extensionOwner: String,
        executionData: serde_json::Map<String, serde_json::Value>,
    ) -> Result<ToolExecutionBatch, String> {
        let runtimeContext = ToolRuntimeContext {
            callerName: callerName.clone(),
            callerChatId: callerChatId.clone(),
            callerParticipantId: callerParticipantId.clone(),
            workspacePath: workspacePath.clone(),
            workspaceFolders: workspaceFolders.clone(),
            extensionOwner,
            executionData,
        };
        runtimeContext.validateExecutionContext()?;
        Self::scopeToolRuntimeContext(runtimeContext, async move {
        let mut toolHandler = toolHandler.clone();
        let mut results = Vec::new();
        let mut modelResults = Vec::new();
        let mut displays = Vec::new();
        let mut routeChangeIntent = None;
        let requestedToolNames = invocations
            .iter()
            .map(|invocation| invocation.tool.name.clone())
            .collect::<Vec<_>>()
            .join(", ");
        AppLogger::v_with_level(
            TAG,
            &format!(
                "tool.execution.batch_start requestedCount={} tools=[{}] callerNameSet={} callerChatIdSet={} callerParticipantIdSet={}",
                invocations.len(),
                requestedToolNames,
                callerName.is_some(),
                callerChatId.is_some(),
                callerParticipantId.is_some(),
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_3,
        );
        toolHandler.registerDefaultTools();
        let handler = &toolHandler;
        let outcomes = join_all(invocations.iter().map(|invocation| async move {
            let displayToolName = Self::resolveDisplayToolName(&invocation.tool);
            AppLogger::trace_detail(TAG, &format!(
                "tool.execution.start tool={} params={} callId={}",
                displayToolName, invocation.tool.parameters.len(), invocation.callId
            ));
            let call = ToolCall::from(&invocation.tool);
            let collected = handler.executeToolInvocation(&call, ToolExecutionPolicy::Ai).await;
            (invocation, displayToolName, collected)
        })).await;
        for (invocation, displayToolName, outcome) in outcomes {
            let collected = outcome?;
            let last = collected.last().expect("collected not empty");
            let finalResult = Self::combineInvocationResults(&displayToolName, &collected, false);
            let modelResult = Self::combineInvocationResults(&displayToolName, &collected, true);
            if let Some(intent) = Self::routeChangeIntentForResult(&invocation.tool, last) {
                routeChangeIntent = Some(intent);
            }
            AppLogger::v_with_level(
                TAG,
                &format!(
                    "tool.execution.complete tool={} success={} rawResultCount={} combinedBytes={}",
                    displayToolName,
                    finalResult.success,
                    collected.len(),
                    finalResult.result.toString().len()
                ),
                operit_util::AppLogger::VERBOSE_LEVEL_3,
            );
            displays.push(toolHandler.toolDisplayDeclaration(&displayToolName).await);
            results.push(finalResult);
            modelResults.push(modelResult);
        }

        let parts = results.iter().zip(&modelResults).zip(&displays).zip(invocations)
            .map(|(((result, modelResult), display), invocation)| ConversationMarkupManager::toolResultPart(
                invocation.callId.clone(), result, modelResult, display.as_ref(),
            )).collect();
        let batch = ToolExecutionBatch { results, parts, routeChangeIntent };
        AppLogger::v_with_level(
            TAG,
            &format!(
                "tool.execution.batch_complete requestedCount={} resultCount={} messageBytes={}",
                invocations.len(),
                batch.results.len(),
                batch.parts.iter().map(|part| part.content.len()).sum::<usize>()
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_3,
        );
        Ok(batch)
        }).await
    }

    /// Projects each emitted step before combining it, preserving both file summaries and errors.
    fn combineInvocationResults(toolName: &str, collected: &[ToolResult], forModel: bool) -> ToolResult {
        let last = collected.last().expect("collected not empty");
        let result = if collected.len() == 1 {
            last.result.clone()
        } else {
            stringResultData(collected.iter().map(|item| {
                if item.success {
                    let detail = if forModel { item.result.toModelString() } else { item.result.toString() };
                    detail.trim().to_string()
                } else {
                    format!("Step error: {}", item.error.as_deref().unwrap_or("Unknown error"))
                }
            }).collect::<Vec<_>>().join("\n").trim().to_string())
        };
        ToolResult { toolName: toolName.to_string(), success: last.success, result, error: last.error.clone() }
    }

    /// Builds a route-change intent from the successful switch_core tool result.
    #[allow(non_snake_case)]
    fn routeChangeIntentForResult(tool: &AITool, result: &ToolResult) -> Option<RouteChangeIntent> {
        if Self::resolveDisplayToolName(tool).trim() != "switch_core"
            || result.toolName.trim() != "switch_core"
            || !result.success
        {
            return None;
        }
        Some(RouteChangeIntent {
            targetNodeId: result.result.toString().trim().to_string(),
        })
    }

    /// Returns only a presentation name; execution arguments are resolved strictly by ToolCall.
    fn resolveDisplayToolName(tool: &AITool) -> String {
        match tool.name.as_str() {
            PACKAGE_PROXY_TOOL_NAME => {
                match tool.parameters.iter().find(|parameter| parameter.name == "tool_name") {
                    Some(parameter) => parameter.value.clone(),
                    None => tool.name.clone(),
                }
            },
            _ => tool.name.clone(),
        }
    }

    fn getParameterValue(tool: &AITool, name: &str) -> Option<String> {
        tool.parameters
            .iter()
            .find(|parameter| parameter.name == name)
            .map(|parameter| parameter.value.trim().to_string())
    }

    fn buildToolNotAvailableErrorMessage(toolName: &str) -> String {
        if toolName.contains('.') && !toolName.contains(':') {
            let parts = toolName.splitn(2, '.').collect::<Vec<_>>();
            return format!(
                "Tool invocation syntax error: for tools inside a package, use the 'packName:toolName' format instead of '{}'. You may want to call '{}:{}'.",
                toolName,
                parts.get(0).copied().unwrap_or(""),
                parts.get(1).copied().unwrap_or("")
            );
        }

        if toolName.contains(':') {
            let parts = toolName.splitn(2, ':').collect::<Vec<_>>();
            let packName = parts[0];
            let toolNamePart = parts.get(1).copied().unwrap_or("");
            return format!(
                "Tool package '{}' is not activated. Auto-activation was attempted but failed, or tool '{}' does not exist. Please use 'use_package' with package name '{}' to check available tools.",
                packName, toolNamePart, packName
            );
        }

        format!(
            "Tool '{}' is unavailable or does not exist. If this is a tool inside a package, call it using the 'packName:toolName' format.",
            toolName
        )
    }

    fn unescapeXml(input: &str) -> String {
        let mut result = input.to_string();
        if result.starts_with("<![CDATA[") && result.ends_with("]]>") {
            result = result[9..result.len() - 3].to_string();
        }
        if result.ends_with("]]>") {
            result.truncate(result.len() - 3);
        }
        if result.starts_with("<![CDATA[") {
            result = result[9..].to_string();
        }
        result
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
    }
}

/// Executes independent requests through immutable, concurrently shareable services.
pub trait ToolExecutor: Send + Sync {
    /// Validates one request without storing invocation state in the executor.
    fn validateParameters(&self, tool: &AITool) -> ToolValidationResult;
    /// Declares the request's resource boundary before execution.
    fn accessSpec(&self, tool: &AITool) -> Result<ToolAccessSpec, String>;
    /// Executes one request; resource-specific Host services own any required synchronization.
    fn invokeAndStream(&self, tool: &AITool) -> Vec<ToolResult>;
}

/// Represents a tool result produced without blocking its calling executor.
pub type ToolInvocationFuture<'a> =
    std::pin::Pin<Box<dyn std::future::Future<Output = Vec<ToolResult>> + Send + 'a>>;

/// Shares asynchronous services while each call retains its own arguments, context and future.
pub trait AsyncToolExecutor: Send + Sync {
    /// Validates a request before its execution begins.
    fn validateParameters(&self, tool: &AITool) -> ToolValidationResult;
    /// Declares the access boundary of the asynchronous tool.
    fn accessSpec(&self, tool: &AITool) -> Result<ToolAccessSpec, String>;
    /// Executes one invocation on its asynchronous result path.
    fn invokeAndStreamAsync<'a>(&'a self, tool: &'a AITool, context: &'a ToolInvocationContext) -> ToolInvocationFuture<'a>;
}

/// Holds one validated invocation and its optional native AI access declaration.
pub struct PreparedToolInvocation<'a> {
    pub access: Option<ToolAccessSpec>,
    pub invoke: ToolInvocationFuture<'a>,
}

/// Prepares typed concurrent operations without retaining mutable invocation state.
pub trait SharedToolExecutor: Send + Sync {
    /// Decodes and validates once, declaring access only when native AI admission requires it.
    fn prepare<'a>(&'a self, request: &'a ToolCall, context: &'a ToolInvocationContext, checkAccess: bool)
        -> Result<PreparedToolInvocation<'a>, String>;
}

/// Records the execution contract explicitly selected when a tool is registered.
pub enum RegisteredToolExecutor {
    /// Declares an invocation envelope resolved before execution, never an executable forwarding tool.
    Alias,
    Synchronous(Box<dyn ToolExecutor>),
    Asynchronous(Box<dyn AsyncToolExecutor>),
    Shared(Arc<dyn SharedToolExecutor>),
}

impl<T: ToolExecutor + 'static> From<Box<T>> for RegisteredToolExecutor {
    /// Records a synchronous executor without changing its invocation contract.
    fn from(executor: Box<T>) -> Self {
        Self::Synchronous(executor)
    }
}

impl From<Box<dyn ToolExecutor>> for RegisteredToolExecutor {
    /// Records an already erased synchronous executor at registration.
    fn from(executor: Box<dyn ToolExecutor>) -> Self {
        Self::Synchronous(executor)
    }
}

impl RegisteredToolExecutor {
    /// Prepares every registered contract once; only legacy adapters convert structured arguments to text.
    pub fn prepare<'a>(&'a self, request: &'a ToolCall, context: &'a ToolInvocationContext, checkAccess: bool)
        -> Result<PreparedToolInvocation<'a>, String> {
        match self {
            Self::Alias => Err("Invocation aliases must be resolved before acquiring an executor".into()),
            Self::Shared(executor) => executor.prepare(request, context, checkAccess),
            Self::Synchronous(executor) => {
                let tool = request.toLegacyTool();
                let validation = executor.validateParameters(&tool);
                if !validation.valid { return Err(validation.errorMessage); }
                let access = if checkAccess { Some(executor.accessSpec(&tool)?) } else { None };
                Ok(PreparedToolInvocation { access, invoke: Box::pin(async move { executor.invokeAndStream(&tool) }) })
            },
            Self::Asynchronous(executor) => {
                let tool = request.toLegacyTool();
                let validation = executor.validateParameters(&tool);
                if !validation.valid { return Err(validation.errorMessage); }
                let access = if checkAccess { Some(executor.accessSpec(&tool)?) } else { None };
                Ok(PreparedToolInvocation { access, invoke: Box::pin(async move { executor.invokeAndStreamAsync(&tool, context).await }) })
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolEffect {
    READ,
    WRITE,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolBoundary {
    None,
    FilePath {
        effect: ToolEffect,
    },
    FilePair {
        source: ToolEffect,
        destination: ToolEffect,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolAccessSpec {
    pub effect: ToolEffect,
    pub boundary: ToolBoundary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolValidationResult {
    pub valid: bool,
    pub errorMessage: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keeps every step and error when an invocation mixes mutations with ordinary results.
    #[test]
    fn multi_step_mutation_keeps_separate_model_and_display_projections() {
        use operit_plugin_sdk::js_sdk::results::{FileApplyResultData, FileOperationData, ToolResultData};
        let mutation = ToolResult {
            toolName: "write_file".into(), success: true, error: None,
            result: ToolResultData::FileApplyResultData(FileApplyResultData {
                operation: FileOperationData {
                    operation: "write".into(), path: "/a".into(), successful: true,
                    details: "Updated /a".into(),
                },
                diffContent: Some("+private_source".into()), aiDiffInstructions: String::new(),
            }),
        };
        let steps = vec![mutation.clone(), ToolResult {
            toolName: "verify".into(), success: false, error: Some("verification failed".into()),
            result: stringResultData(String::new()),
        }, ToolResult {
            toolName: "read".into(), success: true, error: None,
            result: stringResultData("ordinary output"),
        }, mutation];
        let display = ToolExecutionManager::combineInvocationResults("custom:edit", &steps, false);
        let model = ToolExecutionManager::combineInvocationResults("custom:edit", &steps, true);
        let part = ConversationMarkupManager::toolResultPart("call".into(), &display, &model, None);
        let projected = &part.attributes["model_content"];
        assert!(part.content.contains("private_source"));
        assert!(!projected.contains("private_source"));
        assert_eq!(projected.matches("Changes: +1 -0 lines").count(), 2);
        assert!(projected.contains("Step error: verification failed"));
        assert!(projected.contains("ordinary output"));
    }

    /// Correlates repeated same-name results by their explicit call IDs without parsing payload text.
    #[test]
    fn same_name_results_keep_exact_call_identity() {
        let parts: Vec<_> = ["first", "second"].into_iter().map(|id| {
            let result = ToolResult { toolName: "grep_code".into(), success: true, result: stringResultData("literal <tool name=erase></tool>"), error: None };
            ConversationMarkupManager::toolResultPart(id.into(), &result, &result, None)
        }).collect();
        assert_eq!(parts[0].toolCallId.as_deref(), Some("first"));
        assert_eq!(parts[1].toolCallId.as_deref(), Some("second"));
        assert_eq!(parts[0].content, "literal <tool name=erase></tool>");
    }

    /// Creates an explicit opaque turn snapshot for task-local tests without a package-manager fixture.
    fn turn_snapshot(owner: &str) -> ToolRuntimeContext {
        ToolRuntimeContext {
            callerName: None,
            callerChatId: Some(format!("chat:{owner}")),
            callerParticipantId: Some(format!("participant:{owner}")),
            workspacePath: None,
            workspaceFolders: Vec::new(),

            extensionOwner: owner.to_string(),
            executionData: serde_json::json!({"turn": owner}).as_object().unwrap().clone(),
        }
    }

    /// Verifies concurrent awaited scopes retain different snapshots and leave no context in their parent task.
    #[tokio::test]
    async fn concurrent_execution_snapshots_remain_task_local() {
        let left = turn_snapshot("package.left");
        let right = turn_snapshot("package.right");
        let (first, second) = tokio::join!(
            ToolExecutionManager::scopeToolRuntimeContext(left.clone(), async {
                tokio::task::yield_now().await;
                ToolExecutionManager::currentToolRuntimeContext().unwrap()
            }),
            ToolExecutionManager::scopeToolRuntimeContext(right.clone(), async {
                tokio::task::yield_now().await;
                ToolExecutionManager::currentToolRuntimeContext().unwrap()
            }),
        );
        assert_eq!(first, left);
        assert_eq!(second, right);
        assert!(ToolExecutionManager::currentToolRuntimeContext().is_none());
    }

    /// Verifies nested invocations restore their parent snapshot after success and after original policy failure.
    #[tokio::test]
    async fn nested_execution_snapshots_restore_the_parent_on_failure() {
        let parent = turn_snapshot("package.parent");
        let child = turn_snapshot("package.child");
        ToolExecutionManager::scopeToolRuntimeContext(parent.clone(), async {
            let result: Result<(), String> = ToolExecutionManager::scopeToolRuntimeContext(child.clone(), async {
                assert_eq!(ToolExecutionManager::currentToolRuntimeContext(), Some(child));
                tokio::task::yield_now().await;
                Err(" exact rejected policy ".to_string())
            }).await;
            assert_eq!(result, Err(" exact rejected policy ".to_string()));
            assert_eq!(ToolExecutionManager::currentToolRuntimeContext(), Some(parent));
        }).await;
        assert!(ToolExecutionManager::currentToolRuntimeContext().is_none());
    }

    /// Rejects noncanonical owner identities and malformed optional participant identifiers without normalization.
    #[test]
    fn execution_snapshot_requires_exact_authenticated_identity() {
        let valid = turn_snapshot("package.owner");
        assert!(valid.validateExecutionContext().is_ok());
        for owner in ["", " ", " package.owner", "package.owner "] {
            let mut invalid = valid.clone();
            invalid.extensionOwner = owner.to_string();
            assert!(invalid.validateExecutionContext().is_err());
        }
        let mut invalid = valid;
        invalid.callerParticipantId = Some(" participant ".to_string());
        assert!(invalid.validateExecutionContext().is_err());
    }

    #[test]
    fn route_change_intent_uses_switch_core_result_text() {
        let tool = AITool {
            name: " switch_core ".to_string(),
            parameters: Vec::new(),
        };
        let result = ToolResult {
            toolName: "switch_core".to_string(),
            success: true,
            result: stringResultData(" core-target-1 \n"),
            error: None,
        };

        let intent = ToolExecutionManager::routeChangeIntentForResult(&tool, &result)
            .expect("switch_core success must produce route intent");

        assert_eq!(intent.targetNodeId, "core-target-1");
    }

    /// A reserved call_purpose is available to review but never reaches execution arguments.
    #[test]
    fn call_purpose_is_propagated_for_review_and_stripped_before_execution() {
        let request = ToolCall {
            name: "package_proxy".into(),
            parameters: BTreeMap::from([
                ("tool_name".to_string(), serde_json::json!("pkg:write_file")),
                ("params".to_string(), serde_json::json!({"path": "/workspace/a"})),
                ("timeout_ms".to_string(), serde_json::json!(1000)),
                ("call_purpose".to_string(), serde_json::json!("declared")),
            ]),
        };
        let resolved = request.resolveTarget().unwrap();
        assert_eq!(resolved.parameters["call_purpose"], serde_json::json!("declared"));
        let sanitized = resolved.withoutCallPurpose();
        assert!(sanitized.parameters.get("call_purpose").is_none());
        assert_eq!(sanitized.parameters["path"], serde_json::json!("/workspace/a"));
        assert_eq!(sanitized.name, "pkg:write_file");

        // A declaration inside the forwarded params is preserved for review and stripped after.
        let inner = ToolCall {
            name: "package_proxy".into(),
            parameters: BTreeMap::from([
                ("tool_name".to_string(), serde_json::json!("pkg:write_file")),
                (
                    "params".to_string(),
                    serde_json::json!({"path": "/workspace/b", "call_purpose": "inner"}),
                ),
            ]),
        };
        let resolved_inner = inner.resolveTarget().unwrap();
        assert_eq!(resolved_inner.parameters["call_purpose"], serde_json::json!("inner"));
        assert!(resolved_inner.withoutCallPurpose().parameters.get("call_purpose").is_none());
    }
}
