use std::collections::HashMap;
use std::sync::Arc;

use crate::snapshot::Snapshot;

use serde_json::Value;
use tokio::sync::Mutex as AsyncMutex;

use crate::chat::llmprovider::AIService::{AIService, AiServiceError};
use crate::chat::llmprovider::ApiKeyProvider::KeyGetter;
use crate::chat::llmprovider::AIServiceFactory::{
    AIServiceFactory, ApiKeyProviderSpec, ProviderCreateParams, ProviderCreateRequest,
    ProviderServiceSpec,
};
use crate::chat::llmprovider::ClaudeProvider::ClaudeProvider;
use crate::chat::llmprovider::DeepseekProvider::DeepseekProvider;
use crate::chat::llmprovider::DoubaoAIProvider::DoubaoAIProvider;
use crate::chat::llmprovider::FourRouterProvider::FourRouterProvider;
use crate::chat::llmprovider::GeminiProvider::GeminiProvider;
use crate::chat::llmprovider::KimiProvider::KimiProvider;
use crate::chat::llmprovider::MimoProvider::MimoProvider;
use crate::chat::llmprovider::MistralProvider::MistralProvider;
use crate::chat::llmprovider::NousPortalProvider::NousPortalProvider;
use crate::chat::llmprovider::NvidiaAIProvider::NvidiaAIProvider;
use crate::chat::llmprovider::OllamaProvider::OllamaProvider;
use crate::chat::llmprovider::OpenAIProvider::OpenAIProvider;
use crate::chat::llmprovider::OpenAIResponsesProvider::OpenAIResponsesProvider;
use crate::chat::llmprovider::OpenCodeProvider::OpenCodeProvider;
use crate::chat::llmprovider::OpenRouterProvider::OpenRouterProvider;
use crate::chat::llmprovider::QwenAIProvider::QwenAIProvider;
use crate::chat::llmprovider::RateLimitedAIService::RateLimitedAIService;
use crate::chat::llmprovider::RateLimiterRegistry::RateLimiterRegistry;
use crate::chat::llmprovider::RequestConcurrencyRegistry::RequestConcurrencyRegistry;
use crate::chat::llmprovider::ToolPkgJsAiProviderService::ToolPkgJsAiProviderService;
use crate::runtime_support::ProviderRuntimeContext;
use operit_model::FunctionType::FunctionType;
use operit_model::ModelConfigData::{ApiProviderType, ModelCapabilities, ResolvedModelConfig};
use operit_model::ModelParameter::ModelParameter;

/// Shared, asynchronously locked handle around a concrete model provider service.
pub type SharedAIServiceHandle = Arc<AsyncMutex<Box<dyn AIService>>>;

/// Owns model-provider service instances for function bindings and explicit model requests.
#[derive(Clone)]
pub struct MultiServiceManager {
    inner: Arc<Snapshot<MultiServiceManagerState>>,
}

/// Tracks the provider and model backing a function-bound service instance.
#[derive(Clone)]
struct FunctionServiceInstance {
    providerId: String,
    modelId: String,
    config: ResolvedModelConfig,
    runtimeFingerprint: String,
    service: SharedAIServiceHandle,
}

/// Tracks the resolved configuration backing one explicitly addressed model service.
#[derive(Clone)]
struct ModelServiceInstance {
    config: ResolvedModelConfig,
    runtimeFingerprint: String,
    service: SharedAIServiceHandle,
}

/// Published state for the function and model service caches.
#[derive(Clone)]
struct MultiServiceManagerState {
    runtime_context: ProviderRuntimeContext,
    serviceInstances: HashMap<FunctionType, FunctionServiceInstance>,
    modelServiceInstances: HashMap<String, ModelServiceInstance>,
    defaultServiceKey: Option<FunctionType>,
}

impl MultiServiceManager {
    /// Creates a manager rooted at the supplied runtime data directory.
    pub fn new(runtime_context: ProviderRuntimeContext) -> Self {
        Self {
            inner: Arc::new(Snapshot::new(MultiServiceManagerState {
                runtime_context,
                serviceInstances: HashMap::new(),
                modelServiceInstances: HashMap::new(),
                defaultServiceKey: None,
            })),
        }
    }

    /// Creates a manager rooted at the runtime support data directory.
    pub fn from_runtime_context(
        runtime_context: ProviderRuntimeContext,
    ) -> Result<Self, AiServiceError> {
        Ok(Self::new(runtime_context))
    }

