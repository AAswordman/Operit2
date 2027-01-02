use super::AIService::InputEstimate;
use super::PrivacyRedaction;
use crate::runtime_support::{ProviderPrivacySession, ProviderRuntimeSupport};
use std::sync::Arc;

use async_trait::async_trait;

use crate::chat::llmprovider::AIService::{AIService, AiServiceError, SendMessageRequest};
use crate::chat::llmprovider::RequestConcurrencyRegistry::RequestSemaphore;
use crate::chat::llmprovider::SlidingWindowRateLimiter::SlidingWindowRateLimiter;
use operit_model::OpenAIModels::ModelOption;
use operit_model::AiResponseStream::AiResponseStream;

pub struct RateLimitedAIService {
    runtime: Option<Arc<dyn ProviderRuntimeSupport>>,
    delegate: Box<dyn AIService>,
    rateLimiter: Option<Arc<SlidingWindowRateLimiter>>,
    concurrencySemaphore: Option<Arc<RequestSemaphore>>,
}

impl RateLimitedAIService {
    /// Binds the owning Core so changes apply immediately to existing service handles.
    pub(crate) fn withRuntime(mut self, runtime: Arc<dyn ProviderRuntimeSupport>) -> Self {
        self.runtime = Some(runtime);
        self
    }

    /// Acquires a request-local detector before the provider sees any history.
    fn privacyDetector(&self) -> Result<Option<ProviderPrivacySession>, AiServiceError> {
        self.runtime.as_ref().map(|runtime| runtime.privacyDetector()).transpose()
            .map(Option::flatten).map_err(AiServiceError::RequestFailed)
    }

    /// Wraps a provider with shared request limits.
    pub fn new(
        delegate: Box<dyn AIService>,
        rateLimiter: Option<Arc<SlidingWindowRateLimiter>>,
        concurrencySemaphore: Option<Arc<RequestSemaphore>>,
    ) -> Self {
        Self {
            runtime: None,
            delegate,
            rateLimiter,
            concurrencySemaphore,
        }
    }
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl AIService for RateLimitedAIService {
    /// Forwards server usage independently of the live display counters.
    fn reported_token_usage(&self) -> Option<operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot> {
        self.delegate.reported_token_usage()
    }

    fn input_token_count(&self) -> i64 {
        self.delegate.input_token_count()
    }

    fn cached_input_token_count(&self) -> i64 {
        self.delegate.cached_input_token_count()
    }

    fn output_token_count(&self) -> i64 {
        self.delegate.output_token_count()
    }

    fn cache_write_input_token_count(&self) -> i64 {
        self.delegate.cache_write_input_token_count()
    }

    fn reasoning_token_count(&self) -> i64 {
        self.delegate.reasoning_token_count()
    }

    /// Preserves the provider's actual tool protocol when limits are disabled.
    fn uses_text_tool_protocol(&self) -> bool {
        self.delegate.uses_text_tool_protocol()
    }

    fn provider_model(&self) -> String {
        self.delegate.provider_model()
    }

    fn reset_token_counts(&mut self) {
        self.delegate.reset_token_counts();
    }

    fn cancel_streaming(&mut self) {
        self.delegate.cancel_streaming();
    }

    async fn get_models_list(&self) -> Result<Vec<ModelOption>, AiServiceError> {
        self.delegate.get_models_list().await
    }

    /// Keeps admission asynchronous and returns its concurrency permit on every exit.
    async fn send_message(
        &mut self,
        request: SendMessageRequest,
    ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        if let Some(rateLimiter) = &self.rateLimiter {
            rateLimiter.acquire().await;
        }
        let _permit = match &self.concurrencySemaphore {
            Some(semaphore) => Some(semaphore.acquire().await),
            None => None,
        };
        match self.privacyDetector()? {
            Some(detector) => PrivacyRedaction::send(self.delegate.as_mut(), request, detector).await,
            None => self.delegate.send_message(request).await,
        }
    }

    async fn test_connection(&self) -> Result<String, AiServiceError> {
        self.delegate.test_connection().await
    }

    /// Estimates exactly the input selected by this request's serializer.
    async fn estimate_input(&self, request: &SendMessageRequest) -> Result<InputEstimate, AiServiceError> {
        if let Some(detector) = self.privacyDetector()? {
            let mut masked = request.clone();
            PrivacyRedaction::mask(&mut masked, &detector.cache, &detector.revision, detector.detect).await?;
            return self.delegate.estimate_input(&masked).await;
        }
        self.delegate.estimate_input(request).await
    }

    fn release(&mut self) {
        self.delegate.release();
    }
}
