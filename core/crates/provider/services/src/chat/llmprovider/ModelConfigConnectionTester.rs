use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::chat::enhance::MultiServiceManager::MultiServiceManager;
use crate::chat::llmprovider::AIService::{collect_response_text, AIService, SendMessageRequest};
use crate::chat::llmprovider::StructuredToolCallBridge::StructuredToolCallBridge;
use crate::chat::llmprovider::ThinkingDialect::RequestThinking;
use crate::runtime_support::ProviderRuntimeContext;
use operit_model::ModelConfigData::{ApiProviderType, ModelCapabilities, ResolvedModelConfig};
use operit_model::ModelParameter::{ModelParameter, ParameterCategory, ParameterValueType};
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_model::ToolPrompt::{ToolParameterSchema, ToolPrompt};
use operit_model::AiResponseStream::AiResponseStream;
use operit_util::ChatMarkupRegex::ChatMarkupRegex;
use operit_util::ImagePoolManager::ImagePoolManager;
use operit_util::MediaLinkBuilder::MediaLinkBuilder;
use operit_util::MediaPoolManager::MediaPoolManager;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ModelConnectionTestType {
    CHAT,
    TOOL_CALL,
    IMAGE,
    AUDIO,
    VIDEO,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelConnectionTestItem {
    pub r#type: ModelConnectionTestType,
    pub success: bool,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelConnectionTestReport {
    pub providerId: String,
    pub modelId: String,
    pub providerName: String,
    pub providerType: String,
    pub success: bool,
    pub items: Vec<ModelConnectionTestItem>,
}

pub struct ModelConfigConnectionTester;

impl ModelConfigConnectionTester {
    const TEST_OUTPUT_TOKEN_LIMIT: i64 = 1024;

    /// Connection probes have their own output budget. Keep the configured
    /// sampling parameters, but send exactly one protocol-appropriate token limit.
    fn testParameters(
        providerType: &ApiProviderType,
        parameters: Vec<ModelParameter<Value>>,
    ) -> Vec<ModelParameter<Value>> {
        let apiName = match providerType {
            ApiProviderType::OPENAI => "max_completion_tokens",
            ApiProviderType::OPENAI_RESPONSES
            | ApiProviderType::OPENAI_RESPONSES_GENERIC
            | ApiProviderType::OPENAI_CODEX => "max_output_tokens",
            _ => "max_tokens",
        };
        let mut parameters = parameters
            .into_iter()
            .filter(|parameter| {
                !matches!(
                    parameter.apiName.as_str(),
                    "max_tokens" | "max_completion_tokens" | "max_output_tokens" | "maxOutputTokens"
                )
            })
            .collect::<Vec<_>>();
        let mut limit = ModelParameter::new(
            "connection_test_output_limit".to_string(),
            "Connection test output limit".to_string(),
            apiName.to_string(),
            json!(Self::TEST_OUTPUT_TOKEN_LIMIT),
            json!(Self::TEST_OUTPUT_TOKEN_LIMIT),
            true,
            ParameterValueType::INT,
        );
        limit.category = ParameterCategory::GENERATION;
        parameters.push(limit);
        parameters
    }

    /// Runs model connection checks with the response mode selected by the application.
    pub async fn run(
        providerId: &str,
        modelId: &str,
        runtimeContext: ProviderRuntimeContext,
        stream: bool,
    ) -> Result<ModelConnectionTestReport, String> {
        let config =
            runtimeContext
                .support()
                .resolvedModelConfig(providerId, modelId)?;
        let mut items = Vec::new();

        let mut serviceManager = MultiServiceManager::new(runtimeContext);
        let bundleResult = serviceManager
            .createTransientServiceBundleForModel(providerId.to_string(), modelId.to_string());
        let (configForTest, parameters, serviceHandle) = match bundleResult {
            Ok(bundle) => bundle,
            Err(error) => {
                items.push(ModelConnectionTestItem {
                    r#type: ModelConnectionTestType::CHAT,
                    success: false,
                    error: Some(error.to_string()),
                });
                return Ok(Self::report(config, items));
            }
        };
        let protocol = Self::testProtocol(&configForTest)?;
        let parameters = Self::testParameters(&protocol, parameters);
        let thinking = RequestThinking::for_model(&configForTest.thinking, configForTest.thinkingLevel, true);
        let items = Self::testService(serviceHandle, &configForTest.capabilities, thinking, parameters, stream).await;

        Ok(Self::report(configForTest, items))
    }

    /// Tests one explicit credential using the provider's actual chat request implementation.
    pub async fn testApiKey(config: ResolvedModelConfig, context: ProviderRuntimeContext) -> Result<(), String> {
        let protocol = Self::testProtocol(&config)?;
        let parameters = Self::testParameters(&protocol, config.parameters.clone());
        let thinking = RequestThinking::for_model(&config.thinking, config.thinkingLevel, true);
        let mut service = MultiServiceManager::new(context).createServiceForConfig(config).map_err(|error| error.to_string())?;
        let result = Self::executeTestRequest(&mut service, SendMessageRequest {
            chat_history: vec![PromptTurn::new(PromptTurnKind::USER, "Hi")],
            model_parameters: parameters, thinking, stream: false,
            available_tools: Vec::new(), preserve_think_in_history: false, enable_retry: false,
            on_non_fatal_error: None, on_tool_invocation: None,
        }).await;
        service.release();
        result
    }

    /// Uses the configured gateway protocol for connection-test output parameters.
    fn testProtocol(config: &ResolvedModelConfig) -> Result<ApiProviderType, String> {
        match config.apiProviderType {
            ApiProviderType::LOCAL_GATEWAY => super::LocalGatewayTransport::protocol(&config.apiEndpoint),
            _ => Ok(config.apiProviderType.clone()),
        }
    }

    /// Runs every supported probe with the same user-selected response mode.
    async fn testService(
        mut service: Box<dyn AIService>,
        capabilities: &ModelCapabilities,
        thinking: RequestThinking,
        parameters: Vec<ModelParameter<Value>>,
        stream: bool,
    ) -> Vec<ModelConnectionTestItem> {
        let mut items = Vec::new();
        {
            Self::runCase(&mut items, ModelConnectionTestType::CHAT, || async {
                Self::executeTestRequest(
                    &mut service,
                    SendMessageRequest {
                        chat_history: vec![PromptTurn::new(PromptTurnKind::USER, "Hi")],
                        model_parameters: parameters.clone(),
                        thinking: thinking.clone(),
                        stream,
                        available_tools: Vec::new(),
                        preserve_think_in_history: false,
                        enable_retry: false,
                        on_non_fatal_error: None,
                        on_tool_invocation: None,
                    },
                )
                .await
            })
            .await;

            if capabilities.toolCall {
                Self::runCase(&mut items, ModelConnectionTestType::TOOL_CALL, || async {
                    Self::testToolCall(&mut service, &parameters, &thinking, stream).await
                })
                .await;
            }

            if capabilities.directImage {
                Self::runCase(&mut items, ModelConnectionTestType::IMAGE, || async {
                    let imageId = ImagePoolManager::add_image_bytes(
                        include_bytes!("../../../assets/test/1.jpg"),
                        Some("image/jpeg"),
                        None,
                    );
                    if imageId == "error" {
                        return Err("Failed to create test image".to_string());
                    }
                    let prompt = format!(
                        "{}\n\nPlease analyze this image briefly.",
                        MediaLinkBuilder::image(&imageId)
                    );
                    let result = Self::executeTestRequest(
                        &mut service,
                        SendMessageRequest {
                            chat_history: vec![PromptTurn::new(PromptTurnKind::USER, prompt)],
                            model_parameters: parameters.clone(),
                            thinking: thinking.clone(),
                            stream,
                            available_tools: Vec::new(),
                            preserve_think_in_history: false,
                            enable_retry: false,
                            on_non_fatal_error: None,
                            on_tool_invocation: None,
                        },
                    )
                    .await;
                    ImagePoolManager::remove_image(&imageId);
                    result
                })
                .await;
            }

            if capabilities.directAudio {
                Self::runCase(&mut items, ModelConnectionTestType::AUDIO, || async {
                    let audioId = MediaPoolManager::add_media_bytes(
                        include_bytes!("../../../assets/test/1.mp3"),
                        "audio/mpeg",
                    );
                    if audioId == "error" {
                        return Err("Failed to create test audio".to_string());
                    }
                    let prompt = format!(
                        "{}\n\nPlease analyze this audio briefly.",
                        MediaLinkBuilder::audio(&audioId)
                    );
                    let result = Self::executeTestRequest(
                        &mut service,
                        SendMessageRequest {
                            chat_history: vec![PromptTurn::new(PromptTurnKind::USER, prompt)],
                            model_parameters: parameters.clone(),
                            thinking: thinking.clone(),
                            stream,
                            available_tools: Vec::new(),
                            preserve_think_in_history: false,
                            enable_retry: false,
                            on_non_fatal_error: None,
                            on_tool_invocation: None,
                        },
                    )
                    .await;
                    MediaPoolManager::remove_media(&audioId);
                    result
                })
                .await;
            }

            if capabilities.directVideo {
                Self::runCase(&mut items, ModelConnectionTestType::VIDEO, || async {
                    let videoId = MediaPoolManager::add_media_bytes(
                        include_bytes!("../../../assets/test/1.mp4"),
                        "video/mp4",
                    );
                    if videoId == "error" {
                        return Err("Failed to create test video".to_string());
                    }
                    let prompt = format!(
                        "{}\n\nPlease analyze this video briefly.",
                        MediaLinkBuilder::video(&videoId)
                    );
                    let result = Self::executeTestRequest(
                        &mut service,
                        SendMessageRequest {
                            chat_history: vec![PromptTurn::new(PromptTurnKind::USER, prompt)],
                            model_parameters: parameters.clone(),
                            thinking: thinking.clone(),
                            stream,
                            available_tools: Vec::new(),
                            preserve_think_in_history: false,
                            enable_retry: false,
                            on_non_fatal_error: None,
                            on_tool_invocation: None,
                        },
                    )
                    .await;
                    MediaPoolManager::remove_media(&videoId);
                    result
                })
                .await;
            }

            service.cancel_streaming();
            service.release();
        }

        items
    }

    /// Tests a real tool round trip while retaining the provider's complete signed response.
    async fn testToolCall(
        service: &mut Box<dyn AIService>,
        parameters: &[ModelParameter<Value>],
        thinking: &RequestThinking,
        stream: bool,
    ) -> Result<(), String> {
        let mut history = vec![
            PromptTurn::new(PromptTurnKind::SYSTEM, "You are a helpful assistant."),
            PromptTurn::new(
                PromptTurnKind::USER,
                "Call the echo tool exactly once with the text \"ping\". After receiving its result, reply briefly without calling any more tools.",
            ),
        ];
        let response = Self::collectTestResponse(
            service,
            SendMessageRequest {
                chat_history: history.clone(),
                model_parameters: parameters.to_vec(),
                thinking: thinking.clone(),
                stream,
                available_tools: vec![Self::echoToolPrompt()],
                preserve_think_in_history: false,
                enable_retry: false,
                on_non_fatal_error: None,
                on_tool_invocation: None,
            },
        )
        .await?;
        let calls: Vec<_> = response.iter().filter(|part| part.kind == operit_model::MessagePart::MessagePartKind::ToolCall).collect();
        if calls.len() != 1 || calls[0].toolName.as_deref() != Some("echo") || calls[0].arguments.as_ref().and_then(|arguments| arguments.string("text")) != Some("ping") || calls[0].incomplete {
            return Err("Tool call test failed: expected exactly one completed echo call with text ping.".into());
        }
        let callId = calls[0].toolCallId.clone().ok_or("Tool call test returned no call ID")?;
        history.push(PromptTurn::from_parts(PromptTurnKind::ASSISTANT, response));
        history.push(PromptTurn::from_parts(PromptTurnKind::TOOL_RESULT, vec![operit_model::MessagePart::MessagePart::toolResult(
            "echo-result".into(), 0, Some(callId), "echo".into(), "success".into(), "ping".into(),
        )]));
        Self::executeTestRequest(
            service,
            SendMessageRequest {
                chat_history: history,
                model_parameters: parameters.to_vec(),
                thinking: thinking.clone(),
                stream,
                available_tools: vec![Self::echoToolPrompt()],
                preserve_think_in_history: false,
                enable_retry: false,
                on_non_fatal_error: None,
                on_tool_invocation: None,
            },
        )
        .await
    }

    /// Executes a connection probe and rejects both request and stream completion failures.
    async fn executeTestRequest(
        service: &mut Box<dyn AIService>,
        request: SendMessageRequest,
    ) -> Result<(), String> {
        Self::collectTestResponse(service, request).await.map(|_| ())
    }

    /// Collects a complete probe response, including provider metadata needed for replay.
    async fn collectTestResponse(
        service: &mut Box<dyn AIService>,
        mut request: SendMessageRequest,
    ) -> Result<Vec<operit_model::MessagePart::MessagePart>, String> {
        let stream_error: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let error_sink = stream_error.clone();
        request.on_non_fatal_error = Some(Arc::new(move |error| {
            let mut guard = error_sink.lock().unwrap();
            if guard.is_none() {
                *guard = Some(error);
            }
        }));
        let stream = service
            .send_message(request)
            .await
            .map_err(|error| error.to_string())?;
        let response = Self::verifyTestResponse(stream).await?;
        if let Some(error) = stream_error.lock().unwrap().take() {
            return Err(error);
        }
        Ok(response)
    }

    /// Consumes the complete response before accepting its authoritative terminal state.
    async fn verifyTestResponse(stream: Box<dyn AiResponseStream>) -> Result<Vec<operit_model::MessagePart::MessagePart>, String> {
        operit_model::AiResponseStream::collect_response_parts(stream).await
    }

    async fn runCase<F, Fut>(
        items: &mut Vec<ModelConnectionTestItem>,
        r#type: ModelConnectionTestType,
        block: F,
    ) where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<(), String>>,
    {
        match block().await {
            Ok(()) => items.push(ModelConnectionTestItem {
                r#type,
                success: true,
                error: None,
            }),
            Err(error) => items.push(ModelConnectionTestItem {
                r#type,
                success: false,
                error: Some(error),
            }),
        }
    }

    fn report(
        config: ResolvedModelConfig,
        items: Vec<ModelConnectionTestItem>,
    ) -> ModelConnectionTestReport {
        ModelConnectionTestReport {
            providerId: config.providerId,
            modelId: config.modelId,
            providerName: config.providerName,
            providerType: config.apiProviderTypeId,
            success: items.iter().all(|item| item.success),
            items,
        }
    }

    fn echoToolPrompt() -> ToolPrompt {
        let mut tool = ToolPrompt::new("echo".to_string(), "Echoes the provided text.".to_string());
        tool.parametersStructured = Some(vec![ToolParameterSchema {
            name: "text".to_string(),
            r#type: "string".to_string(),
            description: "Text to echo.".to_string(),
            required: true,
            default: None,
        }]);
        tool
    }
}

#[cfg(test)]
#[path = "../../../../tests/ModelConfigConnectionTesterTests.rs"]
mod tests;