    /// Resolves a binding and publishes a single shared service for its current configuration.
    async fn resolve_function_service(
        &mut self,
        functionType: FunctionType,
    ) -> Result<(ResolvedModelConfig, SharedAIServiceHandle), AiServiceError> {
        loop {
            let current = self.inner.load();
            let binding = current
                .runtime_context
                .support()
                .modelBindingForFunction(functionType.clone()).await
                .map_err(AiServiceError::RequestFailed)?;
            let config = current
                .runtime_context
                .support()
                .resolvedModelConfig(&binding.providerId, &binding.modelId).await
                .map_err(AiServiceError::RequestFailed)?;
            let runtimeFingerprint = Self::toolPkgRuntimeFingerprint(&current, &config).await;
            if let Some(instance) = current.serviceInstances.get(&functionType) {
                if Self::functionServiceMatchesBinding(
                    Some(instance),
                    &binding.providerId,
                    &binding.modelId,
                    &config,
                    &runtimeFingerprint,
                ) {
                    return Ok((config, instance.service.clone()));
                }
            }
            let service = Arc::new(AsyncMutex::new(Self::createServiceFromResolvedConfig(
                &current,
                config.clone(),
            )?));
            let mut updated = current.as_ref().clone();
            updated.serviceInstances.insert(
                functionType.clone(),
                FunctionServiceInstance {
                    providerId: binding.providerId,
                    modelId: binding.modelId,
                    config: config.clone(),
                    runtimeFingerprint,
                    service: service.clone(),
                },
            );
            if functionType == FunctionType::CHAT {
                updated.defaultServiceKey = Some(FunctionType::CHAT);
            }
            if self.inner.publish(&current, updated) {
                return Ok((config, service));
            }
        }
    }

    /// Returns a cached or newly created service for a functional model binding.
    pub async fn getServiceForFunction(
        &mut self,
        functionType: FunctionType,
    ) -> Result<SharedAIServiceHandle, AiServiceError> {
        self.resolve_function_service(functionType).await.map(|(_, service)| service)
    }

    /// Resolves an explicit model and publishes a single shared service for its configuration.
    async fn resolve_model_service(
        &mut self,
        providerId: String,
        modelId: String,
    ) -> Result<(ResolvedModelConfig, SharedAIServiceHandle), AiServiceError> {
        let serviceKey = Self::modelServiceKey(&providerId, &modelId);
        loop {
            let current = self.inner.load();
            let config = current
                .runtime_context
                .support()
                .resolvedModelConfig(&providerId, &modelId).await
                .map_err(AiServiceError::RequestFailed)?;
            let runtimeFingerprint = Self::toolPkgRuntimeFingerprint(&current, &config).await;
            if let Some(instance) = current.modelServiceInstances.get(&serviceKey) {
                if Self::modelServiceMatchesConfig(Some(instance), &config, &runtimeFingerprint) {
                    return Ok((config, instance.service.clone()));
                }
            }
            let service = Arc::new(AsyncMutex::new(Self::createServiceFromResolvedConfig(
                &current,
                config.clone(),
            )?));
            let mut updated = current.as_ref().clone();
            updated.modelServiceInstances.insert(
                serviceKey.clone(),
                ModelServiceInstance {
                    config: config.clone(),
                    runtimeFingerprint,
                    service: service.clone(),
                },
            );
            if self.inner.publish(&current, updated) {
                return Ok((config, service));
            }
        }
    }

    /// Returns a cached or newly created service for a concrete provider and model.
    pub async fn getServiceForModel(
        &mut self,
        providerId: String,
        modelId: String,
    ) -> Result<SharedAIServiceHandle, AiServiceError> {
        self.resolve_model_service(providerId, modelId).await.map(|(_, service)| service)
    }

    /// Returns the chat function service.
    pub async fn getDefaultService(&mut self) -> Result<SharedAIServiceHandle, AiServiceError> {
        self.getServiceForFunction(FunctionType::CHAT).await
    }

    /// Returns the resolved config, parameters, and service for a function binding.
    pub async fn getServiceBundleForFunction(
        &mut self,
        functionType: FunctionType,
    ) -> Result<
        (
            ResolvedModelConfig,
            Vec<ModelParameter<Value>>,
            SharedAIServiceHandle,
        ),
        AiServiceError,
    > {
        let (config, service) = self.resolve_function_service(functionType).await?;
        let parameters = config.parameters.clone();
        Ok((config, parameters, service))
    }

