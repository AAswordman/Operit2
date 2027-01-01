//! Covers ToolPkg provider response streaming, tool-call assembly, and cancellation.

#![allow(non_snake_case, dead_code)]

use operit_model::FunctionType::FunctionType;
use operit_model::MessagePart::MessagePartKind;
use operit_model::MessagePartCodec::MessagePartCodec;
use operit_model::ModelConfigData::{
    ApiProviderType, ModelCapabilities, ModelRequestSpec, ProviderProfile, ResolvedModelConfig,
};
use operit_providers::chat::llmprovider::AIService::{AIService, AiServiceError};
use operit_providers::chat::llmprovider::ApiKeyProvider::ApiKeyOutcome;
use operit_providers::chat::llmprovider::ToolPkgJsAiProviderService::ToolPkgJsAiProviderService;
use operit_providers::runtime_support::ProviderRuntimeSupportFuture;
use operit_providers::runtime_support::{
    ChatConfigurationRequest, ChatConfigurationResult, ProviderFunctionModelBinding,
    ProviderMessageTiming, ProviderPackageInfo, ProviderRuntimeContext, ProviderRuntimeSupport,
    ProviderToolPkgAiProviderRegistration,
};
use operit_providers::{chat, runtime_support};
use operit_tools::ToolExecutionManager::{ToolExecutionManager, ToolParameter};
use operit_util::stream::RevisableTextStream::ResponseStreamItem;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[path = "../../tests/ProviderMediaTestSupport.rs"]
mod fixtures;
#[path = "../../tests/ImmediateResponseScheduler.rs"]
mod scheduler;
use fixtures::send_request;

#[derive(Clone)]
enum HookBehavior {
    StreamThenHang,
    CompleteText(String),
    Fatal(String),
    Respond {
        intermediate: Vec<Value>,
        result: Value,
    },
}

/// Runtime support with a controllable plugin generation hook.
struct HookSupport {
    started: Arc<AtomicBool>,
    behavior: Mutex<HookBehavior>,
}

impl HookSupport {
    /// Creates a controllable plugin hook fixture.
    fn new(behavior: HookBehavior) -> Arc<Self> {
        Arc::new(Self {
            started: Arc::new(AtomicBool::new(false)),
            behavior: Mutex::new(behavior),
        })
    }

    /// Waits until the hook has emitted its first result.
    async fn wait_started(&self) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !self.started.load(Ordering::SeqCst) {
            assert!(Instant::now() < deadline, "package hook must start executing");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

impl ProviderRuntimeSupport for HookSupport {
    fn updateTokensForProviderModel<'a>(
        &'a self,
        _providerModel: &'a str,
        _inputTokens: i64,
        _outputTokens: i64,
        _cachedInputTokens: i64,
    ) -> ProviderRuntimeSupportFuture<'a, Result<(), String>> {
        Box::pin(async move {
            Ok(())
        })
    }

    fn disableUserPreferenceDescription(&self) -> Result<bool, String> {
        Ok(false)
    }

    fn defaultTtsConfigId(&self) -> Result<String, String> {
        Err("cancel fixture does not resolve speech configuration".to_string())
    }