    /// Returns the resolved config, parameters, and service for a concrete model.
    pub async fn getServiceBundleForModel(
        &mut self,
        providerId: String,
        modelId: String,
    ) -> Result<
        (
            ResolvedModelConfig,
            Vec<ModelParameter<Value>>,
            SharedAIServiceHandle,
        ),
        AiServiceError,
    > {
        let (config, service) = self.resolve_model_service(providerId, modelId).await?;
        let parameters = config.parameters.clone();
        Ok((config, parameters, service))
    }

    /// Creates a non-cached service bundle for a concrete model.
    pub async fn createTransientServiceBundleForModel(
        &mut self,
        providerId: String,
        modelId: String,
    ) -> Result<
        (
            ResolvedModelConfig,
            Vec<ModelParameter<Value>>,
            Box<dyn AIService>,
        ),
        AiServiceError,
    > {
        let inner = self.inner.load();
        let config = inner
            .runtime_context
            .support()
            .resolvedModelConfig(&providerId, &modelId).await
            .map_err(AiServiceError::RequestFailed)?;
        let modelParameters = config.parameters.clone();
        let service = Self::createServiceFromResolvedConfig(&inner, config.clone())?;
        Ok((config, modelParameters, service))
    }

    /// Creates an uncached service for an explicit draft configuration.
    pub fn createServiceForConfig(
        &self,
        config: ResolvedModelConfig,
    ) -> Result<Box<dyn AIService>, AiServiceError> {
        let inner = self.inner.load();
        Self::createServiceFromResolvedConfig(&inner, config)
    }

    /// Cancels all active streams across cached services.
    pub async fn cancelAllStreaming(&mut self) {
        let services = {
            let inner = self.inner.load();
            Self::collectServiceHandles(&inner)
        };
        for service in services {
            service.lock().await.cancel_streaming();
        }
    }

    /// Resets token counters across cached services.
    pub async fn resetAllTokenCounters(&mut self) {
        let services = {
            let inner = self.inner.load();
            Self::collectServiceHandles(&inner)
        };
        for service in services {
            service.lock().await.reset_token_counts();
        }
    }

    /// Resets token counters for the service bound to one function.
    pub async fn resetTokenCountersForFunction(
        &mut self,
        functionType: FunctionType,
    ) -> Result<(), AiServiceError> {
        let service = self.getServiceForFunction(functionType).await?;
        service.lock().await.reset_token_counts();
        Ok(())
    }

    /// Drops and releases the cached service for one function binding.
    pub async fn refreshServiceForFunction(
        &mut self,
        functionType: FunctionType,
    ) -> Result<(), AiServiceError> {
        let (oldService, oldModelServices) = self.inner.update(|inner| {
            let oldService = inner
                .serviceInstances
                .remove(&functionType)
                .map(|instance| instance.service);
            let oldModelServices = if functionType == FunctionType::CHAT {
                inner.defaultServiceKey = None;
                inner
                    .modelServiceInstances
                    .drain()
                    .map(|(_, oldService)| oldService.service)
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            (oldService, oldModelServices)
        });
        if let Some(oldService) = oldService {
            let mut service = oldService.lock().await;
            service.cancel_streaming();
            service.release();
        }
        for oldService in oldModelServices {
            let mut service = oldService.lock().await;
            service.cancel_streaming();
            service.release();
        }
        Ok(())
    }

    /// Drops and releases the cached service for one concrete provider/model pair.
    pub async fn refreshServiceForModel(
        &mut self,
        providerId: String,
        modelId: String,
    ) -> Result<(), AiServiceError> {
        let oldService = self.inner.update(|inner| {
            let serviceKey = Self::modelServiceKey(&providerId, &modelId);
            inner
                .modelServiceInstances
                .remove(&serviceKey)
                .map(|instance| instance.service)
        });
        if let Some(oldService) = oldService {
            let mut service = oldService.lock().await;
            service.cancel_streaming();
            service.release();
        }
        Ok(())
    }

    /// Drops and releases every cached service.
    pub async fn refreshAllServices(&mut self) -> Result<(), AiServiceError> {
        let oldServices = self.inner.update(|inner| {
            let mut oldServices = inner
                .serviceInstances
                .drain()
                .map(|(_, oldService)| oldService.service)
                .collect::<Vec<_>>();
            oldServices.extend(
                inner
                    .modelServiceInstances
                    .drain()
                    .map(|(_, oldService)| oldService.service),
            );
            inner.defaultServiceKey = None;
            oldServices
        });
        for oldService in oldServices {
            let mut service = oldService.lock().await;
            service.cancel_streaming();
            service.release();
        }
        Ok(())
    }

    /// Captures the active ToolPkg package and handler identity for service-cache invalidation.
    /// The runtime support registration contains the source-backed handler identity, so a
    /// package update cannot reuse a service built from the old handler. Built-ins have no
    /// dynamic identity and retain the existing config-only cache behavior.
    async fn toolPkgRuntimeFingerprint(
        inner: &MultiServiceManagerState,
        config: &ResolvedModelConfig,
    ) -> String {
        if !ApiProviderType::isToolPkgProviderTypeId(&config.apiProviderTypeId) {
            return String::new();
        }
        let Some(provider) = inner
            .runtime_context
            .support()
            .toolPkgAiProvider(&config.apiProviderTypeId)
        else {
            return "inactive".to_string();
        };
        let authMethod = inner
            .runtime_context
            .support()
            .providerProfile(&config.providerId).await
            .ok()
            .and_then(|profile| profile.authMethodId);
        format!(
            "{}|{}|{}|{}|{:?}|{}|{:?}|{}|{:?}|{}|{:?}|{:?}",
            provider.containerPackageName,
            provider.containerVersion,
            provider.providerId,
            provider.listModelsFunctionName,
            provider.listModelsFunctionSource,
            provider.sendMessageFunctionName,
            provider.sendMessageFunctionSource,
            provider.testConnectionFunctionName,
            provider.testConnectionFunctionSource,
            provider.calculateInputTokensFunctionName,
            provider.calculateInputTokensFunctionSource,
            authMethod,
        )
    }

    /// Checks whether a cached function service still matches the configured binding.
    fn functionServiceMatchesBinding(
        instance: Option<&FunctionServiceInstance>,
        providerId: &str,
        modelId: &str,
        config: &ResolvedModelConfig,
        runtimeFingerprint: &str,
    ) -> bool {
        match instance {
            Some(instance) => {
                instance.providerId == providerId
                    && instance.modelId == modelId
                    && instance.runtimeFingerprint == runtimeFingerprint
                    && Self::sameRequestConfig(&instance.config, config)
            }
            None => false,
        }
    }

    /// Checks whether an explicitly addressed model service was built from the latest config.
    fn modelServiceMatchesConfig(
        instance: Option<&ModelServiceInstance>,
        config: &ResolvedModelConfig,
        runtimeFingerprint: &str,
    ) -> bool {
        match instance {
            Some(instance) => {
                instance.runtimeFingerprint == runtimeFingerprint
                    && Self::sameRequestConfig(&instance.config, config)
            }
            None => false,
        }
    }

    /// Excludes key health bookkeeping from cache identity while retaining credential and status edits.
    fn sameRequestConfig(left: &ResolvedModelConfig, right: &ResolvedModelConfig) -> bool {
        let normalize = |config: &ResolvedModelConfig| {
            let mut config = config.clone();
            config.currentKeyIndex = 0;
            for entry in &mut config.apiKeyPool {
                entry.usageCount = 0;
                entry.lastUsed = 0;
                entry.errorCount = 0;
            }
            config
        };
        normalize(left) == normalize(right)
    }

    /// Collects unique cached service handles while the state lock is held.
    fn collectServiceHandles(inner: &MultiServiceManagerState) -> Vec<SharedAIServiceHandle> {
        let mut services = Vec::new();
        for instance in inner.serviceInstances.values() {
            if !services
                .iter()
                .any(|existing| Arc::ptr_eq(existing, &instance.service))
            {
                services.push(instance.service.clone());
            }
        }
        for instance in inner.modelServiceInstances.values() {
            if !services
                .iter()
                .any(|existing| Arc::ptr_eq(existing, &instance.service))
            {
                services.push(instance.service.clone());
            }
        }
        services
    }

    /// Builds an AI service from a resolved model config and wraps configured limits.
    fn createServiceFromResolvedConfig(
        inner: &MultiServiceManagerState,
        config: ResolvedModelConfig,
    ) -> Result<Box<dyn AIService>, AiServiceError> {
        let providerTypeId = config.apiProviderTypeId.trim().to_string();
        let dynamicProviderType = ApiProviderType::isToolPkgProviderTypeId(&providerTypeId);
        let toolPkgProviderRegistered = dynamicProviderType
            && inner
                .runtime_context
                .support()
                .hasToolPkgAiProvider(&providerTypeId);
        if dynamicProviderType && !toolPkgProviderRegistered {
            return Err(AiServiceError::ProviderNotImplemented(providerTypeId));
        }
        // OTHER remains the built-in OpenAI-compatible adapter. Only the stable toolpkg:
        // namespace may select the plugin service, and only while its active registration is
        // present in this runtime context.
        let providerType = if dynamicProviderType {
            ApiProviderType::OTHER
        } else {
            ApiProviderType::fromProviderTypeId(&providerTypeId).ok_or_else(|| {
                AiServiceError::ProviderNotImplemented(providerTypeId.clone())
            })?
        };
        let requestLimitPerMinute = config.requestLimitPerMinute.max(0);
        let maxConcurrentRequests = config.maxConcurrentRequests.max(0);
        let budgetKey = Self::requestBudgetKey(&config.providerId, &config.modelId);
        let spec = AIServiceFactory::create_service(ProviderCreateRequest {
            config: config.clone(),
            provider_type: providerType.clone(),
            provider_type_id: providerTypeId,
            tool_pkg_provider_registered: toolPkgProviderRegistered,
        })?;
        let mut rawService = Self::instantiateServiceLocked(&inner.runtime_context, spec)?;
        rawService.set_http_options(config.httpOptions);

        if requestLimitPerMinute == 0 && maxConcurrentRequests == 0 {
            return Ok(rawService);
        }

        let limiter = if requestLimitPerMinute > 0 {
            Some(RateLimiterRegistry::getOrCreate(
                &budgetKey,
                requestLimitPerMinute,
            ))
        } else {
            None
        };

        let concurrencySemaphore = if maxConcurrentRequests > 0 {
            Some(RequestConcurrencyRegistry::getOrCreate(
                &budgetKey,
                maxConcurrentRequests,
            ))
        } else {
            None
        };

        Ok(Box::new(RateLimitedAIService::new(
            rawService,
            limiter,
            concurrencySemaphore,
        )))
    }

    /// Instantiates the concrete provider implementation described by a factory spec.
    fn instantiateServiceLocked(
        runtime_context: &ProviderRuntimeContext,
        spec: ProviderServiceSpec,
    ) -> Result<Box<dyn AIService>, AiServiceError> {
        match spec.params {
            ProviderCreateParams::LocalGatewayProvider { config } => {
                let protocol = crate::chat::llmprovider::LocalGatewayTransport::protocol(&config.apiEndpoint)
                    .map_err(AiServiceError::RequestFailed)?;
                let endpoint = crate::chat::llmprovider::EndpointCompleter::EndpointCompleter::completeEndpointForProviderType(
                    &config.apiEndpoint, protocol.clone());
                let getter = Self::createKeyGetter(runtime_context, AIServiceFactory::api_key_provider(&config));
                let headers = AIServiceFactory::parse_custom_headers(&config.customHeaders)?.into_iter().collect();
                match protocol {
                    ApiProviderType::ANTHROPIC_GENERIC => Ok(Box::new(ClaudeProvider::new(
                        endpoint, getter, config.modelId, protocol.name().into(), headers, config.capabilities.toolCall,
                    ).with_anthropic_prompt_cache_policy(config.request.anthropicPromptCachePolicy)
                        .with_gateway_binding(config.providerId))),
                    ApiProviderType::OPENAI_RESPONSES_GENERIC => Ok(Box::new(OpenAIResponsesProvider::new(
                        endpoint, getter, config.modelId, protocol.name().into(), headers,
                        config.capabilities.directImage, config.capabilities.directAudio, config.capabilities.directVideo,
                        config.builtinTools, config.capabilities.toolCall, runtime_context.clone(),
                    ).with_gateway_binding(config.providerId))),
                    ApiProviderType::OPENAI_GENERIC => Ok(Box::new(OpenAIProvider::new_with_capabilities(
                        endpoint, getter, config.modelId, protocol.name().into(), headers,
                        config.capabilities.directImage, config.capabilities.directAudio, config.capabilities.directVideo,
                        config.capabilities.toolCall,
                    ).with_gateway_binding(config.providerId))),
                    _ => Err(AiServiceError::RequestFailed("Unsupported local gateway protocol".into())),
                }
            },
            ProviderCreateParams::LocalModelProvider { model_binding, settings, enable_tool_call } => Ok(Box::new(
                crate::chat::llmprovider::LocalModelProvider::LocalChatAIProvider::new(
                    model_binding, settings, runtime_context.clone(), enable_tool_call,
                ),
            )),
            ProviderCreateParams::OpenAIProvider {
                api_endpoint,
                api_key_provider,
                model_name,
                custom_headers,
                provider_type,
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
            } => Ok(Box::new(OpenAIProvider::new_with_capabilities(
                api_endpoint,
                Self::createKeyGetter(runtime_context, api_key_provider),
                model_name,
                provider_type.name().to_string(),
                custom_headers.into_iter().collect(),
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
            ))),
            ProviderCreateParams::DeepseekProvider {
                api_endpoint,
                api_key_provider,
                model_name,
                custom_headers,
                provider_type,
                supports_vision,
                supports_audio,
                supports_video,
                builtin_tools,
                enable_tool_call,
            } => Ok(Box::new(DeepseekProvider::new(
                api_endpoint,
                Self::createKeyGetter(runtime_context, api_key_provider),
                model_name,
                provider_type.name().to_string(),
                custom_headers.into_iter().collect(),
                supports_vision,
                supports_audio,
                supports_video,
                builtin_tools,
                enable_tool_call,
                runtime_context.clone(),
            ))),
            ProviderCreateParams::OpenAIResponsesProvider {
                responses_api_endpoint,
                api_key_provider,
                model_name,
                custom_headers,
                responses_provider_type,
                supports_vision,
                supports_audio,
                supports_video,
                builtin_tools,
                enable_tool_call,
            } => Ok(Box::new(OpenAIResponsesProvider::new(
                responses_api_endpoint,
                Self::createKeyGetter(runtime_context, api_key_provider),
                model_name,
                responses_provider_type.name().to_string(),
                custom_headers.into_iter().collect(),
                supports_vision,
                supports_audio,
                supports_video,
                builtin_tools,
                enable_tool_call,
                runtime_context.clone(),
            ))),
            ProviderCreateParams::OpenCodeProvider {
                api_endpoint,
                provider_id,
                api_key_provider,
                model_name,
                custom_headers,
                protocol,
                supports_vision,
                supports_audio,
                supports_video,
                builtin_tools,
                enable_tool_call,
            } => Ok(Box::new(OpenCodeProvider::new(
                api_endpoint,
                provider_id,
                Self::createKeyGetter(runtime_context, api_key_provider),
                model_name,
                custom_headers.into_iter().collect(),
                protocol,
                supports_vision,
                supports_audio,
                supports_video,
                builtin_tools,
                enable_tool_call,
                runtime_context.clone(),
            )?)),
            ProviderCreateParams::ClaudeProvider {
                api_endpoint,
                api_key_provider,
                model_name,
                custom_headers,
                provider_type,
                enable_tool_call,
                anthropic_prompt_cache_policy,
            } => Ok(Box::new(
                ClaudeProvider::new(
                    api_endpoint,
                    Self::createKeyGetter(runtime_context, api_key_provider),
                    model_name,
                    provider_type.name().to_string(),
                    custom_headers.into_iter().collect(),
                    enable_tool_call,
                )
                .with_anthropic_prompt_cache_policy(anthropic_prompt_cache_policy),
            )),
            ProviderCreateParams::GeminiProvider {
                api_endpoint,
                api_key_provider,
                model_name,
                custom_headers,
                provider_type,
                enable_tool_call,
                builtin_tools,
            } => Ok(Box::new(GeminiProvider::new(
                api_endpoint,
                Self::createKeyGetter(runtime_context, api_key_provider),
                model_name,
                provider_type.name().to_string(),
                custom_headers.into_iter().collect(),
                builtin_tools,
                enable_tool_call,
            ))),
            ProviderCreateParams::OllamaProvider {
                api_endpoint,
                api_key_provider,
                model_name,
                custom_headers,
                provider_type,
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
                ..
            } => Ok(Box::new(OllamaProvider::new(
                api_endpoint,
                Self::createKeyGetter(runtime_context, api_key_provider),
                model_name,
                provider_type.name().to_string(),
                custom_headers.into_iter().collect(),
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
            ))),
            ProviderCreateParams::KimiProvider {
                api_endpoint,
                api_key_provider,
                model_name,
                custom_headers,
                provider_type,
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
                ..
            } => Ok(Box::new(KimiProvider::new(
                api_endpoint,
                Self::createKeyGetter(runtime_context, api_key_provider),
                model_name,
                provider_type.name().to_string(),
                custom_headers.into_iter().collect(),
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
            ))),
            ProviderCreateParams::MimoProvider {
                api_endpoint,
                api_key_provider,
                model_name,
                custom_headers,
                provider_type,
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
                ..
            } => Ok(Box::new(MimoProvider::new(
                api_endpoint,
                Self::createKeyGetter(runtime_context, api_key_provider),
                model_name,
                provider_type.name().to_string(),
                custom_headers.into_iter().collect(),
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
            ))),
            ProviderCreateParams::MistralProvider {
                api_endpoint,
                api_key_provider,
                model_name,
                custom_headers,
                provider_type,
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
                ..
            } => Ok(Box::new(MistralProvider::new(
                api_endpoint,
                Self::createKeyGetter(runtime_context, api_key_provider),
                model_name,
                provider_type.name().to_string(),
                custom_headers.into_iter().collect(),
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
            ))),
            ProviderCreateParams::OpenRouterProvider {
                api_endpoint,
                api_key_provider,
                model_name,
                custom_headers,
                provider_type,
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
                ..
            } => Ok(Box::new(OpenRouterProvider::new(
                api_endpoint,
                Self::createKeyGetter(runtime_context, api_key_provider),
                model_name,
                provider_type.name().to_string(),
                custom_headers.into_iter().collect(),
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
                runtime_context.clone(),
            ))),
            ProviderCreateParams::FourRouterProvider {
                api_endpoint,
                api_key_provider,
                model_name,
                custom_headers,
                provider_type,
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
                ..
            } => Ok(Box::new(FourRouterProvider::new(
                api_endpoint,
                Self::createKeyGetter(runtime_context, api_key_provider),
                model_name,
                provider_type.name().to_string(),
                custom_headers.into_iter().collect(),
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
            ))),
            ProviderCreateParams::NousPortalProvider {
                api_endpoint,
                api_key_provider,
                model_name,
                custom_headers,
                provider_type,
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
                ..
            } => Ok(Box::new(NousPortalProvider::new(
                api_endpoint,
                Self::createKeyGetter(runtime_context, api_key_provider),
                model_name,
                provider_type.name().to_string(),
                custom_headers.into_iter().collect(),
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
                runtime_context.clone(),
            ))),
            ProviderCreateParams::DoubaoAIProvider {
                api_endpoint,
                api_key_provider,
                model_name,
                custom_headers,
                provider_type,
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
                ..
            } => Ok(Box::new(DoubaoAIProvider::new(
                api_endpoint,
                Self::createKeyGetter(runtime_context, api_key_provider),
                model_name,
                provider_type.name().to_string(),
                custom_headers.into_iter().collect(),
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
            ))),
            ProviderCreateParams::NvidiaAIProvider {
                api_endpoint,
                model_name,
                api_key_provider,
                custom_headers,
                provider_type,
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
                ..
            } => Ok(Box::new(NvidiaAIProvider::new(
                api_endpoint,
                Self::createKeyGetter(runtime_context, api_key_provider),
                model_name,
                provider_type.name().to_string(),
                custom_headers.into_iter().collect(),
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
            ))),
            ProviderCreateParams::QwenAIProvider {
                api_endpoint,
                api_key_provider,
                model_name,
                custom_headers,
                qwen_provider_type,
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
                ..
            } => Ok(Box::new(QwenAIProvider::new(
                api_endpoint,
                Self::createKeyGetter(runtime_context, api_key_provider),
                model_name,
                qwen_provider_type.name().to_string(),
                custom_headers.into_iter().collect(),
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
                runtime_context.clone(),
            ))),
            ProviderCreateParams::ToolPkgJsAiProviderService {
                provider_type_id,
                config,
            } => {
                let provider = runtime_context
                    .support()
                    .toolPkgAiProvider(&provider_type_id)
                    .ok_or_else(|| {
                        AiServiceError::ProviderNotImplemented(provider_type_id.clone())
                    })?;
                let keyGetter = Self::createKeyGetter(runtime_context, AIServiceFactory::api_key_provider(&config));
                Ok(Box::new(ToolPkgJsAiProviderService::new(
                    config,
                    provider,
                    runtime_context.clone(),
                    keyGetter,
                )))
            }
        }
    }

    /// Creates the credential getter without selecting or reading a key during service construction.
    fn createKeyGetter(
        runtime_context: &ProviderRuntimeContext,
        apiKeyProvider: ApiKeyProviderSpec,
    ) -> KeyGetter {
        match apiKeyProvider {
            ApiKeyProviderSpec::SingleApiKeyProvider { api_key } => api_key.into(),
            ApiKeyProviderSpec::MultiApiKeyProvider { provider_id } => {
                KeyGetter::new(provider_id, runtime_context.clone())
            }
        }
    }

    /// Returns model parameters for a function-bound model.
    pub async fn getModelParametersForFunction(
        &mut self,
        functionType: FunctionType,
    ) -> Result<Vec<ModelParameter<Value>>, AiServiceError> {
        let config = self.getModelConfigForFunction(functionType).await?;
        Ok(config.parameters)
    }

    /// Returns resolved model config for a function binding.
    pub async fn getModelConfigForFunction(
        &mut self,
        functionType: FunctionType,
    ) -> Result<ResolvedModelConfig, AiServiceError> {
        let inner = self.inner.load();
        let binding = inner
            .runtime_context
            .support()
            .modelBindingForFunction(functionType).await
            .map_err(AiServiceError::RequestFailed)?;
        inner
            .runtime_context
            .support()
            .resolvedModelConfig(&binding.providerId, &binding.modelId).await
            .map_err(AiServiceError::RequestFailed)
    }

    /// Returns resolved model config for a concrete provider/model pair.
    pub async fn getModelConfigForModel(
        &mut self,
        providerId: String,
        modelId: String,
    ) -> Result<ResolvedModelConfig, AiServiceError> {
        let inner = self.inner.load();
        inner
            .runtime_context
            .support()
            .resolvedModelConfig(&providerId, &modelId).await
            .map_err(AiServiceError::RequestFailed)
    }

    /// Returns model parameters for a concrete provider/model pair.
    pub async fn getModelParametersForModel(
        &mut self,
        providerId: String,
        modelId: String,
    ) -> Result<Vec<ModelParameter<Value>>, AiServiceError> {
        let config = self.getModelConfigForModel(providerId, modelId).await?;
        Ok(config.parameters)
    }

    /// Scopes budgets to a configured provider/model pair, not a vendor's reusable model id.
    /// The provider length makes the boundary unambiguous even when ids contain ':'.
    fn requestBudgetKey(providerId: &str, modelId: &str) -> String {
        format!("{}:{providerId}{modelId}", providerId.len())
    }

    /// Builds the cache key for a concrete provider/model service.
    fn modelServiceKey(providerId: &str, modelId: &str) -> String {
        format!("{providerId}:{modelId}")
    }

    /// Queries capability availability without constructing an auxiliary model service.
    async fn modelCapabilitiesForFunction(
        &self,
        functionType: FunctionType,
    ) -> Result<Option<ModelCapabilities>, AiServiceError> {
        let context = self.inner.load().runtime_context.clone();
        context
            .support()
            .modelCapabilitiesForFunction(functionType).await
            .map_err(AiServiceError::RequestFailed)
    }

    /// Reports whether the image-recognition function binding supports image input.
    pub async fn hasImageRecognitionConfigured(&mut self) -> Result<bool, AiServiceError> {
        let capabilities = self.modelCapabilitiesForFunction(FunctionType::IMAGE_RECOGNITION).await?;
        Ok(capabilities.is_some_and(|value| value.directImage))
    }

    /// Reports whether the audio-recognition function binding supports audio input.
    pub async fn hasAudioRecognitionConfigured(&mut self) -> Result<bool, AiServiceError> {
        let capabilities = self.modelCapabilitiesForFunction(FunctionType::AUDIO_RECOGNITION).await?;
        Ok(capabilities.is_some_and(|value| value.directAudio))
    }

    /// Reports whether the video-recognition function binding supports video input.
    pub async fn hasVideoRecognitionConfigured(&mut self) -> Result<bool, AiServiceError> {
        let capabilities = self.modelCapabilitiesForFunction(FunctionType::VIDEO_RECOGNITION).await?;
        Ok(capabilities.is_some_and(|value| value.directVideo))
    }
}


#[cfg(test)]
mod request_budget_identity_tests {
    use super::*;

    /// Provider identities isolate concurrency slots while repeated handles keep sharing a budget.
    #[tokio::test]
    async fn concurrency_budget_uses_the_configured_provider_model_pair() {
        let model = format!("budget-identity-{}", uuid::Uuid::new_v4());
        let key = MultiServiceManager::requestBudgetKey("provider-a", &model);
        let first = RequestConcurrencyRegistry::getOrCreate(&key, 1);
        let same = RequestConcurrencyRegistry::getOrCreate(&key, 1);
        let other = RequestConcurrencyRegistry::getOrCreate(
            &MultiServiceManager::requestBudgetKey("provider-b", &model),
            1,
        );
        let permit = first.acquire().await;
        let mut waiting = Box::pin(same.acquire());
        assert!(futures_util::poll!(&mut waiting).is_pending());
        assert!(futures_util::poll!(Box::pin(other.acquire())).is_ready());
        drop(permit);
        assert!(futures_util::poll!(&mut waiting).is_ready());

        assert_ne!(
            MultiServiceManager::requestBudgetKey("provider:a", &model),
            MultiServiceManager::requestBudgetKey("provider", &format!("a:{model}")),
        );
    }
}