    fn resolveChatConfiguration(
        &self,
        _request: ChatConfigurationRequest,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<ChatConfigurationResult, String>> + Send + '_>,
    > {
        Box::pin(async { Err("cancel fixture does not invoke chat plugins".to_string()) })
    }

    fn aiVisibleSkillPackages(&self) -> ProviderRuntimeSupportFuture<'_, Result<Vec<ProviderPackageInfo>, String>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn modelBindingForFunction(
        &self,
        _functionType: FunctionType,
    ) -> ProviderRuntimeSupportFuture<'_, Result<ProviderFunctionModelBinding, String>> {
        Box::pin(async move {
            Err("cancel fixture does not expose model bindings".to_string())
        })
    }

    /// Rejects model lookup because this fixture invokes a provider directly.
    fn modelBindingForChat<'a>(
        &'a self,
        _chatId: Option<&'a str>,
        _functionType: FunctionType,
    ) -> ProviderRuntimeSupportFuture<'a, Result<ProviderFunctionModelBinding, String>> {
        Box::pin(async move {
            Err("cancel fixture does not expose chat model bindings".to_string())
        })
    }

    fn resolvedModelConfig<'a>(
        &'a self,
        _providerId: &'a str,
        _modelId: &'a str,
    ) -> ProviderRuntimeSupportFuture<'a, Result<ResolvedModelConfig, String>> {
        Box::pin(async move {
            Err("cancel fixture does not expose model configuration".to_string())
        })
    }

    fn modelCapabilitiesForFunction(
        &self,
        _functionType: FunctionType,
    ) -> ProviderRuntimeSupportFuture<'_, Result<Option<ModelCapabilities>, String>> {
        Box::pin(async move {
            Ok(None)
        })
    }

    fn providerProfile<'a>(&'a self, _providerId: &'a str) -> ProviderRuntimeSupportFuture<'a, Result<ProviderProfile, String>> {
        Box::pin(async move {
            Err("cancel fixture does not expose provider profiles".to_string())
        })
    }

    fn reserveProviderApiKey<'a>(&'a self, _providerId: &'a str) -> ProviderRuntimeSupportFuture<'a, Result<String, String>> {
        Box::pin(async move {
            Err("cancel fixture does not expose API key pools".to_string())
        })
    }

    fn reportProviderApiKey<'a>(
        &'a self,
        _: &'a str,
        _: &'a str,
        _: i64,
        _: ApiKeyOutcome,
    ) -> ProviderRuntimeSupportFuture<'a, Result<(), String>> {
        Box::pin(async move {
            Err("cancel fixture does not expose API key pools".to_string())
        })
    }

    fn toolPkgProviderCredential(
        &self,
        _providerTypeId: &str,
        _providerId: &str,
        _endpoint: &str,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Option<String>, String>> + Send + '_>,
    > {
        Box::pin(async { Ok(None) })
    }

    fn toolPkgProviderAuthContext(
        &self,
        _providerTypeId: &str,
        _providerId: &str,
        _endpoint: &str,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<
                    Output = Result<
                        Option<crate::runtime_support::ProviderToolPkgAuthContext>,
                        String,
                    >,
            > + Send
            + '_,
        >,
    > {
        Box::pin(async { Ok(None) })
    }

    fn hasToolPkgAiProvider(&self, _providerId: &str) -> bool {
        true
    }

    fn toolPkgAiProvider(
        &self,
        _providerId: &str,
    ) -> Option<ProviderToolPkgAiProviderRegistration> {
        Some(registration())
    }

    fn runToolPkgAiProviderHook(
        &self,
        _containerPackageName: &str,
        _functionName: &str,
        _functionSource: Option<&str>,
        _event: &str,
        _tag: Option<String>,
        _sourceKey: Option<String>,
        _eventPayload: Value,
        _runtimeContextKey: Option<String>,
        _executionKind: Option<String>,
        onIntermediateResult: Option<Arc<dyn Fn(String) + Send + Sync>>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Option<String>, String>> + Send>>
    {
        let behavior = self.behavior.lock().unwrap().clone();
        let started = self.started.clone();
        Box::pin(async move {
            match behavior {
                HookBehavior::StreamThenHang => {
                    if let Some(callback) = onIntermediateResult {
                        callback(r#"{"chunk":"hello"}"#.to_string());
                    }
                    started.store(true, Ordering::SeqCst);
                    std::future::pending::<()>().await;
                    Ok(None)
                }
                HookBehavior::CompleteText(text) => {
                    started.store(true, Ordering::SeqCst);
                    Ok(Some(json!({"success": true, "text": text}).to_string()))
                }
                HookBehavior::Fatal(message) => {
                    started.store(true, Ordering::SeqCst);
                    Ok(Some(json!({"success": false, "error": message}).to_string()))
                }
                HookBehavior::Respond { intermediate, result } => {
                    let callback = onIntermediateResult
                        .expect("sendMessage must consume intermediate results");
                    for event in intermediate {
                        callback(event.to_string());
                    }
                    started.store(true, Ordering::SeqCst);
                    Ok(Some(result.to_string()))
                }
            }
        })
    }

    fn decodeToolPkgHookResult(&self, raw: Option<String>) -> Option<Value> {
        raw.and_then(|raw| serde_json::from_str(&raw).ok())
    }

    fn messageTimingNow(&self) -> ProviderMessageTiming {
        ProviderMessageTiming { startedAtMs: 0 }
    }

    fn logMessageTiming(
        &self,
        _stage: &str,
        _startTimeMs: ProviderMessageTiming,
        _details: Option<String>,
    ) {
    }
}

fn registration() -> ProviderToolPkgAiProviderRegistration {
    ProviderToolPkgAiProviderRegistration {
        containerPackageName: "com.example.provider".to_string(),
        containerVersion: "1.0.0".to_string(),
        providerId: "example".to_string(),
        displayName: "Example".to_string(),
        description: "Example plugin provider".to_string(),
        listModelsFunctionName: "listModels".to_string(),
        listModelsFunctionSource: None,
        sendMessageFunctionName: "sendMessage".to_string(),
        sendMessageFunctionSource: None,
        testConnectionFunctionName: "testConnection".to_string(),
        testConnectionFunctionSource: None,
        calculateInputTokensFunctionName: "calculateInputTokens".to_string(),
        calculateInputTokensFunctionSource: None,
        usageFunctionName: None,
        usageFunctionSource: None,
        checkinFunctionName: None,
        checkinFunctionSource: None,
    }
}

fn config() -> ResolvedModelConfig {
    ResolvedModelConfig {
        providerId: "example".into(),
        providerName: "Example".into(),
        modelId: "example-model".into(),
        apiKey: "test-key".into(),
        apiEndpoint: "https://example.test/v1/chat/completions".into(),
        apiProviderType: ApiProviderType::OPENAI,
        apiProviderTypeId: "OPENAI".into(),
        useMultipleApiKeys: false,
        apiKeyPool: Vec::new(),
        currentKeyIndex: 0,
        keyRotationMode: "ROUND_ROBIN".into(),
        httpOptions: Default::default(),
        customHeaders: "{}".into(),
        requestLimitPerMinute: 0,
        maxConcurrentRequests: 0,
        pricing: None,
        context: Default::default(),
        capabilities: Default::default(),
        builtinTools: Vec::new(),
        request: ModelRequestSpec {
            supportsStructuredTools: true,
            ..ModelRequestSpec::default()
        },
        parameters: Vec::new(),
        thinking: Default::default(),
        thinkingLevel: None,
        summary: Default::default(),
        localRuntime: Default::default(),
        priceRate: None,
        rateWindows: Vec::new(),
        pricingFromOverride: false,
    }
}

fn service(support: Arc<HookSupport>, tool_call: bool) -> ToolPkgJsAiProviderService {
    let mut config = config();
    config.capabilities.toolCall = tool_call;
    ToolPkgJsAiProviderService::new(
        config,
        registration(),
        ProviderRuntimeContext::new(support),
        "test-key".into(),
    )
}

/// Collects the canonical semantic response while preserving terminal failure inspection.
async fn collect_parts(stream: &mut Box<dyn operit_model::AiResponseStream::AiResponseStream>) -> Vec<operit_model::MessagePart::MessagePart> {
    let mut state = operit_model::AiResponseStream::AiResponseState::default();
    tokio::time::timeout(Duration::from_secs(5), stream.collect(&mut |event| state.apply(&event).unwrap())).await.expect("plugin response stream must close");
    state.parts().to_vec()
}

/// Projects literal text for the cancellation cases that do not invoke tools.
async fn collect_chunks(stream: &mut Box<dyn operit_model::AiResponseStream::AiResponseStream>) -> Vec<String> {
    collect_parts(stream).await.into_iter().filter(|part| part.kind == MessagePartKind::Markdown && !part.content.is_empty()).map(|part| part.content).collect()
}

/// Cancelling an in-flight plugin request must close the stream instead of hanging until the hook finishes.
#[tokio::test]
async fn cancel_streaming_closes_inflight_plugin_stream() {
    scheduler::install();
    let support = HookSupport::new(HookBehavior::StreamThenHang);
    let mut provider = service(support.clone(), false);

    let mut stream = provider
        .send_message(send_request(Vec::new()))
        .await
        .expect("send_message must return a stream while the hook is still running");
    support.wait_started().await;

    provider.cancel_streaming();
    *support.behavior.lock().unwrap() = HookBehavior::CompleteText("next answer".into());
    let mut next = provider.send_message(send_request(Vec::new())).await.unwrap();
    let chunks = collect_chunks(&mut stream).await;

    assert!(chunks.contains(&"hello".to_string()));
    assert_eq!(stream.terminal_failure(), Some(AiServiceError::RequestCancelled.to_string()));
    assert_eq!(collect_chunks(&mut next).await, vec!["next answer"]);
    assert!(next.terminal_failure().is_none());
}

/// A hook that completes without intermediate chunks must still publish its final text.
#[tokio::test]
async fn completed_hook_publishes_final_text() {
    scheduler::install();
    let support = HookSupport::new(HookBehavior::CompleteText("final answer".to_string()));
    let mut provider = service(support.clone(), false);

    let mut stream = provider
        .send_message(send_request(Vec::new()))
        .await
        .expect("send_message must return a stream");
    let chunks = collect_chunks(&mut stream).await;

    assert_eq!(chunks, vec!["final answer".to_string()]);
    assert!(stream.terminal_failure().is_none());
}

/// A fatal hook failure must surface through the stream terminal failure once the hook runs in background.
#[tokio::test]
async fn fatal_hook_failure_surfaces_as_terminal_failure() {
    scheduler::install();
    let support = HookSupport::new(HookBehavior::Fatal("boom".to_string()));
    let mut provider = service(support.clone(), false);

    let mut stream = provider
        .send_message(send_request(Vec::new()))
        .await
        .expect("send_message must return a stream");
    let _chunks = collect_chunks(&mut stream).await;

    assert_eq!(
        stream.terminal_failure(),
        Some(AiServiceError::RequestFailed("boom".to_string()).to_string())
    );
}

#[tokio::test]
async fn interleaved_tool_calls_keep_their_own_arguments_and_leave_no_markdown_tags() {
    scheduler::install();
    let support = HookSupport::new(HookBehavior::Respond {
        intermediate: vec![
            json!({"chunk": "Preparing. "}),
            json!({"toolCall": {"index": 1, "id": "call-time", "function": {
                "name": "package_proxy", "arguments": r#"{"tool_name":"time:format_time","params":"#
            }}}),
            json!({"toolCall": {"index": 0, "id": "call-file", "function": {
                "name": "read_file", "arguments": r#"{"path":"note"#
            }}}),
            json!({"toolCall": {"index": 1, "argumentsDelta": r#"{"time_zone":"UTC"}}"#}}),
            json!({"toolCall": {"index": 0, "function": {"arguments": r#".md"}"#}}}),
            json!({"toolCallsDone": true}),
            json!({"chunk": "Reading the file and checking the time."}),
        ],
        result: json!({
            "text": "Preparing. Reading the file and checking the time.",
            "toolCalls": [{"index": 0, "id": "call-file", "function": {
                "name": "read_file", "arguments": r#"{"path":"note.md"}"#
            }}],
        }),
    });
    let mut provider = service(support, true);
    let mut request = send_request(Vec::new());
    request.stream = true;
    let mut stream = provider.send_message(request).await.unwrap();
    let saved_parts = collect_parts(&mut stream).await;
    let response = MessagePartCodec::visibleText(&saved_parts);
    assert_eq!(stream.terminal_failure(), None);
    let calls = ToolExecutionManager::invocationsFromParts(&saved_parts).unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(response.trim_end(), "Preparing. Reading the file and checking the time.");
    assert_eq!(calls[0].tool.name, "read_file");
    assert_eq!(
        calls[0].tool.parameters,
        [ToolParameter {
            name: "path".into(),
            value: "note.md".into(),
        }],
    );
    assert_eq!(calls[1].tool.name, "package_proxy");
    let proxy_parameters = calls[1]
        .tool
        .parameters
        .iter()
        .map(|parameter| (parameter.name.as_str(), parameter.value.as_str()))
        .collect::<std::collections::BTreeMap<_, _>>();
    assert_eq!(
        proxy_parameters,
        std::collections::BTreeMap::from([
            ("tool_name", "time:format_time"),
            ("params", r#"{"time_zone":"UTC"}"#),
        ]),
    );

    assert_eq!(
        saved_parts
            .iter()
            .filter(|part| part.kind == MessagePartKind::ToolCall)
            .count(),
        2,
    );
    assert_eq!(
        MessagePartCodec::visibleText(&saved_parts).trim(),
        "Preparing. Reading the file and checking the time.",
    );
}

#[tokio::test]
async fn final_only_tool_calls_without_indexes_use_their_array_order() {
    scheduler::install();
    let path = "a<>&\"'.md";
    let support = HookSupport::new(HookBehavior::Respond {
        intermediate: Vec::new(),
        result: json!({"text": "Reading two files.", "toolCalls": [
            {"id": "first", "function": {"name": "read_file", "arguments": json!({"path": path}).to_string()}},
            {"id": "second", "function": {"name": "read_file", "arguments": r#"{"path":"second.md"}"#}},
        ]}),
    });
    let mut provider = service(support, true);
    let mut stream = provider.send_message(send_request(Vec::new())).await.unwrap();
    let saved_parts = collect_parts(&mut stream).await;
    let response = MessagePartCodec::visibleText(&saved_parts);
    assert_eq!(stream.terminal_failure(), None);
    let calls = ToolExecutionManager::invocationsFromParts(&saved_parts).unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(response.trim_end(), "Reading two files.");
    assert_eq!(calls[0].tool.parameters[0].value, path);
    assert_eq!(calls[1].tool.parameters[0].value, "second.md");
}

#[tokio::test]
async fn malformed_tool_arguments_do_not_emit_a_partial_batch() {
    scheduler::install();
    let support = HookSupport::new(HookBehavior::Respond {
        intermediate: vec![
            json!({"chunk": "Checking files."}),
            json!({"toolCalls": [{"index": 0, "function": {"name": "list_core_nodes", "arguments": "{}"}}]}),
            json!({"toolCallDone": true, "toolCall": {
                "index": 1, "function": {"name": "read_file", "arguments": r#"{"path":"unfinished"#}
            }}),
        ],
        result: json!({"text": "Checking files."}),
    });
    let mut provider = service(support, true);
    let mut stream = provider.send_message(send_request(Vec::new())).await.unwrap();
    assert_eq!(collect_chunks(&mut stream).await, vec!["Checking files."]);
    assert!(stream.terminal_failure().unwrap().starts_with("request failed: Plugin returned invalid tool arguments:"));
}

/// Dropping a subscriber must not let another plugin generation bypass the model budget.
#[tokio::test]
async fn dropped_observer_keeps_plugin_concurrency_slot_until_cancelled() {
    use operit_providers::chat::llmprovider::{
        RateLimitedAIService::RateLimitedAIService,
        RequestConcurrencyRegistry::RequestSemaphore,
    };
    scheduler::install();
    let first_support = HookSupport::new(HookBehavior::StreamThenHang);
    let second_support = HookSupport::new(HookBehavior::CompleteText("next answer".into()));
    let budget = Arc::new(RequestSemaphore::new(1));
    let mut first = RateLimitedAIService::new(
        Box::new(service(first_support.clone(), false)),
        None,
        Some(budget.clone()),
    );
    let mut second = RateLimitedAIService::new(
        Box::new(service(second_support.clone(), false)),
        None,
        Some(budget),
    );

    let response = first.send_message(send_request(Vec::new())).await.unwrap();
    first_support.wait_started().await;
    drop(response);
    let mut waiting = second.send_message(send_request(Vec::new()));
    assert!(futures_util::poll!(&mut waiting).is_pending());
    assert!(!second_support.started.load(Ordering::SeqCst));

    first.cancel_streaming();
    let mut response = tokio::time::timeout(Duration::from_secs(5), waiting)
        .await
        .expect("plugin cancellation must release its request slot")
        .unwrap();
    assert_eq!(collect_chunks(&mut response).await, vec!["next answer"]);
    assert!(response.terminal_failure().is_none());
}
